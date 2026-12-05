//! The compile-time HTTP endpoint: step 5 of the native plan (`Step.md`).
//!
//! A compiled program has no client library to hand a URL to, so the request
//! line and the socket address are built before the program runs, out of the
//! URL written where the call is. [`check`] is that reading: it answers the
//! endpoint, or the sentence that refuses the URL, and nothing here runs when
//! the program does.
//!
//! What a compiled request does, and what it refuses rather than guesses:
//!
//! * `http://` only. `https://` would need a TLS stack, which no compiled
//!   program links in, so it is refused with `E177`.
//! * a dotted IPv4 address only. There is no resolver to turn a name into an
//!   address -- the refusal `Step.md` allows instead of writing one -- so
//!   `localhost` and every DNS name are refused with `E177`.
//! * one `GET`, with `Connection: close`, so the answer is read until the
//!   server closes the connection. The answer is the interpreter's
//!   `request-response` object: its status, its body, and whether the status
//!   is below 400.
//!
//! The URL checks themselves are the interpreter's own: `check_url` is what
//! `request::get` runs first, so a build reports the `E079` sentence a run
//! reports, with its own words.

/// The port a URL without one names.
const HTTP_PORT: u16 = 80;

/// One endpoint, as the URL where the call is named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    /// The URL exactly as written, so a failure quotes it.
    url: String,
    /// The dotted IPv4 address's four bytes, in the order they are written.
    address: [u8; 4],
    port: u16,
    /// The request target: the path and the query, always starting with `/`.
    target: String,
}

impl Endpoint {
    /// The `Host` header value: the port only when it is not 80.
    fn host(&self) -> String {
        let address = format!(
            "{}.{}.{}.{}",
            self.address[0], self.address[1], self.address[2], self.address[3]
        );
        if self.port == HTTP_PORT {
            address
        } else {
            format!("{}:{}", address, self.port)
        }
    }

    /// The whole request, written out where the call is: one `GET`, one
    /// `Host`, `Connection: close` so the answer ends where the server
    /// closes the connection, and then the blank line that ends the head.
    pub(crate) fn request_text(&self) -> String {
        format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            self.target,
            self.host()
        )
    }

    /// The sixteen bytes of the `sockaddr_in` a `connect` takes: the family,
    /// the port in network order, the four address bytes in network order,
    /// then the eight zero bytes the structure pads with.
    pub(crate) fn sockaddr(&self) -> [u8; 16] {
        let mut bytes = [0u8; 16];
        // `AF_INET` in the machine's own byte order: `sin_family`'s 16 bits.
        bytes[0..2].copy_from_slice(&2u16.to_ne_bytes());
        bytes[2..4].copy_from_slice(&self.port.to_be_bytes());
        bytes[4..8].copy_from_slice(&self.address);
        bytes
    }

    /// What a failed request reports: the interpreter's `E080` sentence,
    /// without the transport wording a compiled program cannot borrow from
    /// the interpreter's own client (its `ureq` error text). The code and the
    /// quoted URL are the same, so a `catch E080` clause takes both.
    pub(crate) fn failure(&self, line: usize) -> String {
        format!(
            "E080 request ၏ GET \"{}\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း {})",
            self.url, line
        )
    }

    /// The head of a `POST`, up to the number the body's length is written
    /// after: the same request line, the library's `Content-Type`, and the
    /// `Content-Length` label the runtime fills in.
    pub(crate) fn post_head(&self) -> String {
        format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: ",
            self.target,
            self.host()
        )
    }

    /// What follows the body's length in a `POST`: the head's end and the
    /// body's start.
    pub(crate) fn post_tail(&self) -> &'static str {
        "\r\nConnection: close\r\n\r\n"
    }

    /// What a failed `POST` reports: the interpreter's `E081`, without the
    /// transport wording, like [`Endpoint::failure`].
    pub(crate) fn post_failure(&self, line: usize) -> String {
        format!(
            "E081 request ၏ POST \"{}\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း {})",
            self.url, line
        )
    }
}

/// Read the endpoint out of `url`, or answer the refusal: the interpreter's
/// `E079` sentence for a URL it would not send, the build's `E177` for one
/// that is reachable but outside what a compiled client can do.
pub(crate) fn check(url: &str) -> Result<Endpoint, String> {
    read(url, "get")
}

/// The `post` spelling of [`check`]: the same URL rules, with the method named
/// in a refusal.
pub(crate) fn check_post(url: &str) -> Result<Endpoint, String> {
    read(url, "post")
}

fn read(url: &str, method: &str) -> Result<Endpoint, String> {
    crate::stdlib::request::check_url(url)?;
    let Some(rest) = url.strip_prefix("http://") else {
        return Err(unsupported(
            method,
            "an \"https://\" URL (no TLS stack is linked into a compiled program)",
        ));
    };
    // The fragment never travels in a request.
    let rest = match rest.find('#') {
        Some(at) => &rest[..at],
        None => rest,
    };
    let (authority, target) = match rest.find(['/', '?']) {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, ""),
    };
    if authority.contains('@') {
        return Err(unsupported(method, "a URL with a user name or a password"));
    }
    let (host, port) = match authority.rfind(':') {
        Some(at) => (&authority[..at], Some(&authority[at + 1..])),
        None => (authority, None),
    };
    let address = address(host, method)?;
    let port = match port {
        None | Some("") => HTTP_PORT,
        Some(digits) => digits.parse::<u16>().map_err(|_| {
            unsupported(
                method,
                &format!(
                    "the port \"{}\" (it has to be a number below 65536)",
                    digits
                ),
            )
        })?,
    };
    let target = match target {
        "" => "/".to_string(),
        // A URL that names only a query keeps the root path, as the request
        // line of an interpreting run does.
        target if target.starts_with('?') => format!("/{}", target),
        target => target.to_string(),
    };
    Ok(Endpoint {
        url: url.to_string(),
        address,
        port,
        target,
    })
}

/// A dotted IPv4 address's four bytes, or `E177` for anything that would
/// need a resolver.
fn address(host: &str, method: &str) -> Result<[u8; 4], String> {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4 {
        let mut bytes = [0u8; 4];
        for (index, part) in parts.iter().enumerate() {
            match part.parse::<u8>() {
                Ok(value) => bytes[index] = value,
                // One part that is not a byte is an address a resolver
                // would have to read, so the whole host is refused.
                Err(_) => break,
            }
            if index == 3 {
                return Ok(bytes);
            }
        }
    }
    Err(unsupported(
        method,
        &format!(
            "the host \"{}\" (a compiled program has no DNS resolver, so the URL has to name a dotted IPv4 address such as 127.0.0.1)",
            host
        ),
    ))
}

fn unsupported(method: &str, what: &str) -> String {
    crate::shared::errors::native_unsupported(&format!("an HTTP {} to {}", method, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(url: &str) -> Endpoint {
        check(url).expect("a dotted address over http is one endpoint")
    }

    #[test]
    fn a_dotted_address_and_its_target_are_read_out_of_the_url() {
        let endpoint = endpoint("http://127.0.0.1:8795/users/42?x=1");
        assert_eq!(endpoint.address, [127, 0, 0, 1]);
        assert_eq!(endpoint.port, 8795);
        assert_eq!(endpoint.target, "/users/42?x=1");
    }

    #[test]
    fn a_url_without_a_port_names_80_and_a_bare_query_keeps_the_root() {
        let bare = endpoint("http://10.0.0.7?q=1");
        assert_eq!(bare.port, 80);
        assert_eq!(bare.target, "/?q=1");
        assert_eq!(endpoint("http://10.0.0.7").target, "/");
    }

    #[test]
    fn the_request_text_names_the_host_and_closes_the_connection() {
        assert_eq!(
            endpoint("http://127.0.0.1:8795/a").request_text(),
            "GET /a HTTP/1.1\r\nHost: 127.0.0.1:8795\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            endpoint("http://127.0.0.1/a").request_text(),
            "GET /a HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        );
    }

    #[test]
    fn the_sockaddr_is_the_family_the_port_and_the_address_in_network_order() {
        let bytes = endpoint("http://127.0.0.1:8795/a").sockaddr();
        assert_eq!(&bytes[0..2], &[2, 0], "AF_INET in the machine's order");
        assert_eq!(&bytes[2..4], &(8795u16).to_be_bytes());
        assert_eq!(&bytes[4..8], &[127, 0, 0, 1]);
        assert_eq!(&bytes[8..], &[0; 8], "the structure's padding");
    }

    #[test]
    fn a_fragment_is_not_part_of_the_request() {
        assert_eq!(endpoint("http://127.0.0.1/a#top").target, "/a");
    }

    #[test]
    fn https_is_refused_with_e177() {
        let refused = check("https://127.0.0.1/a").expect_err("https needs TLS");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("TLS"), "{}", refused);
    }

    #[test]
    fn a_dns_name_is_refused_with_e177() {
        let refused = check("http://localhost:8795/a").expect_err("no resolver");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("DNS resolver"), "{}", refused);
        let bad = check("http://1.2.3.400/a").expect_err("not a dotted address");
        assert!(bad.contains("DNS resolver"), "{}", bad);
    }

    #[test]
    fn the_url_the_interpreter_refuses_is_refused_with_its_sentence() {
        assert_eq!(
            check("").expect_err("an empty url"),
            "E079 request ၏ url တန်ဖိုးသည် ဗလာ ဖြစ်နေပါသည်။ URL တစ်ခု ပေးပါ။"
        );
        let refused = check("ftp://127.0.0.1/a").expect_err("no client for that scheme");
        assert!(refused.starts_with("E079"), "{}", refused);
    }

    #[test]
    fn a_post_head_names_the_content_type_and_leaves_the_length_open() {
        assert_eq!(
            endpoint("http://127.0.0.1:8795/a").post_head(),
            "POST /a HTTP/1.1\r\nHost: 127.0.0.1:8795\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: "
        );
        assert_eq!(
            endpoint("http://127.0.0.1/a").post_tail(),
            "\r\nConnection: close\r\n\r\n"
        );
    }

    #[test]
    fn the_post_spelling_checks_the_same_url_and_names_post() {
        let refused = check_post("http://localhost/a").expect_err("no resolver");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("an HTTP post"), "{}", refused);
        assert!(check_post("https://127.0.0.1/a")
            .expect_err("https needs TLS")
            .contains("TLS"));
        assert_eq!(
            check_post("http://127.0.0.1:8795/a?x=1")
                .expect("one endpoint")
                .target,
            "/a?x=1"
        );
    }

    #[test]
    fn a_post_failure_is_the_librarys_e081() {
        assert_eq!(
            endpoint("http://127.0.0.1/a").post_failure(3),
            "E081 request ၏ POST \"http://127.0.0.1/a\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း 3)"
        );
    }

    #[test]
    fn a_failure_quotes_the_url_the_way_the_library_does() {
        assert_eq!(
            endpoint("http://127.0.0.1/a").failure(7),
            "E080 request ၏ GET \"http://127.0.0.1/a\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း 7)"
        );
    }
}
