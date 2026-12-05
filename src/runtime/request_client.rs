//! The HTTP client for compiled programs: step 5 of the native plan
//! (`Step.md`).
//!
//! `rt_http_get(request, address, message, identity)` sends one request and
//! answers the library's `request-response` object -- `အခြေအနေကုဒ်` (an int),
//! `အကြောင်းအရာ` (the body text) and `အောင်မြင်မှု` (true below 400) -- so a
//! compiled program reads an answer exactly as an interpreted one does.
//!
//! The request line and the socket address are built where the call is
//! (`crate::backend::request_url`), so nothing here formats text: `request`
//! is one string descriptor holding the whole `GET` line, `address` the
//! sixteen bytes of the `sockaddr_in`, and `message`/`identity` what a
//! network failure reports. A failure is raised through `rt_raise_panic`, so
//! a `try` takes it like any other raise, and the routine answers `null`
//! with the error pending.
//!
//! The answer is read until the server closes the connection, which is what
//! the request's `Connection: close` asks for. So `Content-Length` and
//! chunked bodies are not decoded -- the bytes after the head are the body as
//! they arrive -- and an answer larger than [`RESPONSE_LIMIT`] fails the
//! request instead of being cut short. There is no time limit either: the
//! interpreter's client gives up after twenty seconds, while a compiled
//! program waits for the connection to close.
//!
//! * `rt_http_get` -- the whole request, as the object above.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, R8, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::value::{TAG_BOOL, TAG_INT, TAG_STR};

/// How large an answer may be, in bytes. A longer one fails the request,
/// because the buffer is one allocation out of the heap the program carries.
const RESPONSE_LIMIT: u32 = 32 * 1024;

/// The interpreter's class and field names for the object this builds (see
/// `RESP_CLASS` and its three fields in `crate::interp`).
const CLASS: &str = "request-response";
const FIELD_STATUS: &str = "အခြေအနေကုဒ်";
const FIELD_BODY: &str = "အကြောင်းအရာ";
const FIELD_OK: &str = "အောင်မြင်မှု";

/// Emit `rt_http_get`. The strings are interned once per executable, so a
/// program that sends several requests still carries one copy of each field
/// name.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let names = Names {
        class: data.intern(CLASS),
        status: data.intern(FIELD_STATUS),
        body: data.intern(FIELD_BODY),
        ok: data.intern(FIELD_OK),
        empty: data.intern(""),
    };
    let crlf2 = data.blob(b"\r\n\r\n");
    let space = data.blob(b" ");
    emit_get(code, &names, crlf2, space);
    emit_post(code);
}

/// `rt_http_post_request`: `rdi` the head (up to the length's digits), `rsi`
/// the tail and `rdx` the body text; the whole request as a fresh string in
/// `rax`. The body's byte count is written between the head and the tail, so
/// `Content-Length` is the length of the text the program actually sends.
pub(crate) fn emit_post(code: &mut Code) {
    code.label("rt_http_post_request");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    // The builder is three words at `rbp - 80` (capacity, length, block).
    code.lea_disp8(RDI, RBP, -80);
    code.call("rt_sb_init");
    code.load(RAX, -24);
    code.load_ptr(RAX, RAX);
    code.call("rt_str_int");
    code.store(-32, RAX);
    for slot in [-8i32, -32, -16, -24] {
        code.lea_disp8(RDI, RBP, -80);
        code.load(RSI, slot);
        code.call("rt_sb_append");
    }
    code.lea_disp8(RDI, RBP, -80);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
}

/// The interned strings the routine names.
struct Names {
    class: u32,
    status: u32,
    body: u32,
    ok: u32,
    empty: u32,
}

/// `rt_http_get`: `rdi` the request descriptor, `rsi` the `sockaddr`, `rdx`
/// the failure message, `rcx` its identity -- `rax` the response object.
fn emit_get(code: &mut Code, names: &Names, crlf2: u32, space: u32) {
    code.label("rt_http_get");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 request, -16 address, -24 message, -32 identity, -40 connection,
    // -48 buffer, -56 total read, -64 sent, -72 digit index, -80 status,
    // -88 body descriptor, -96 object, -104 body start, -112 first digit.
    code.sub_rsp(0x80);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);

    // The connection: one socket, connected to the address.
    code.load(RDI, -16);
    code.call("rt_net_connect");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_get_fail_before");
    code.store(-40, RAX);

    // One buffer for the answer, and then the whole request goes out.
    code.mov_imm32(RDI, RESPONSE_LIMIT as i32);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);

    code.label("http_get_send");
    code.load(R10, -64);
    code.load(R11, -8);
    // The descriptor's first word is its length.
    code.load_ptr(RAX, R11);
    code.cmp_rr(R10, RAX);
    code.jcc(CC_GE, "http_get_read");
    code.mov_rr(RDX, RAX);
    code.sub_rr(RDX, R10);
    code.add_imm32(R11, 8);
    code.add_rr(R11, R10);
    code.mov_rr(RSI, R11);
    code.load(RDI, -40);
    code.call("rt_net_send");
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "http_get_fail");
    code.load(R10, -64);
    code.add_rr(R10, RAX);
    code.store(-64, R10);
    code.jmp("http_get_send");

    // Read until the server closes the connection.
    code.label("http_get_read");
    code.xor_rr(RAX, RAX);
    code.store(-56, RAX);
    code.label("http_get_read_loop");
    code.load(RDI, -40);
    code.load(RSI, -48);
    code.load(R10, -56);
    code.add_rr(RSI, R10);
    code.mov_imm32(RDX, RESPONSE_LIMIT as i32);
    code.sub_rr(RDX, R10);
    code.call("rt_net_recv");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "http_get_fail");
    code.jcc(CC_E, "http_get_parse");
    code.load(R10, -56);
    code.add_rr(R10, RAX);
    code.store(-56, R10);
    code.jmp("http_get_read_loop");

    // The blank line that ends the head: everything after it is the body.
    code.label("http_get_parse");
    code.load(RDI, -48);
    code.load(RSI, -56);
    code.mov_data_address(RDX, crlf2);
    code.mov_imm32(RCX, 4);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_get_fail");
    code.add_imm32(RAX, 4);
    code.store(-104, RAX);

    // The status: the first space ends `HTTP/1.1`, then the digits run to
    // the first byte that is not one.
    code.load(RDI, -48);
    code.load(RSI, -56);
    code.mov_data_address(RDX, space);
    code.mov_imm32(RCX, 1);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_get_fail");
    code.inc(RAX);
    code.store(-112, RAX);
    code.store(-72, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-80, RAX);

    code.label("http_get_digits");
    code.load(R10, -72);
    code.load(R11, -56);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "http_get_digits_done");
    code.load(R11, -48);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 48);
    code.jcc(CC_L, "http_get_digits_done");
    code.cmp_imm32(RAX, 57);
    code.jcc(CC_G, "http_get_digits_done");
    code.sub_imm32(RAX, 48);
    code.mov_imm32(R8, 10);
    code.load(RCX, -80);
    code.imul_rr(RCX, R8);
    code.add_rr(RCX, RAX);
    code.store(-80, RCX);
    code.load(R10, -72);
    code.inc(R10);
    code.store(-72, R10);
    code.jmp("http_get_digits");

    // At least one digit: the index has to have moved past the space.
    code.label("http_get_digits_done");
    code.load(R10, -72);
    code.load(R11, -112);
    code.cmp_rr(R10, R11);
    code.jcc(CC_E, "http_get_fail");

    // The body: from the blank line to the end of what arrived.
    code.load(R10, -56);
    code.load(R11, -104);
    code.cmp_rr(R10, R11);
    code.jcc(CC_E, "http_get_empty");
    code.sub_rr(R10, R11);
    code.mov_rr(RSI, R10);
    code.load(RDI, -48);
    code.add_rr(RDI, R11);
    code.call("rt_http_slice");
    code.store(-88, RAX);
    code.jmp("http_get_object");

    code.label("http_get_empty");
    code.mov_data_address(RAX, names.empty);
    code.store(-88, RAX);

    // The object, with the interpreter's three fields.
    code.label("http_get_object");
    code.mov_data_address(RDI, names.class);
    code.call("rt_obj_new");
    code.store(-96, RAX);

    code.load(RDI, -96);
    code.mov_data_address(RSI, names.status);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -80);
    code.call("rt_obj_set");

    code.load(RDI, -96);
    code.mov_data_address(RSI, names.body);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.load(RCX, -88);
    code.call("rt_obj_set");

    // `အောင်မြင်မှု` is true below 400, exactly as the library has it.
    code.load(RCX, -80);
    code.cmp_imm32(RCX, 400);
    code.jcc(CC_L, "http_get_true");
    code.xor_rr(RCX, RCX);
    code.jmp("http_get_flag");
    code.label("http_get_true");
    code.mov_imm32(RCX, 1);
    code.label("http_get_flag");
    code.load(RDI, -96);
    code.mov_data_address(RSI, names.ok);
    code.mov_imm32(RDX, TAG_BOOL as i32);
    code.call("rt_obj_set");

    code.load(RDI, -40);
    code.call("rt_net_close");
    code.load(RAX, -96);
    code.leave();
    code.ret();

    // A request that could not be sent or read: close what was opened, leave
    // the interpreter's `E080` pending, and answer `null`.
    code.label("http_get_fail");
    code.load(RDI, -40);
    code.call("rt_net_close");
    code.label("http_get_fail_before");
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.call("rt_raise_panic");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}
