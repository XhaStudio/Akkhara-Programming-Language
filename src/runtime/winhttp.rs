//! WinHTTP for compiled Windows programs: step N5 of `plan[NEXT].md`.
//!
//! `https://` is served by `winhttp.dll`, imported the same way the other
//! DLLs are: one loader-filled `.data` slot per entry point, grouped into one
//! import descriptor. The slots are reserved only for a Windows program that
//! sends an HTTP request (`request_url::uses`), so a program without `request`
//! keeps its two DLLs (`kernel32.dll`, `ws2_32.dll`).
//!
//! * `rt_winhttp_utf16` -- `rdi` a text descriptor, `rax` a `{length, utf16...}`
//!   block and `rdx` its unit count without the terminating zero.
//! * `rt_winhttp_request` -- `rdi` a seven-word parts block (method, host,
//!   port, target, extra headers or 0, failure message, identity) and `rsi`
//!   the body descriptor or 0. It opens a WinHTTP session, connects, sends the
//!   request, reads the status and body, and answers the library's
//!   `request-response` object: `အခြေအနေကုဒ်`, `အကြောင်းအရာ` and
//!   `အောင်မြင်မှု`. On failure it closes what it opened, raises the failure
//!   sentence through `rt_raise_panic` (`E080`/`E081`) and answers `null`.
//!
//! WinHTTP validates the server certificate with the system trust store (no
//! option turns that off here), resolves the host and uses the system proxy.
//! The request uses `WINHTTP_FLAG_SECURE`, and the body is capped at
//! [`RESPONSE_LIMIT`] bytes like the plain HTTP client.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{
    Code, Data, Import, RAX, RBP, RCX, RDI, RDX, R8, R9, R10, R11, RSI,
};
use crate::runtime::print::call_import;
use crate::runtime::value::{TAG_BOOL, TAG_INT, TAG_STR};
use crate::runtime::Target;

/// `CP_UTF8`, the code page `MultiByteToWideChar` converts from.
const CP_UTF8: u32 = 65001;

/// How large an answer may be, in bytes, the same cap as the plain HTTP client.
const RESPONSE_LIMIT: u32 = 32 * 1024;

/// `WINHTTP_FLAG_SECURE`: the request is sent over TLS.
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;

/// `WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER`.
const QUERY_STATUS_NUMBER: u32 = 0x2000_0013;

/// The library's own `request-response` shape.
const CLASS: &str = "request-response";
const FIELD_STATUS: &str = "အခြေအနေကုဒ်";
const FIELD_BODY: &str = "အကြောင်းအရာ";
const FIELD_OK: &str = "အောင်မြင်မှု";

/// The agent name WinHTTP reports.
const AGENT: &str = "Akkhara";

/// The `winhttp.dll` entry points the runtime calls, as loader-filled `.data`
/// slots. Every one is `None` on Linux and for a program without `request`.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct WinHttpApi {
    pub(crate) open: Option<u32>,
    pub(crate) connect: Option<u32>,
    pub(crate) open_request: Option<u32>,
    pub(crate) send_request: Option<u32>,
    pub(crate) receive_response: Option<u32>,
    pub(crate) query_headers: Option<u32>,
    pub(crate) read_data: Option<u32>,
    pub(crate) query_data_available: Option<u32>,
    pub(crate) close: Option<u32>,
}

/// The entry point names, in the order their slots are reserved. `object::pe`
/// requires one DLL's slots to be one contiguous `FirstThunk` run.
const FUNCTIONS: [&str; 9] = [
    "WinHttpOpen",
    "WinHttpConnect",
    "WinHttpOpenRequest",
    "WinHttpSendRequest",
    "WinHttpReceiveResponse",
    "WinHttpQueryHeaders",
    "WinHttpReadData",
    "WinHttpQueryDataAvailable",
    "WinHttpCloseHandle",
];

/// Reserve the nine `winhttp.dll` slots, or none on Linux or for a program
/// that never calls `request`.
pub(crate) fn declare_imports(
    data: &mut Data,
    imports: &mut Vec<Import>,
    target: Target,
    uses_request: bool,
) -> WinHttpApi {
    if target != Target::WindowsX86_64 || !uses_request {
        return WinHttpApi::default();
    }
    let mut slots = [0u32; 9];
    for (index, name) in FUNCTIONS.iter().enumerate() {
        let slot = data.reserve_slot();
        imports.push(Import {
            dll: "winhttp.dll",
            name,
            slot,
        });
        slots[index] = slot;
    }
    WinHttpApi {
        open: Some(slots[0]),
        connect: Some(slots[1]),
        open_request: Some(slots[2]),
        send_request: Some(slots[3]),
        receive_response: Some(slots[4]),
        query_headers: Some(slots[5]),
        read_data: Some(slots[6]),
        query_data_available: Some(slots[7]),
        close: Some(slots[8]),
    }
}

struct Names {
    class: u32,
    status: u32,
    body: u32,
    ok: u32,
    empty: u32,
    agent: u32,
}

pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    target: Target,
    api: WinHttpApi,
    multi_to_wide: Option<u32>,
) {
    if target != Target::WindowsX86_64 || api.open.is_none() {
        return;
    }
    let Some(to_wide) = multi_to_wide else {
        return;
    };
    let names = Names {
        class: data.intern(CLASS),
        status: data.intern(FIELD_STATUS),
        body: data.intern(FIELD_BODY),
        ok: data.intern(FIELD_OK),
        empty: data.intern(""),
        agent: data.intern(AGENT),
    };
    emit_utf16(code, to_wide);
    emit_request(code, &api, &names);
}

/// `rt_winhttp_utf16`: `rdi` a text descriptor, `rax` a `{length, utf16...}`
/// block and `rdx` the number of UTF-16 units, without the terminating zero.
fn emit_utf16(code: &mut Code, to_wide: u32) {
    code.label("rt_winhttp_utf16");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the descriptor, -16 the unit count, -24 the wide block; the two
    // stack arguments of `MultiByteToWideChar` (the destination and its
    // length) are at `[rsp + 0x20]` and `[rsp + 0x28]`, above the shadow
    // space every Windows call wants.
    code.sub_rsp(128);
    code.store(-8, RDI);
    // The units to convert: a first call with no destination.
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.mov_rr(R8, RDI);
    code.add_imm32(R8, 8);
    code.load_ptr(R9, RDI);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    call_import(code, to_wide);
    code.store(-16, RAX);
    // The block: the length, the units and the terminating zero.
    code.mov_rr(RDI, RAX);
    code.shl_imm(RDI, 1);
    code.add_imm32(RDI, 10);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.load(RCX, -16);
    code.store_ptr(RAX, RCX);
    // The conversion itself, one unit longer for the terminating zero.
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.load(R8, -8);
    code.add_imm32(R8, 8);
    code.load(R9, -8);
    code.load_ptr(R9, R9);
    code.load(RAX, -24);
    code.add_imm32(RAX, 8);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -16);
    code.inc(RAX);
    code.store_rsp(0x28, RAX);
    call_import(code, to_wide);
    code.load(RAX, -24);
    code.load(RDX, -16);
    code.leave();
    code.ret();
}

// The frame slots `rt_winhttp_request` keeps its state in. Frame size 0x180
// keeps these words well above the 32-byte shadow space at `rsp`.
const P_PARTS: i32 = -8;
const P_SESSION: i32 = -16;
const P_CONNECT: i32 = -24;
const P_REQUEST: i32 = -32;
const P_STATUS: i32 = -40;
const P_TOTAL: i32 = -48;
const P_BUFFER: i32 = -56;
const P_AV: i32 = -64;
const P_READ: i32 = -72;
const P_LEN: i32 = -80;
const P_AGENT_W: i32 = -88;
const P_VERB_W: i32 = -96;
const P_HOST_W: i32 = -104;
const P_PATH_W: i32 = -112;
const P_HEAD_W: i32 = -120;
const P_BODY: i32 = -128;
const P_OBJ: i32 = -136;
const P_FRAME: u32 = 0x180;

/// `rt_winhttp_request(parts, body)`: `rdi` the parts block, `rsi` the body
/// descriptor or 0 -> `rax` the response object, or `null` with the failure
/// sentence raised.
fn emit_request(code: &mut Code, api: &WinHttpApi, names: &Names) {
    let open = api.open.unwrap();
    let connect = api.connect.unwrap();
    let open_request = api.open_request.unwrap();
    let send_request = api.send_request.unwrap();
    let receive_response = api.receive_response.unwrap();
    let query_headers = api.query_headers.unwrap();
    let read_data = api.read_data.unwrap();
    let query_data_available = api.query_data_available.unwrap();
    let close = api.close.unwrap();

    code.label("rt_winhttp_request");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(P_FRAME);
    code.store(P_PARTS, RDI);
    code.store(P_BODY, RSI);
    for slot in [
        P_SESSION, P_CONNECT, P_REQUEST, P_STATUS, P_TOTAL, P_BUFFER, P_AV, P_READ, P_OBJ,
    ] {
        code.xor_rr(RAX, RAX);
        code.store(slot, RAX);
    }

    // Convert the agent, verb, host, target and headers to UTF-16.
    code.mov_data_address(RDI, names.agent);
    code.call("rt_winhttp_utf16");
    code.store(P_AGENT_W, RAX);
    for (offset, slot) in [(0, P_VERB_W), (8, P_HOST_W), (24, P_PATH_W)] {
        code.load(RDI, P_PARTS);
        code.load_ptr_disp32(RDI, RDI, offset);
        code.call("rt_winhttp_utf16");
        code.store(slot, RAX);
    }
    code.load(R10, P_PARTS);
    code.load_ptr_disp32(RDI, R10, 32);
    code.test_rr(RDI, RDI);
    code.jcc(CC_E, "wh_no_headers_w");
    code.call("rt_winhttp_utf16");
    code.store(P_HEAD_W, RAX);
    code.jmp("wh_headers_w_done");
    code.label("wh_no_headers_w");
    code.xor_rr(RAX, RAX);
    code.store(P_HEAD_W, RAX);
    code.label("wh_headers_w_done");

    // The session: default proxy settings, the agent name.
    code.load(RAX, P_AGENT_W);
    code.add_imm32(RAX, 8);
    code.mov_rr(RCX, RAX);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    call_import(code, open);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");
    code.store(P_SESSION, RAX);

    // The connection: the host and the explicit port (443 by default).
    code.load(RCX, P_SESSION);
    code.load(RDX, P_HOST_W);
    code.add_imm32(RDX, 8);
    code.load(R10, P_PARTS);
    code.load_ptr_disp32(R8, R10, 16);
    code.xor_rr(R9, R9);
    call_import(code, connect);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");
    code.store(P_CONNECT, RAX);

    // The request: the verb, the path and `WINHTTP_FLAG_SECURE`.
    code.load(RCX, P_CONNECT);
    code.load(RDX, P_VERB_W);
    code.add_imm32(RDX, 8);
    code.load(R8, P_PATH_W);
    code.add_imm32(R8, 8);
    code.xor_rr(R9, R9);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    code.mov_imm32_zero(RAX, WINHTTP_FLAG_SECURE);
    code.store_rsp(0x30, RAX);
    call_import(code, open_request);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");
    code.store(P_REQUEST, RAX);

    // Send: the headers (or none), then the body (or none).
    code.load(RCX, P_REQUEST);
    code.load(RAX, P_HEAD_W);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_send_no_head");
    code.mov_rr(RDX, RAX);
    code.add_imm32(RDX, 8);
    code.load_ptr(R8, RAX);
    code.jmp("wh_send_head_set");
    code.label("wh_send_no_head");
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.label("wh_send_head_set");
    code.load(RAX, P_BODY);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_send_no_body");
    code.mov_rr(R9, RAX);
    code.add_imm32(R9, 8);
    code.load_ptr(R10, RAX);
    code.store_rsp(0x20, R10);
    code.store_rsp(0x28, R10);
    code.jmp("wh_send_body_set");
    code.label("wh_send_no_body");
    code.xor_rr(R9, R9);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    code.label("wh_send_body_set");
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x30, RAX);
    code.load(RCX, P_REQUEST);
    call_import(code, send_request);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");

    code.load(RCX, P_REQUEST);
    code.xor_rr(RDX, RDX);
    call_import(code, receive_response);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");

    // The status code, read as a DWORD.
    code.load(RCX, P_REQUEST);
    code.mov_imm32_zero(RDX, QUERY_STATUS_NUMBER);
    code.xor_rr(R8, R8);
    code.lea_disp32(R9, RBP, P_STATUS);
    code.mov_imm32_zero(RAX, 4);
    code.store(P_LEN, RAX);
    code.lea_disp32(RAX, RBP, P_LEN);
    code.store_rsp(0x20, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x28, RAX);
    call_import(code, query_headers);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");

    // The body, up to `RESPONSE_LIMIT` bytes.
    code.mov_imm32_zero(RDI, RESPONSE_LIMIT);
    code.call("rt_alloc");
    code.store(P_BUFFER, RAX);
    code.label("wh_read_loop");
    code.xor_rr(RAX, RAX);
    code.store(P_AV, RAX);
    code.load(RCX, P_REQUEST);
    code.lea_disp32(RDX, RBP, P_AV);
    call_import(code, query_data_available);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");
    code.load(RAX, P_AV);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_read_done");
    code.mov_imm32_zero(R10, RESPONSE_LIMIT);
    code.load(R11, P_TOTAL);
    code.sub_rr(R10, R11);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "wh_fail");
    code.mov_rr(R8, RAX);
    code.cmp_rr(R8, R10);
    code.jcc(CC_LE, "wh_read_fit");
    code.mov_rr(R8, R10);
    code.label("wh_read_fit");
    code.load(RDX, P_BUFFER);
    code.load(R11, P_TOTAL);
    code.add_rr(RDX, R11);
    code.xor_rr(RAX, RAX);
    code.store(P_READ, RAX);
    code.lea_disp32(R9, RBP, P_READ);
    code.load(RCX, P_REQUEST);
    call_import(code, read_data);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_fail");
    code.load(RAX, P_READ);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_read_done");
    code.load(R10, P_TOTAL);
    code.add_rr(R10, RAX);
    code.store(P_TOTAL, R10);
    code.jmp("wh_read_loop");
    code.label("wh_read_done");

    // The body as a string descriptor.
    code.load(RAX, P_TOTAL);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "wh_empty_body");
    code.load(RDI, P_BUFFER);
    code.mov_rr(RSI, RAX);
    code.call("rt_http_slice");
    code.jmp("wh_body_ready");
    code.label("wh_empty_body");
    code.mov_data_address(RAX, names.empty);
    code.label("wh_body_ready");
    code.store(P_BODY, RAX);

    // The response object, in the library's field order.
    code.mov_data_address(RDI, names.class);
    code.call("rt_obj_new");
    code.store(P_OBJ, RAX);
    code.load(RDI, P_OBJ);
    code.mov_data_address(RSI, names.status);
    code.mov_imm32_zero(RDX, TAG_INT as u32);
    code.load(RCX, P_STATUS);
    code.call("rt_obj_set");
    code.load(RDI, P_OBJ);
    code.mov_data_address(RSI, names.body);
    code.mov_imm32_zero(RDX, TAG_STR as u32);
    code.load(RCX, P_BODY);
    code.call("rt_obj_set");
    code.load(RCX, P_STATUS);
    code.cmp_imm32(RCX, 400);
    code.jcc(CC_L, "wh_ok_true");
    code.xor_rr(RCX, RCX);
    code.jmp("wh_ok_set");
    code.label("wh_ok_true");
    code.mov_imm32_zero(RCX, 1);
    code.label("wh_ok_set");
    code.load(RDI, P_OBJ);
    code.mov_data_address(RSI, names.ok);
    code.mov_imm32_zero(RDX, TAG_BOOL as u32);
    code.call("rt_obj_set");

    // Close every handle that was opened, then return the object (or raise).
    code.label("wh_fail");
    for (slot, tag) in [(P_REQUEST, "req"), (P_CONNECT, "con"), (P_SESSION, "ses")] {
        let skip = format!("wh_close_{tag}_skip");
        code.load(RAX, slot);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &skip);
        code.mov_rr(RCX, RAX);
        call_import(code, close);
        code.label(&skip);
    }
    code.load(RAX, P_OBJ);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "wh_return");
    code.load(R10, P_PARTS);
    code.load_ptr_disp32(RAX, R10, 40);
    code.load_ptr_disp32(RCX, R10, 48);
    code.call("rt_raise_panic");
    code.xor_rr(RAX, RAX);
    code.label("wh_return");
    code.leave();
    code.ret();
}
