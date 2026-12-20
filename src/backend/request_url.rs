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
//! * `http://` and, on Windows only, `https://`. Windows sends `https://`
//!   through `winhttp.dll` (N5); a Linux program links no TLS stack, so an
//!   `https://` URL is refused there with `E177`.
//! * a dotted IPv4 address, whose sixteen `sockaddr_in` bytes are built here,
//!   or a host name, whose address `rt_net_lookup` resolves where the request
//!   is sent (`gethostbyname` on Windows, step 8I). A Linux program links no
//!   resolver, so a name is refused with `E177` there.
//! * a URL may name `user:pass@`: the userinfo travels as
//!   `Authorization: Basic <base64>`, so the `Host` header keeps only the
//!   host (step 8I-3).
//! * one `GET`, with `Connection: close`, so the answer is read until the
//!   server closes the connection. The answer is the interpreter's
//!   `request-response` object: its status, its body, and whether the status
//!   is below 400.
//!
//! The URL checks themselves are the interpreter's own: `check_url` is what
//! `request::get` runs first, so a build reports the `E079` sentence a run
//! reports, with its own words.

use crate::runtime::Target;

/// The scheme a URL names: `http://` or `https://`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scheme {
    Http,
    Https,
}

impl Scheme {
    /// The port a URL of this scheme names when it names none.
    pub(crate) fn default_port(self) -> u16 {
        match self {
            Scheme::Http => 80,
            Scheme::Https => 443,
        }
    }
}

/// One endpoint, as the URL where the call is named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    /// The URL exactly as written, so a failure quotes it.
    url: String,
    scheme: Scheme,
    host: Host,
    port: u16,
    /// The request target: the path and the query, always starting with `/`.
    target: String,
    /// The `Authorization: Basic` token a URL with `user:pass@` names, already
    /// in base64: the userinfo as it was written, without the `@`.
    authorization: Option<String>,
}

/// Where the URL points: the four bytes of an address, or the name a resolver
/// has to read where the request is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Host {
    Address([u8; 4]),
    Name(String),
}

impl Endpoint {
    /// The `Host` header value: the port only when it is not 80.
    fn host(&self) -> String {
        let host = match &self.host {
            Host::Address(address) => format!(
                "{}.{}.{}.{}",
                address[0], address[1], address[2], address[3]
            ),
            Host::Name(name) => name.clone(),
        };
        if self.port == self.scheme.default_port() {
            host
        } else {
            format!("{}:{}", host, self.port)
        }
    }

    /// The scheme the URL named.
    #[allow(dead_code)]
    pub(crate) fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// True when the endpoint is `https://`, so its connection needs TLS.
    pub(crate) fn secure(&self) -> bool {
        self.scheme == Scheme::Https
    }

    /// The `Authorization` header a URL with `user:pass@` names, or nothing:
    /// the credentials are the userinfo written before the `@`, sent as
    /// Basic authentication.
    fn authorization(&self) -> String {
        match &self.authorization {
            Some(token) => format!("Authorization: Basic {}\r\n", token),
            None => String::new(),
        }
    }

    /// The whole request, written out where the call is: one `GET`, one
    /// `Host`, the credentials when the URL names them, `Connection: close`
    /// so the answer ends where the server closes the connection, and then
    /// the blank line that ends the head.
    pub(crate) fn request_text(&self) -> String {
        format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\n{}Connection: close\r\n\r\n",
            self.target,
            self.host(),
            self.authorization()
        )
    }

    /// The sixteen bytes of the `sockaddr_in` a `connect` takes: the family,
    /// the port in network order, the four address bytes in network order,
    /// then the eight zero bytes the structure pads with. `None` when the URL
    /// names a host, whose address is only known where the request is sent.
    pub(crate) fn sockaddr(&self) -> Option<[u8; 16]> {
        let Host::Address(address) = &self.host else {
            return None;
        };
        let mut bytes = [0u8; 16];
        // `AF_INET` in the machine's own byte order: `sin_family`'s 16 bits.
        bytes[0..2].copy_from_slice(&2u16.to_ne_bytes());
        bytes[2..4].copy_from_slice(&self.port.to_be_bytes());
        bytes[4..8].copy_from_slice(address);
        Some(bytes)
    }

    /// The host without its port: what `WinHttpConnect` names when the
    /// connection is opened.
    pub(crate) fn connect_host(&self) -> String {
        match &self.host {
            Host::Address(address) => format!(
                "{}.{}.{}.{}",
                address[0], address[1], address[2], address[3]
            ),
            Host::Name(name) => name.clone(),
        }
    }

    /// The request target, always starting with `/`.
    pub(crate) fn target(&self) -> &str {
        &self.target
    }

    /// The extra headers a WinHTTP request carries: the `Authorization`
    /// header when the URL names userinfo, plus the POST content type.
    pub(crate) fn winhttp_headers(&self, post: bool) -> String {
        let mut headers = self.authorization();
        if post {
            headers.push_str("Content-Type: application/x-www-form-urlencoded\r\n");
        }
        headers
    }

    /// The host name a resolver has to read, when the URL names one.
    pub(crate) fn name(&self) -> Option<&str> {
        match &self.host {
            Host::Name(name) => Some(name),
            Host::Address(_) => None,
        }
    }

    /// The port the connection goes to.
    pub(crate) fn port(&self) -> u16 {
        self.port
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
            "POST {} HTTP/1.1\r\nHost: {}\r\n{}Content-Type: application/x-www-form-urlencoded\r\nContent-Length: ",
            self.target,
            self.host(),
            self.authorization()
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
pub(crate) fn check(url: &str, target: Target) -> Result<Endpoint, String> {
    read(url, "get", target)
}

/// The `post` spelling of [`check`]: the same URL rules, with the method named
/// in a refusal.
pub(crate) fn check_post(url: &str, target: Target) -> Result<Endpoint, String> {
    read(url, "post", target)
}

fn read(url: &str, method: &str, target: Target) -> Result<Endpoint, String> {
    let endpoint = parse(url, method)?;
    // `https://` is WinHTTP's on Windows (N5). A Linux image links neither a
    // TLS stack nor WinHTTP, so it is still refused where the URL is written.
    if endpoint.secure() && target != Target::WindowsX86_64 {
        return Err(unsupported(
            method,
            "an \"https://\" URL (no TLS stack is linked into a compiled program)",
        ));
    }
    Ok(endpoint)
}

/// Read the endpoint out of `url`, including an `https://` URL: [`read`]
/// decides whether this target can send it. The analyzer uses this directly so
/// an `https://` URL reaches the target check in `gen`.
pub(crate) fn parse(url: &str, method: &str) -> Result<Endpoint, String> {
    crate::stdlib::request::check_url(url)?;
    let (scheme, rest) = if let Some(rest) = url.strip_prefix("http://") {
        (Scheme::Http, rest)
    } else if let Some(rest) = url.strip_prefix("https://") {
        (Scheme::Https, rest)
    } else {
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
    // The userinfo is everything before the last `@`. It travels as Basic
    // authentication, so the `Host` header still names only the host.
    let (authorization, authority) = match authority.rsplit_once('@') {
        Some((userinfo, host)) if !userinfo.is_empty() => {
            (Some(base64(userinfo)), host)
        }
        Some((_, host)) => (None, host),
        None => (None, authority),
    };
    let (host, port) = match authority.rfind(':') {
        Some(at) => (&authority[..at], Some(&authority[at + 1..])),
        None => (authority, None),
    };
    let host = host_value(host, method)?;
    let port = match port {
        None | Some("") => scheme.default_port(),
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
        scheme,
        host,
        port,
        target,
        authorization,
    })
}

/// Whether the program sends an HTTP request at all: a `request` program
/// imports `winhttp.dll` on Windows so its runtime can call WinHTTP (N5-1).
pub(crate) fn uses(program: &crate::ir::mir::MirProgram) -> bool {
    program
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.insts)
        .any(|instruction| match instruction {
            crate::ir::mir::MirInst::HttpGet { .. } => true,
            crate::ir::mir::MirInst::LibCall { lib, .. } => {
                crate::stdlib::resolve_library(lib, &program.libraries) == Some("request")
            }
            _ => false,
        })
}

/// `text` in base64, the encoding `Authorization: Basic` names. The whole
/// userinfo is encoded as written, so `user:pass` becomes `dXNlcjpwYXNz`; a
/// user name alone (no colon) is sent as itself.
fn base64(text: &str) -> String {
    const ALPHABET: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        let bits = (u32::from(chunk[0]) << 16) | (u32::from(second) << 8) | u32::from(third);
        out.push(ALPHABET[(bits >> 18) as usize & 63] as char);
        out.push(ALPHABET[(bits >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(bits >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[bits as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The host half of the URL: a dotted address's four bytes, or the name a
/// resolver reads where the request is sent. An IPv6 address and an empty
/// host are refused with `E177`, because neither can become a connection.
fn host_value(host: &str, method: &str) -> Result<Host, String> {
    if host.is_empty() {
        return Err(unsupported(method, "a URL with no host"));
    }
    if host.starts_with('[') {
        return Err(unsupported(
            method,
            "an IPv6 address (a compiled client sends over IPv4 only)",
        ));
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() == 4 {
        let mut bytes = [0u8; 4];
        let mut dotted = true;
        for (index, part) in parts.iter().enumerate() {
            match part.parse::<u8>() {
                Ok(value) => bytes[index] = value,
                // One part that is not a byte is a name a resolver reads, so
                // the whole host goes to the resolver.
                Err(_) => {
                    dotted = false;
                    break;
                }
            }
        }
        if dotted {
            return Ok(Host::Address(bytes));
        }
    }
    Ok(Host::Name(host.to_string()))
}

fn unsupported(method: &str, what: &str) -> String {
    crate::shared::errors::native_unsupported(&format!("an HTTP {} to {}", method, what))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(url: &str) -> Endpoint {
        check(url, Target::LinuxX86_64).expect("a dotted address over http is one endpoint")
    }

    #[test]
    fn a_dotted_address_and_its_target_are_read_out_of_the_url() {
        let endpoint = endpoint("http://127.0.0.1:8795/users/42?x=1");
        let bytes = endpoint.sockaddr().expect("a dotted address is an address");
        assert_eq!(&bytes[4..8], &[127, 0, 0, 1]);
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
        let bytes = endpoint("http://127.0.0.1:8795/a")
            .sockaddr()
            .expect("a dotted address is an address");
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
    fn an_https_url_splits_with_443_and_hides_the_default_port() {
        let secure = parse("https://127.0.0.1/a#top", "get").expect("the split reads https");
        assert_eq!(secure.scheme(), Scheme::Https);
        assert!(secure.secure());
        assert_eq!(secure.port(), 443);
        assert_eq!(secure.target, "/a");
        assert_eq!(secure.host(), "127.0.0.1");
        assert_eq!(
            secure.request_text(),
            "GET /a HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            secure.failure(4),
            "E080 request ၏ GET \"https://127.0.0.1/a#top\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း 4)"
        );
    }

    #[test]
    fn an_explicit_https_port_and_basic_auth_stay_in_the_split() {
        let secure = parse("https://user:pass@example.com:8443/users/42?x=1", "post")
            .expect("the split reads https");
        assert_eq!(secure.port(), 8443);
        assert_eq!(secure.host(), "example.com:8443");
        assert_eq!(secure.target, "/users/42?x=1");
        assert_eq!(
            secure.post_head(),
            "POST /users/42?x=1 HTTP/1.1\r\nHost: example.com:8443\r\nAuthorization: Basic dXNlcjpwYXNz\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: "
        );
        assert_eq!(
            secure.post_failure(2),
            "E081 request ၏ POST \"https://user:pass@example.com:8443/users/42?x=1\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း 2)"
        );
        let bare = parse("https://example.com?q=1", "get").expect("one endpoint");
        assert_eq!(bare.target, "/?q=1");
        assert_eq!(bare.host(), "example.com");
    }

    #[test]
    fn an_http_url_still_names_80() {
        let plain = parse("http://127.0.0.1/a", "get").expect("one endpoint");
        assert_eq!(plain.scheme(), Scheme::Http);
        assert!(!plain.secure());
        assert_eq!(plain.port(), 80);
        assert_eq!(plain.host(), "127.0.0.1");
    }

    #[test]
    fn https_is_refused_on_linux_and_sent_on_windows() {
        let refused = check("https://127.0.0.1/a", Target::LinuxX86_64)
            .expect_err("https needs TLS");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("TLS"), "{}", refused);
        let refused = check_post("https://127.0.0.1/a", Target::LinuxX86_64)
            .expect_err("https needs TLS");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("TLS"), "{}", refused);
        let built = check("https://127.0.0.1/a", Target::WindowsX86_64)
            .expect("Windows sends https through WinHTTP");
        assert!(built.secure());
        let posted = check_post("https://127.0.0.1/a", Target::WindowsX86_64)
            .expect("Windows sends https through WinHTTP");
        assert!(posted.secure());
        assert_eq!(
            posted.winhttp_headers(true),
            "Content-Type: application/x-www-form-urlencoded\r\n"
        );
        assert_eq!(posted.winhttp_headers(false), "");
        let authed = parse("https://user:pass@example.com:8443/a?q=1", "get")
            .expect("one endpoint");
        assert_eq!(authed.connect_host(), "example.com");
        assert_eq!(authed.target(), "/a?q=1");
        assert_eq!(
            authed.winhttp_headers(false),
            "Authorization: Basic dXNlcjpwYXNz\r\n"
        );
        assert_eq!(
            authed.winhttp_headers(true),
            "Authorization: Basic dXNlcjpwYXNz\r\nContent-Type: application/x-www-form-urlencoded\r\n"
        );
    }

    #[test]
    fn a_host_name_is_kept_for_the_resolver_where_the_request_is_sent() {
        let named = endpoint("http://localhost:8795/a");
        assert_eq!(named.name(), Some("localhost"));
        assert_eq!(named.port(), 8795);
        assert_eq!(named.sockaddr(), None, "the address is not known yet");
        assert_eq!(
            named.request_text(),
            "GET /a HTTP/1.1\r\nHost: localhost:8795\r\nConnection: close\r\n\r\n"
        );
        // Four parts that are not bytes are a name, not a refusal: the
        // resolver decides whether the name exists.
        assert_eq!(endpoint("http://1.2.3.400/a").name(), Some("1.2.3.400"));
    }

    #[test]
    fn an_ipv6_address_and_a_url_without_a_host_are_refused_with_e177() {
        let ipv6 = check("http://[::1]:8795/a", Target::LinuxX86_64)
            .expect_err("IPv6 is not in the slice");
        assert!(ipv6.starts_with("E177"), "{}", ipv6);
        assert!(ipv6.contains("IPv6"), "{}", ipv6);
        let empty = check("http:///a", Target::LinuxX86_64).expect_err("no host");
        assert!(empty.starts_with("E177"), "{}", empty);
        assert!(empty.contains("no host"), "{}", empty);
    }

    #[test]
    fn the_url_the_interpreter_refuses_is_refused_with_its_sentence() {
        assert_eq!(
            check("", Target::LinuxX86_64).expect_err("an empty url"),
            "E079 request ၏ url တန်ဖိုးသည် ဗလာ ဖြစ်နေပါသည်။ URL တစ်ခု ပေးပါ။"
        );
        let refused = check("ftp://127.0.0.1/a", Target::LinuxX86_64)
            .expect_err("no client for that scheme");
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
        let named = check_post("http://localhost/a", Target::LinuxX86_64)
            .expect("a host name is one endpoint");
        assert_eq!(named.name(), Some("localhost"));
        let refused = check_post("http://[::1]/a", Target::LinuxX86_64)
            .expect_err("IPv6 is not in the slice");
        assert!(refused.starts_with("E177"), "{}", refused);
        assert!(refused.contains("an HTTP post"), "{}", refused);
        assert!(check_post("https://127.0.0.1/a", Target::LinuxX86_64)
            .expect_err("https needs TLS")
            .contains("TLS"));
        assert_eq!(
            check_post("http://127.0.0.1:8795/a?x=1", Target::LinuxX86_64)
                .expect("one endpoint")
                .target,
            "/a?x=1"
        );
    }

    #[test]
    fn a_user_name_and_password_become_basic_authorization() {
        let authed = endpoint("http://user:pass@127.0.0.1:8795/a");
        assert_eq!(
            authed.request_text(),
            "GET /a HTTP/1.1\r\nHost: 127.0.0.1:8795\r\nAuthorization: Basic dXNlcjpwYXNz\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            authed.post_head(),
            "POST /a HTTP/1.1\r\nHost: 127.0.0.1:8795\r\nAuthorization: Basic dXNlcjpwYXNz\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: "
        );
    }

    #[test]
    fn a_url_without_userinfo_sends_no_authorization_header() {
        let plain = endpoint("http://127.0.0.1/a");
        assert!(!plain.request_text().contains("Authorization"));
        // An empty userinfo names no credentials at all.
        let empty = endpoint("http://@127.0.0.1/a");
        assert!(!empty.request_text().contains("Authorization"));
        assert_eq!(empty.host(), "127.0.0.1");
    }

    #[test]
    fn the_base64_token_is_the_standard_encoding() {
        assert_eq!(base64(""), "");
        assert_eq!(base64("a"), "YQ==");
        assert_eq!(base64("ab"), "YWI=");
        assert_eq!(base64("abc"), "YWJj");
        assert_eq!(base64("user:pass"), "dXNlcjpwYXNz");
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
