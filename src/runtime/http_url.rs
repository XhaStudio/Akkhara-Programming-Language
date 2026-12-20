//! The run-time URL reader for compiled `request` calls: step 8I-4 of the
//! native plan (`Step.md`).
//!
//! A URL written as a constant has its endpoint built at compile time
//! (`crate::backend::request_url`). Any other URL -- a parameter, a `+` of two
//! texts, a value read out of a collection -- is read here, where the request
//! is sent, by the two routines below:
//!
//! * `rt_http_url_get(tag, word, line)` -- a `GET`; `rdi` the URL's tag, `rsi`
//!   its word, `rdx` the source line. Answers the `request-response` object,
//!   or `null` with the error pending (`E079`, `E080`).
//! * `rt_http_url_post(tag, word, body, line)` -- a `POST`; `rdi`/`rsi` the
//!   URL, `rdx` the body text, `rcx` the line. A failed POST is the library's
//!   `E081`.
//!
//! The URL rules are the compile-time ones, read at run time instead:
//!
//! * an empty URL, or one that does not start with `http://` or `https://`,
//!   is the library's `E079` sentence (the URL is quoted for a wrong scheme);
//! * a URL that is not text (a value read at run time holds something else)
//!   is `E079` too;
//! * `https://` goes through WinHTTP on Windows (`rt_winhttp_request`); a
//!   Linux image links no TLS stack, so there it fails like any request that
//!   could not be sent (`E080` for `get`, `E081` for `post`);
//! * the fragment is dropped, the first `/` or `?` ends the authority, the
//!   userinfo before the last `@` becomes `Authorization: Basic <base64>`,
//!   the port is the digits after the last `:` (80 when absent or empty);
//! * a four-part dotted host whose parts are bytes becomes a `sockaddr_in`
//!   right here; any other host goes to `rt_net_lookup`, which resolves it on
//!   Windows. A Linux runtime links no resolver, so a name fails there with
//!   `E080`, where a constant name is refused at build time instead;
//! * a port that is not a number below 65536, or an empty host, fails the
//!   request the same way (`E080`/`E081`).
//!
//! The request text and the failure sentence are joined with the string
//! builder (`rt_sb_*`) and `rt_concat_str`; the bytes sent and the answer read
//! are `rt_http_get`'s, exactly as for a constant URL.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::value::TAG_STR;
use crate::runtime::Target;

/// The library's own sentences, in the pieces a run-time URL is quoted into.
/// The test at the bottom checks every piece against `check_url` and the
/// compile-time failure text, so the two paths cannot drift apart.
const E079_EMPTY: &str =
    "E079 request ၏ url တန်ဖိုးသည် ဗလာ ဖြစ်နေပါသည်။ URL တစ်ခု ပေးပါ။";
const E079_NOT_TEXT: &str = "E079 request ၏ url သည် စာသား မဟုတ်ပါ။";
const E079_PRE: &str = "E079 request ၏ url \"";
const E079_SUF: &str = "\" သည် \"http://\" သို့မဟုတ် \"https://\" ဖြင့် မစပါ။";
const E080_PRE: &str = "E080 request ၏ GET \"";
const E081_PRE: &str = "E081 request ၏ POST \"";
const FAIL_MID: &str = "\" တောင်းဆိုမှု မအောင်မြင်ပါ (လိုင်း ";
const FAIL_END: &str = ")";

/// The stack slots the routine keeps its state in. Every register is
/// caller-saved, so nothing survives a call except in one of these.
const S_URL: i32 = -8;
const S_LINE: i32 = -16;
const S_BODY: i32 = -24;
const S_IS_POST: i32 = -32;
const S_URL_LEN: i32 = -40;
const S_URL_PTR: i32 = -48;
const S_REST_PTR: i32 = -56;
const S_REST_LEN: i32 = -64;
const S_HP_PTR: i32 = -72;
const S_HP_LEN: i32 = -80;
const S_AUTH_PTR: i32 = -88;
const S_AUTH_LEN: i32 = -96;
const S_HOST_PTR: i32 = -104;
const S_HOST_LEN: i32 = -112;
const S_PORT: i32 = -120;
const S_TARGET_PTR: i32 = -128;
const S_TARGET_LEN: i32 = -136;
const S_ADDR: i32 = -144;
const S_REQUEST: i32 = -152;
const S_MESSAGE: i32 = -160;
const S_TOKEN: i32 = -168;
const S_PIECE: i32 = -176;
const S_DIGITS: i32 = -184;
const S_I: i32 = -192;
const S_LAST: i32 = -200;
const S_TMP: i32 = -208;
const S_OCTET0: i32 = -216;
const S_OCTET1: i32 = -224;
const S_OCTET2: i32 = -232;
const S_OCTET3: i32 = -240;
const S_TMP2: i32 = -248;
const S_TMP3: i32 = -256;
const S_OK: i32 = -264;
/// Non-zero when the URL named `https://`; the split is the same, the default
/// port becomes 443 and Windows sends it through WinHTTP.
const S_HTTPS: i32 = -300;
/// The builder's three words: capacity, length, block.
const BUILDER: i32 = -292;
/// The WinHTTP parts a dynamic `https://` URL builds: method, host, port,
/// target, headers (the message and identity are filled in by the send).
const S_WH_METHOD: i32 = -312;
const S_WH_HOST: i32 = -320;
const S_WH_TARGET: i32 = -328;
const S_WH_HEADERS: i32 = -336;
const S_PARTS: i32 = -400;
const S_WINREADY: i32 = -408;
/// The frame size: a multiple of 16, down past the WinHTTP slots.
const FRAME: u32 = 0x200;

/// The interned offsets and blobs the routine names.
struct Names {
    e079_empty: u32,
    e079_not_text: u32,
    e079_pre: u32,
    e079_suf: u32,
    e080_pre: u32,
    e081_pre: u32,
    fail_mid: u32,
    fail_end: u32,
    id_e079: u32,
    id_e080: u32,
    id_e081: u32,
    http_raw: u32,
    https_raw: u32,
    get_method: u32,
    post_method: u32,
    head_mid: u32,
    colon: u32,
    crlf: u32,
    auth_pre: u32,
    conn_close: u32,
    post_mid: u32,
    post_tail: u32,
    root: u32,
    alphabet: u32,
    win_get: u32,
    win_post: u32,
    content_type: u32,
}

/// `rt_raise_panic` with a static sentence, then `null` in `rax`.
fn raise_static(code: &mut Code, message: u32, identity: u32) {
    code.mov_data_address(RAX, message);
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// The builder's address into `rdi`.
fn builder_rdi(code: &mut Code) {
    code.mov_rr(RDI, RBP);
    code.sub_imm32(RDI, -BUILDER);
}

/// Append one interned constant to the builder.
fn append_const(code: &mut Code, offset: u32) {
    builder_rdi(code);
    code.mov_data_address(RSI, offset);
    code.call("rt_sb_append");
}

/// Append the string whose descriptor waits in `slot`.
fn append_at(code: &mut Code, slot: i32) {
    builder_rdi(code);
    code.load(RSI, slot);
    code.call("rt_sb_append");
}

/// Load the scheme's default port (80 for `http`, 443 for `https`) into `rax`
/// and store it in `S_PORT`.
fn store_default_port(code: &mut Code, tag: &str) {
    code.load(RAX, S_HTTPS);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, &format!("{tag}_80"));
    code.mov_imm32_zero(RAX, 443);
    code.jmp(&format!("{tag}_done"));
    code.label(&format!("{tag}_80"));
    code.mov_imm32_zero(RAX, 80);
    code.label(&format!("{tag}_done"));
    code.store(S_PORT, RAX);
}

/// Emit both run-time URL routines. `target` and `uses_request` decide whether
/// an `https://` URL calls WinHTTP (a Windows program that sends a request) or
/// fails like a request that cannot connect.
pub(crate) fn emit(code: &mut Code, data: &mut Data, target: Target, uses_request: bool) {
    let winhttp = target == Target::WindowsX86_64 && uses_request;
    let names = Names {
        e079_empty: data.intern(E079_EMPTY),
        e079_not_text: data.intern(E079_NOT_TEXT),
        e079_pre: data.intern(E079_PRE),
        e079_suf: data.intern(E079_SUF),
        e080_pre: data.intern(E080_PRE),
        e081_pre: data.intern(E081_PRE),
        fail_mid: data.intern(FAIL_MID),
        fail_end: data.intern(FAIL_END),
        id_e079: data.intern("E079"),
        id_e080: data.intern("E080"),
        id_e081: data.intern("E081"),
        http_raw: data.blob(b"http://"),
        https_raw: data.blob(b"https://"),
        get_method: data.intern("GET "),
        post_method: data.intern("POST "),
        head_mid: data.intern(" HTTP/1.1\r\nHost: "),
        colon: data.intern(":"),
        crlf: data.intern("\r\n"),
        auth_pre: data.intern("Authorization: Basic "),
        conn_close: data.intern("Connection: close\r\n\r\n"),
        post_mid: data.intern(
            "Content-Type: application/x-www-form-urlencoded\r\nContent-Length: ",
        ),
        post_tail: data.intern("\r\nConnection: close\r\n\r\n"),
        root: data.intern("/"),
        alphabet: data.blob(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"),
        win_get: data.intern("GET"),
        win_post: data.intern("POST"),
        content_type: data.intern("Content-Type: application/x-www-form-urlencoded\r\n"),
    };

    // `rt_http_url_get(tag, word, line)`.
    code.label("rt_http_url_get");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(FRAME);
    code.store(S_URL, RSI);
    code.store(S_LINE, RDX);
    code.xor_rr(RAX, RAX);
    code.store(S_BODY, RAX);
    code.store(S_IS_POST, RAX);
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_NE, "hu_not_text");
    code.jmp("hu_common");

    // `rt_http_url_post(tag, word, body, line)`.
    code.label("rt_http_url_post");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(FRAME);
    code.store(S_URL, RSI);
    code.store(S_BODY, RDX);
    code.store(S_LINE, RCX);
    code.mov_imm32(RAX, 1);
    code.store(S_IS_POST, RAX);
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_NE, "hu_not_text");

    code.label("hu_common");
    // Neither scheme until the prefix check says otherwise.
    code.xor_rr(RAX, RAX);
    code.store(S_HTTPS, RAX);
    code.store(S_WINREADY, RAX);
    // The URL's length; an empty one is the library's `E079`.
    code.load(RAX, S_URL);
    code.load_ptr(RAX, RAX);
    code.store(S_URL_LEN, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_empty");
    code.load(RAX, S_URL);
    code.add_imm8(RAX, 8);
    code.store(S_URL_PTR, RAX);

    // A text of only spaces and controls is empty, as `trim().is_empty()` is.
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_trim_loop");
    code.load(R10, S_I);
    code.load(R11, S_URL_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_empty");
    code.load(R11, S_URL_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 0x20);
    code.jcc(CC_A, "hu_prefix_check");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_trim_loop");

    // `http://` or `https://`; anything else is the quoted `E079`.
    code.label("hu_prefix_check");
    code.load(RAX, S_URL_LEN);
    code.cmp_imm32(RAX, 7);
    code.jcc(CC_L, "hu_bad_prefix");
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_http_cmp");
    code.load(R10, S_I);
    code.cmp_imm32(R10, 7);
    code.jcc(CC_GE, "hu_http_ok");
    code.load(R11, S_URL_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.mov_data_address(R11, names.http_raw);
    code.load_byte_index(RCX, R11, R10);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "hu_try_https");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_http_cmp");
    code.label("hu_http_ok");
    code.load(RAX, S_URL_PTR);
    code.add_imm8(RAX, 7);
    code.store(S_REST_PTR, RAX);
    code.load(RAX, S_URL_LEN);
    code.sub_imm8(RAX, 7);
    code.store(S_REST_LEN, RAX);
    code.jmp("hu_after_scheme");
    code.label("hu_try_https");
    code.load(RAX, S_URL_LEN);
    code.cmp_imm32(RAX, 8);
    code.jcc(CC_L, "hu_bad_prefix");
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_https_cmp");
    code.load(R10, S_I);
    code.cmp_imm32(R10, 8);
    code.jcc(CC_GE, "hu_https_ok");
    code.load(R11, S_URL_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.mov_data_address(R11, names.https_raw);
    code.load_byte_index(RCX, R11, R10);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "hu_bad_prefix");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_https_cmp");
    code.label("hu_https_ok");
    code.mov_imm32(RAX, 1);
    code.store(S_HTTPS, RAX);
    code.load(RAX, S_URL_PTR);
    code.add_imm8(RAX, 8);
    code.store(S_REST_PTR, RAX);
    code.load(RAX, S_URL_LEN);
    code.sub_imm8(RAX, 8);
    code.store(S_REST_LEN, RAX);

    // The fragment never travels: cut the rest at the first `#`.
    code.label("hu_after_scheme");
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_frag_loop");
    code.load(R10, S_I);
    code.load(R11, S_REST_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_frag_done");
    code.load(R11, S_REST_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, '#' as i32);
    code.jcc(CC_E, "hu_frag_cut");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_frag_loop");
    code.label("hu_frag_cut");
    code.load(R10, S_I);
    code.store(S_REST_LEN, R10);
    code.label("hu_frag_done");

    // The authority runs to the first `/` or `?`; the rest is the target.
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_split_loop");
    code.load(R10, S_I);
    code.load(R11, S_REST_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_split_end");
    code.load(R11, S_REST_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, '/' as i32);
    code.jcc(CC_E, "hu_split_hit");
    code.cmp_imm32(RAX, '?' as i32);
    code.jcc(CC_E, "hu_split_hit");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_split_loop");
    code.label("hu_split_hit");
    code.load(R11, S_REST_PTR);
    code.store(S_HP_PTR, R11);
    code.load(R10, S_I);
    code.store(S_HP_LEN, R10);
    code.add_rr(R11, R10);
    code.store(S_TARGET_PTR, R11);
    code.load(R11, S_REST_LEN);
    code.sub_rr(R11, R10);
    code.store(S_TARGET_LEN, R11);
    code.jmp("hu_split_done");
    code.label("hu_split_end");
    code.load(R11, S_REST_PTR);
    code.store(S_HP_PTR, R11);
    code.load(R11, S_REST_LEN);
    code.store(S_HP_LEN, R11);
    code.xor_rr(RAX, RAX);
    code.store(S_TARGET_PTR, RAX);
    code.store(S_TARGET_LEN, RAX);
    code.label("hu_split_done");

    // The userinfo is everything before the last `@` in the authority.
    code.mov_imm32(RAX, -1);
    code.store(S_LAST, RAX);
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_at_loop");
    code.load(R10, S_I);
    code.load(R11, S_HP_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_at_done");
    code.load(R11, S_HP_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, '@' as i32);
    code.jcc(CC_NE, "hu_at_next");
    code.load(R10, S_I);
    code.store(S_LAST, R10);
    code.label("hu_at_next");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_at_loop");
    code.label("hu_at_done");
    code.load(R10, S_LAST);
    code.cmp_imm32(R10, -1);
    code.jcc(CC_E, "hu_no_auth");
    code.load(R11, S_HP_PTR);
    code.store(S_AUTH_PTR, R11);
    code.store(S_AUTH_LEN, R10);
    code.inc(R10);
    code.add_rr(R11, R10);
    code.store(S_HP_PTR, R11);
    code.load(R11, S_HP_LEN);
    code.sub_rr(R11, R10);
    code.store(S_HP_LEN, R11);
    code.load(R10, S_AUTH_LEN);
    code.test_rr(R10, R10);
    code.jcc(CC_NE, "hu_hostport_ready");
    code.xor_rr(RAX, RAX);
    code.store(S_AUTH_PTR, RAX);
    code.jmp("hu_hostport_ready");
    code.label("hu_no_auth");
    code.xor_rr(RAX, RAX);
    code.store(S_AUTH_PTR, RAX);
    code.store(S_AUTH_LEN, RAX);
    code.label("hu_hostport_ready");

    // The port is the digits after the last `:`; none, or none after the
    // colon, names 80.
    code.mov_imm32(RAX, -1);
    code.store(S_LAST, RAX);
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.label("hu_colon_loop");
    code.load(R10, S_I);
    code.load(R11, S_HP_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_colon_done");
    code.load(R11, S_HP_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, ':' as i32);
    code.jcc(CC_NE, "hu_colon_next");
    code.load(R10, S_I);
    code.store(S_LAST, R10);
    code.label("hu_colon_next");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_colon_loop");
    code.label("hu_colon_done");
    code.load(R10, S_LAST);
    code.cmp_imm32(R10, -1);
    code.jcc(CC_NE, "hu_colon_found");
    code.load(R11, S_HP_PTR);
    code.store(S_HOST_PTR, R11);
    code.load(R11, S_HP_LEN);
    code.store(S_HOST_LEN, R11);
    store_default_port(code, "hu_default_a");
    code.jmp("hu_host_ready");
    code.label("hu_colon_found");
    code.load(R11, S_HP_PTR);
    code.store(S_HOST_PTR, R11);
    code.store(S_HOST_LEN, R10);
    store_default_port(code, "hu_default_b");
    code.load(R11, S_HP_LEN);
    code.sub_rr(R11, R10);
    code.sub_imm8(R11, 1);
    code.test_rr(R11, R11);
    code.jcc(CC_E, "hu_host_ready");
    code.xor_rr(RAX, RAX);
    code.store(S_PORT, RAX);
    code.load(RAX, S_LAST);
    code.inc(RAX);
    code.store(S_I, RAX);
    code.mov_imm32(RAX, 1);
    code.store(S_TMP2, RAX);
    code.label("hu_port_loop");
    code.load(R10, S_I);
    code.load(R11, S_HP_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_port_done");
    code.load(R11, S_HP_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, '0' as i32);
    code.jcc(CC_L, "hu_port_bad");
    code.cmp_imm32(RAX, '9' as i32);
    code.jcc(CC_G, "hu_port_bad");
    code.sub_imm32(RAX, 48);
    code.load(RCX, S_PORT);
    code.mov_imm32_zero(R8, 10);
    code.imul_rr(RCX, R8);
    code.add_rr(RCX, RAX);
    code.store(S_PORT, RCX);
    code.mov_imm32_zero(R8, 65535);
    code.cmp_rr(RCX, R8);
    code.jcc(CC_A, "hu_port_bad");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_port_loop");
    code.label("hu_port_bad");
    code.xor_rr(RAX, RAX);
    code.store(S_TMP2, RAX);
    code.store(S_PORT, RAX);
    code.label("hu_port_done");
    code.load(RAX, S_TMP2);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_fail");
    code.label("hu_host_ready");
    code.load(RAX, S_HOST_LEN);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_fail");

    // WinHTTP resolves the host itself and does not need a `sockaddr_in`, so
    // an `https://` URL skips the address parse and the name lookup below.
    code.load(RAX, S_HTTPS);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "hu_address_ready");

    // A dotted host of four byte parts is an address; anything else is a
    // name. The four octets wait in their slots until the parse ends.
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.store(S_TMP, R10);
    code.store(S_TMP2, R10);
    code.store(S_TMP3, R10);
    code.mov_imm32(RAX, 1);
    code.store(S_OK, RAX);
    code.label("hu_ip_loop");
    code.load(R10, S_I);
    code.load(R11, S_HOST_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_ip_end");
    code.load(R11, S_HOST_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, '.' as i32);
    code.jcc(CC_E, "hu_ip_dot");
    code.cmp_imm32(RAX, '0' as i32);
    code.jcc(CC_L, "hu_ip_bad");
    code.cmp_imm32(RAX, '9' as i32);
    code.jcc(CC_G, "hu_ip_bad");
    code.sub_imm32(RAX, 48);
    code.load(RCX, S_TMP2);
    code.mov_imm32_zero(R8, 10);
    code.imul_rr(RCX, R8);
    code.add_rr(RCX, RAX);
    code.store(S_TMP2, RCX);
    code.mov_imm32_zero(R8, 255);
    code.cmp_rr(RCX, R8);
    code.jcc(CC_G, "hu_ip_bad");
    code.load(RAX, S_TMP3);
    code.inc(RAX);
    code.store(S_TMP3, RAX);
    code.jmp("hu_ip_next");
    code.label("hu_ip_dot");
    code.load(RAX, S_TMP3);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_ip_bad");
    code.load(RAX, S_TMP);
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_GE, "hu_ip_bad");
    code.load(RCX, S_TMP);
    code.cmp_imm32(RCX, 0);
    code.jcc(CC_NE, "hu_ip_p1");
    code.load(RAX, S_TMP2);
    code.store(S_OCTET0, RAX);
    code.jmp("hu_ip_stored");
    code.label("hu_ip_p1");
    code.cmp_imm32(RCX, 1);
    code.jcc(CC_NE, "hu_ip_p2");
    code.load(RAX, S_TMP2);
    code.store(S_OCTET1, RAX);
    code.jmp("hu_ip_stored");
    code.label("hu_ip_p2");
    code.cmp_imm32(RCX, 2);
    code.jcc(CC_NE, "hu_ip_p3");
    code.load(RAX, S_TMP2);
    code.store(S_OCTET2, RAX);
    code.jmp("hu_ip_stored");
    code.label("hu_ip_p3");
    code.load(RAX, S_TMP2);
    code.store(S_OCTET3, RAX);
    code.label("hu_ip_stored");
    code.load(RAX, S_TMP);
    code.inc(RAX);
    code.store(S_TMP, RAX);
    code.xor_rr(R10, R10);
    code.store(S_TMP2, R10);
    code.store(S_TMP3, R10);
    code.jmp("hu_ip_next");
    code.label("hu_ip_bad");
    code.xor_rr(RAX, RAX);
    code.store(S_OK, RAX);
    code.jmp("hu_ip_end");
    code.label("hu_ip_next");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("hu_ip_loop");
    code.label("hu_ip_end");
    code.load(RAX, S_OK);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_name");
    code.load(RAX, S_TMP3);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_name");
    code.load(RAX, S_TMP);
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_NE, "hu_name");
    code.load(RAX, S_TMP2);
    code.store(S_OCTET3, RAX);

    // The dotted address: family and port in network order, the octets
    // above them, and zero padding (`rt_alloc` hands back zeroed bytes).
    code.mov_imm32_zero(RDI, 16);
    code.call("rt_alloc");
    code.store(S_TMP, RAX);
    code.load(RCX, S_OCTET0);
    code.load(RAX, S_OCTET1);
    code.shl_imm(RAX, 8);
    code.or_rr(RCX, RAX);
    code.load(RAX, S_OCTET2);
    code.shl_imm(RAX, 16);
    code.or_rr(RCX, RAX);
    code.load(RAX, S_OCTET3);
    code.shl_imm(RAX, 24);
    code.or_rr(RCX, RAX);
    code.shl_imm(RCX, 32);
    code.load(RDX, S_PORT);
    code.mov_rr(RAX, RDX);
    code.and_imm32(RAX, 0xff);
    code.shl_imm(RAX, 8);
    code.shr_imm(RDX, 8);
    code.and_imm32(RDX, 0xff);
    code.or_rr(RAX, RDX);
    code.shl_imm(RAX, 16);
    code.or_rr(RCX, RAX);
    code.add_imm32(RCX, 2);
    code.load(RDX, S_TMP);
    code.store_ptr(RDX, RCX);
    code.store(S_ADDR, RDX);
    code.jmp("hu_address_ready");

    // A name: a zero-ended copy the resolver can read. On Windows
    // `rt_net_lookup` answers the address, or `0` when the name has none; a
    // Linux runtime has no resolver, so `0` fails the request there.
    code.label("hu_name");
    code.load(RDI, S_HOST_LEN);
    code.add_imm8(RDI, 9);
    code.call("rt_alloc");
    code.store(S_TMP, RAX);
    code.load(RCX, S_HOST_LEN);
    code.store_ptr(RAX, RCX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.load(RSI, S_HOST_PTR);
    code.load(RCX, S_HOST_LEN);
    code.rep_movsb();
    code.load(RDI, S_TMP);
    code.load(RSI, S_PORT);
    code.call("rt_net_lookup");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_fail");
    code.store(S_ADDR, RAX);
    code.label("hu_address_ready");

    // The `Authorization: Basic` token: the userinfo in base64, written into
    // a descriptor of its own.
    code.load(RAX, S_AUTH_LEN);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_no_token");
    code.load(RDI, S_AUTH_LEN);
    code.add_imm8(RDI, 2);
    code.mov_rr(RAX, RDI);
    code.cqo();
    code.mov_imm32_zero(RCX, 3);
    code.idiv(RCX);
    code.shl_imm(RAX, 2);
    code.store(S_TMP, RAX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 9);
    code.call("rt_alloc");
    code.store(S_TOKEN, RAX);
    code.load(RCX, S_TMP);
    code.store_ptr(RAX, RCX);
    code.xor_rr(R9, R9);
    code.xor_rr(R10, R10);
    code.store(S_I, R10);
    code.store(S_LAST, R10);
    code.label("hu_b64_loop");
    code.load(R10, S_I);
    code.load(R11, S_AUTH_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "hu_token_ready");
    code.sub_rr(R11, R10);
    code.store(S_TMP2, R11);
    code.load(R10, S_AUTH_PTR);
    code.load(R11, S_I);
    code.add_rr(R10, R11);
    code.load_byte_index(RAX, R10, R9);
    code.shl_imm(RAX, 16);
    code.xor_rr(RCX, RCX);
    code.load(RDX, S_TMP2);
    code.cmp_imm32(RDX, 1);
    code.jcc(CC_LE, "hu_b64_b1_done");
    code.mov_rr(R11, R10);
    code.add_imm8(R11, 1);
    code.load_byte_index(RCX, R11, R9);
    code.label("hu_b64_b1_done");
    code.shl_imm(RCX, 8);
    code.or_rr(RAX, RCX);
    code.xor_rr(RDX, RDX);
    code.load(RCX, S_TMP2);
    code.cmp_imm32(RCX, 2);
    code.jcc(CC_LE, "hu_b64_b2_done");
    code.mov_rr(R11, R10);
    code.add_imm8(R11, 2);
    code.load_byte_index(RDX, R11, R9);
    code.label("hu_b64_b2_done");
    code.or_rr(RAX, RDX);
    code.store(S_TMP3, RAX);
    code.load(R11, S_TOKEN);
    code.add_imm8(R11, 8);
    code.load(RCX, S_LAST);
    code.add_rr(R11, RCX);
    code.mov_data_address(R10, names.alphabet);
    code.load(RAX, S_TMP3);
    code.shr_imm(RAX, 18);
    code.and_imm32(RAX, 63);
    code.load_byte_index(RDX, R10, RAX);
    code.store_byte_index(R11, R9, RDX);
    code.load(RAX, S_TMP3);
    code.shr_imm(RAX, 12);
    code.and_imm32(RAX, 63);
    code.load_byte_index(RDX, R10, RAX);
    code.mov_rr(RSI, R11);
    code.add_imm8(RSI, 1);
    code.store_byte_index(RSI, R9, RDX);
    code.mov_rr(RSI, R11);
    code.add_imm8(RSI, 2);
    code.load(RDX, S_TMP2);
    code.cmp_imm32(RDX, 1);
    code.jcc(CC_LE, "hu_b64_eq2");
    code.load(RAX, S_TMP3);
    code.shr_imm(RAX, 6);
    code.and_imm32(RAX, 63);
    code.load_byte_index(RDX, R10, RAX);
    code.store_byte_index(RSI, R9, RDX);
    code.jmp("hu_b64_c3");
    code.label("hu_b64_eq2");
    code.mov_imm32_zero(RDX, '=' as u32);
    code.store_byte_index(RSI, R9, RDX);
    code.label("hu_b64_c3");
    code.mov_rr(RSI, R11);
    code.add_imm8(RSI, 3);
    code.load(RDX, S_TMP2);
    code.cmp_imm32(RDX, 2);
    code.jcc(CC_LE, "hu_b64_eq3");
    code.load(RAX, S_TMP3);
    code.and_imm32(RAX, 63);
    code.load_byte_index(RDX, R10, RAX);
    code.store_byte_index(RSI, R9, RDX);
    code.jmp("hu_b64_next");
    code.label("hu_b64_eq3");
    code.mov_imm32_zero(RDX, '=' as u32);
    code.store_byte_index(RSI, R9, RDX);
    code.label("hu_b64_next");
    code.load(R10, S_I);
    code.add_imm32(R10, 3);
    code.store(S_I, R10);
    code.load(R10, S_LAST);
    code.add_imm32(R10, 4);
    code.store(S_LAST, R10);
    code.jmp("hu_b64_loop");
    code.label("hu_no_token");
    code.xor_rr(R10, R10);
    code.store(S_TOKEN, R10);
    code.label("hu_token_ready");
    // Windows sends `https://` through WinHTTP; elsewhere it takes the failure
    // path without building a plain HTTP request to the TLS port.
    code.load(RAX, S_HTTPS);
    code.test_rr(RAX, RAX);
    if winhttp {
        code.jcc(CC_NE, "hu_winhttp_prepare");
    } else {
        code.jcc(CC_NE, "hu_https_stub");
    }

    // The request text, joined piece by piece: method, target, host, the
    // port when it is not 80, the credentials when there are any, and the
    // body of a POST between its length and `Connection: close`.
    code.mov_rr(RDI, RBP);
    code.sub_imm32(RDI, -BUILDER);
    code.call("rt_sb_init");
    code.load(RAX, S_IS_POST);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_app_get");
    append_const(code, names.post_method);
    code.jmp("hu_app_target");
    code.label("hu_app_get");
    append_const(code, names.get_method);
    code.label("hu_app_target");
    code.load(RAX, S_TARGET_LEN);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "hu_target_some");
    append_const(code, names.root);
    code.jmp("hu_app_head_mid");
    code.label("hu_target_some");
    code.load(R11, S_TARGET_PTR);
    code.xor_rr(R9, R9);
    code.load_byte_index(RAX, R11, R9);
    code.cmp_imm32(RAX, '?' as i32);
    code.jcc(CC_NE, "hu_target_plain");
    append_const(code, names.root);
    code.label("hu_target_plain");
    code.load(RDI, S_TARGET_PTR);
    code.load(RSI, S_TARGET_LEN);
    code.call("rt_http_slice");
    code.store(S_PIECE, RAX);
    append_at(code, S_PIECE);
    code.label("hu_app_head_mid");
    append_const(code, names.head_mid);
    code.load(RDI, S_HOST_PTR);
    code.load(RSI, S_HOST_LEN);
    code.call("rt_http_slice");
    code.store(S_PIECE, RAX);
    append_at(code, S_PIECE);
    code.load(RAX, S_PORT);
    code.mov_imm32_zero(RCX, 80);
    code.load(R11, S_HTTPS);
    code.test_rr(R11, R11);
    code.jcc(CC_E, "hu_app_port_ready");
    code.mov_imm32_zero(RCX, 443);
    code.label("hu_app_port_ready");
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_E, "hu_app_crlf");
    append_const(code, names.colon);
    code.load(RAX, S_PORT);
    code.call("rt_str_int");
    code.store(S_DIGITS, RAX);
    append_at(code, S_DIGITS);
    code.label("hu_app_crlf");
    append_const(code, names.crlf);
    code.load(RAX, S_AUTH_LEN);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_app_body");
    append_const(code, names.auth_pre);
    append_at(code, S_TOKEN);
    append_const(code, names.crlf);
    code.label("hu_app_body");
    code.load(RAX, S_IS_POST);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "hu_app_get_end");
    append_const(code, names.post_mid);
    code.load(RAX, S_BODY);
    code.load_ptr(RAX, RAX);
    code.call("rt_str_int");
    code.store(S_DIGITS, RAX);
    append_at(code, S_DIGITS);
    append_const(code, names.post_tail);
    append_at(code, S_BODY);
    code.jmp("hu_app_finish");
    code.label("hu_app_get_end");
    append_const(code, names.conn_close);
    code.label("hu_app_finish");
    code.mov_rr(RDI, RBP);
    code.sub_imm32(RDI, -BUILDER);
    code.call("rt_sb_finish");
    code.store(S_REQUEST, RAX);
    code.jmp("hu_send_block");

    // A failure that never reached the socket (a name with no address, an
    // https URL, a bad port) sends nothing: a null address makes the connect
    // fail, and `rt_http_get` raises the same sentence through the same path.
    code.label("hu_fail");
    code.xor_rr(RAX, RAX);
    code.store(S_ADDR, RAX);
    code.store(S_REQUEST, RAX);

    // The failure sentence: `E080`/`E081`, the URL quoted, and the line.
    code.label("hu_send_block");
    code.label("hu_message");
    code.load(RAX, S_IS_POST);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "hu_msg_post");
    code.mov_data_address(RAX, names.e080_pre);
    code.jmp("hu_msg_go");
    code.label("hu_msg_post");
    code.mov_data_address(RAX, names.e081_pre);
    code.label("hu_msg_go");
    code.load(RCX, S_URL);
    code.call("rt_concat_str");
    code.store(S_MESSAGE, RAX);
    code.load(RAX, S_MESSAGE);
    code.mov_data_address(RCX, names.fail_mid);
    code.call("rt_concat_str");
    code.store(S_MESSAGE, RAX);
    code.load(RAX, S_LINE);
    code.call("rt_str_int");
    code.mov_rr(RCX, RAX);
    code.load(RAX, S_MESSAGE);
    code.call("rt_concat_str");
    code.store(S_MESSAGE, RAX);
    code.load(RAX, S_MESSAGE);
    code.mov_data_address(RCX, names.fail_end);
    code.call("rt_concat_str");
    code.store(S_MESSAGE, RAX);

    if winhttp {
        code.load(RAX, S_HTTPS);
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, "hu_https_call");
    }
    code.jmp("hu_http_call");

    // Send plain HTTP; `rt_http_get` answers the response object, or `null`
    // with the error pending.
    code.label("hu_http_call");
    code.load(RDI, S_REQUEST);
    code.load(RSI, S_ADDR);
    code.load(RDX, S_MESSAGE);
    code.load(RAX, S_IS_POST);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "hu_ident_post");
    code.mov_data_address(RCX, names.id_e080);
    code.jmp("hu_ident_ready");
    code.label("hu_ident_post");
    code.mov_data_address(RCX, names.id_e081);
    code.label("hu_ident_ready");
    code.call("rt_http_get");
    code.leave();
    code.ret();

    if winhttp {
        // Windows `https://`: fill in the failure sentence and identity, then
        // send through WinHTTP. A split failure before the parts were built
        // raises the same sentence without opening a connection.
        code.label("hu_https_call");
        code.load(RAX, S_WINREADY);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, "hu_https_abort");
        code.load(RAX, S_MESSAGE);
        code.store(S_PARTS + 40, RAX);
        code.load(RAX, S_IS_POST);
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, "hu_https_post_id");
        code.mov_data_address(RCX, names.id_e080);
        code.jmp("hu_https_id");
        code.label("hu_https_post_id");
        code.mov_data_address(RCX, names.id_e081);
        code.label("hu_https_id");
        code.store(S_PARTS + 48, RCX);
        code.lea_disp32(RDI, RBP, S_PARTS);
        code.load(RSI, S_BODY);
        code.call("rt_winhttp_request");
        code.leave();
        code.ret();

        code.label("hu_https_abort");
        code.load(RAX, S_MESSAGE);
        code.load(RCX, S_IS_POST);
        code.test_rr(RCX, RCX);
        code.jcc(CC_NE, "hu_https_abort_post");
        code.mov_data_address(RCX, names.id_e080);
        code.jmp("hu_https_abort_id");
        code.label("hu_https_abort_post");
        code.mov_data_address(RCX, names.id_e081);
        code.label("hu_https_abort_id");
        code.call("rt_raise_panic");
        code.xor_rr(RAX, RAX);
        code.leave();
        code.ret();

        // Build the descriptors and parts block `rt_winhttp_request` reads.
        code.label("hu_winhttp_prepare");
        code.mov_imm32_zero(RAX, 1);
        code.store(S_WINREADY, RAX);
        code.load(RAX, S_IS_POST);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, "hu_wh_method_get");
        code.mov_data_address(RAX, names.win_post);
        code.jmp("hu_wh_method_done");
        code.label("hu_wh_method_get");
        code.mov_data_address(RAX, names.win_get);
        code.label("hu_wh_method_done");
        code.store(S_WH_METHOD, RAX);
        code.load(RDI, S_HOST_PTR);
        code.load(RSI, S_HOST_LEN);
        code.call("rt_http_slice");
        code.store(S_WH_HOST, RAX);
        code.load(RAX, S_TARGET_LEN);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, "hu_wh_target_root");
        code.load(RDI, S_TARGET_PTR);
        code.load(RSI, S_TARGET_LEN);
        code.call("rt_http_slice");
        code.store(S_WH_TARGET, RAX);
        code.load(R11, S_TARGET_PTR);
        code.xor_rr(R9, R9);
        code.load_byte_index(RAX, R11, R9);
        code.cmp_imm32(RAX, '?' as i32);
        code.jcc(CC_NE, "hu_wh_target_done");
        code.mov_data_address(RAX, names.root);
        code.load(RCX, S_WH_TARGET);
        code.call("rt_concat_str");
        code.store(S_WH_TARGET, RAX);
        code.jmp("hu_wh_target_done");
        code.label("hu_wh_target_root");
        code.mov_data_address(RAX, names.root);
        code.store(S_WH_TARGET, RAX);
        code.label("hu_wh_target_done");
        builder_rdi(code);
        code.call("rt_sb_init");
        code.load(RAX, S_AUTH_LEN);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, "hu_wh_no_auth");
        append_const(code, names.auth_pre);
        append_at(code, S_TOKEN);
        append_const(code, names.crlf);
        code.label("hu_wh_no_auth");
        code.load(RAX, S_IS_POST);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, "hu_wh_no_ct");
        append_const(code, names.content_type);
        code.label("hu_wh_no_ct");
        builder_rdi(code);
        code.call("rt_sb_finish");
        code.load_ptr(RCX, RAX);
        code.test_rr(RCX, RCX);
        code.jcc(CC_NE, "hu_wh_headers_keep");
        code.xor_rr(RAX, RAX);
        code.label("hu_wh_headers_keep");
        code.store(S_WH_HEADERS, RAX);
        code.load(RAX, S_WH_METHOD);
        code.store(S_PARTS, RAX);
        code.load(RAX, S_WH_HOST);
        code.store(S_PARTS + 8, RAX);
        code.load(RAX, S_PORT);
        code.store(S_PARTS + 16, RAX);
        code.load(RAX, S_WH_TARGET);
        code.store(S_PARTS + 24, RAX);
        code.load(RAX, S_WH_HEADERS);
        code.store(S_PARTS + 32, RAX);
        code.jmp("hu_message");
    }

    // The https placeholder for a target without WinHTTP (Linux): no
    // connection, the same failure sentence.
    code.label("hu_https_stub");
    code.xor_rr(RAX, RAX);
    code.store(S_ADDR, RAX);
    code.store(S_REQUEST, RAX);
    code.jmp("hu_message");

    // The `E079` exits: an empty URL, a value that is not text, and a URL
    // whose scheme is neither `http://` nor `https://`.
    code.label("hu_empty");
    raise_static(code, names.e079_empty, names.id_e079);
    code.label("hu_not_text");
    raise_static(code, names.e079_not_text, names.id_e079);
    code.label("hu_bad_prefix");
    code.mov_data_address(RAX, names.e079_pre);
    code.load(RCX, S_URL);
    code.call("rt_concat_str");
    code.mov_data_address(RCX, names.e079_suf);
    code.call("rt_concat_str");
    code.mov_data_address(RCX, names.id_e079);
    code.call("rt_raise_panic");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_time_sentences_are_the_libraries() {
        assert_eq!(
            crate::stdlib::request::check_url("").expect_err("an empty URL"),
            E079_EMPTY
        );
        assert_eq!(
            format!("{}{}{}", E079_PRE, "x", E079_SUF),
            crate::stdlib::request::check_url("x").expect_err("no scheme")
        );
        let endpoint =
            crate::backend::request_url::check("http://127.0.0.1/a", Target::WindowsX86_64)
                .expect("one endpoint");
        assert_eq!(
            format!("{}{}{}{}{}", E080_PRE, "http://127.0.0.1/a", FAIL_MID, 7, FAIL_END),
            endpoint.failure(7)
        );
        let posted =
            crate::backend::request_url::check_post("http://127.0.0.1/a", Target::WindowsX86_64)
                .expect("one endpoint");
        assert_eq!(
            format!("{}{}{}{}{}", E081_PRE, "http://127.0.0.1/a", FAIL_MID, 3, FAIL_END),
            posted.post_failure(3)
        );
    }
}
