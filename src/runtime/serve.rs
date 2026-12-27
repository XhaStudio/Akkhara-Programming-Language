//! `serve` in compiled programs: step 4 of the native plan (`Step.md`).
//!
//! The loop lives here -- listen, accept, parse (step 2), match a route,
//! build the request object (step 3), call the handler, write the response --
//! and the two things only the compiled program knows are generated
//! (`x86_64::dispatch`):
//!
//! * `native_match(method, path)` -> `rax` the route index or `-1`, `rdx` the
//!   `path_params` block (literal routes first, then patterns in registration
//!   order, the interpreter's `find_server_route`);
//! * `native_dispatch(index, request)` -> `rax` the handler's word and `rdx` its
//!   tag, or `rdx = 0xFFFF` when a run-time failure is pending.
//!
//! A handler's answer means what the interpreter's `server_response_of` says it
//! means: nothing is an empty 200, text is a 200 body, a `server-response`
//! object carries its own status, body, content type and headers, and any other
//! value is its display text at 200. A handler that fails is a 500 whose body
//! is the pending error's sentence and the server keeps listening, exactly as
//! the interpreter logs `handler error: ...` and carries on.
//!
//! The response is written the way `stdlib::server::response_head` writes it:
//! `HTTP/1.1 <status> <reason>`, `Content-Type` when the type is not empty,
//! `Content-Length` unless the status is 204 or 304, the program's own headers
//! in their order, `Connection: close`, then the body -- which a `HEAD` answer
//! drops while keeping the length. The log lines are the interpreter's too:
//! `server listening on port N`, `METHOD path -> status`, `bad request -> N`
//! and `handler error: ...`.
//!
//! Routines, in the runtime convention:
//!
//! | routine | arguments | answer |
//! |---|---|---|
//! | `rt_serve` | `rdi` = port, `rsi` = route table, `rdx` = allow buffer | never returns |
//! | `rt_serve_write` | `rdi` = connection, `rsi` = answer block, `rdx` = head only | -- |
//! | `rt_serve_answer` | `rdi` = tag, `rsi` = word, `rdx` = answer block | fills the block |
//! | `rt_serve_reason` | `rdi` = status | the reason phrase |
//! | `rt_serve_allow` | `rdi` = route table, `rsi` = path, `rdx` = block | block `{count, method...}` |
//! | `rt_serve_join` | `rdi` = a block of strings | them joined by `, ` |
//! | `rt_route_match` | `rdi` = pattern, `rsi` = path | params block, or 0 |

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::raise::ErrorSlots;
use crate::runtime::value::{TAG_DICT, TAG_INT, TAG_OBJECT, TAG_STR};

/// The tag `native_dispatch` answers when a run-time failure is pending.
pub(crate) const TAG_RAISED: i32 = 0xFFFF;

/// The tag `native_dispatch` answers for a handler that returns nothing: an
/// empty 200, which is not the same answer as the text `null`.
pub(crate) const TAG_UNIT: i32 = 0xFFFE;

/// The interpreter's `server-response` class.
const RESPONSE_CLASS: &str = "server-response";

/// The largest request the loop reads: 64 KiB of head plus a 1 MiB body.
pub(crate) const BUFFER_SIZE: u32 = (64 << 10) + (1 << 20);

/// The reason phrases the interpreter's `response_head` writes.
pub(crate) const REASONS: [(u16, &str); 19] = [
    (200, "OK"),
    (201, "Created"),
    (202, "Accepted"),
    (204, "No Content"),
    (301, "Moved Permanently"),
    (302, "Found"),
    (304, "Not Modified"),
    (400, "Bad Request"),
    (401, "Unauthorized"),
    (403, "Forbidden"),
    (404, "Not Found"),
    (405, "Method Not Allowed"),
    (409, "Conflict"),
    (413, "Payload Too Large"),
    (422, "Unprocessable Entity"),
    (429, "Too Many Requests"),
    (500, "Internal Server Error"),
    (501, "Not Implemented"),
    (503, "Service Unavailable"),
];

/// What `emit` needs to name.
struct Ids {
    listening: u32,
    bad_request: u32,
    handler_error: u32,
    arrow: u32,
    http: u32,
    space: u32,
    crlf: u32,
    content_type: u32,
    content_length: u32,
    connection: u32,
    no_route: u32,
    not_allowed: u32,
    allowed_open: u32,
    close_paren: u32,
    allow: u32,
    default_type: u32,
    empty: u32,
    join: u32,
    response_class: u32,
    status: u32,
    body: u32,
    response_type: u32,
    headers: u32,
    reason_fallback: u32,
    colon: u32,
    /// The raw `:` byte, for `rt_http_find` (which reads bytes, not a descriptor).
    colon_raw: u32,
    head: u32,
    get: u32,
}

/// Emit the serving runtime. `table` is the route table's data offset and
/// `allow` a scratch block for every route's method plus `HEAD`.
pub(crate) fn emit(code: &mut Code, data: &mut Data, slots: ErrorSlots, table: u32, allow: u32) {
    let buffer = data.reserve_arena(BUFFER_SIZE as usize);
    let ids = make_ids(data);
    let reasons = emit_reasons(data, &ids);
    emit_reason(code, reasons, &ids);
    emit_write(code, &ids);
    emit_answer(code, &ids);
    emit_join(code, &ids);
    emit_allow(code, &ids);
    emit_match(code);
    emit_serve(code, &ids, slots, table, allow, buffer);
}

/// Every string the serving routines name, interned once.
fn make_ids(data: &mut Data) -> Ids {
    Ids {
        listening: data.intern("server listening on port "),
        bad_request: data.intern("bad request -> "),
        handler_error: data.intern("handler error: "),
        arrow: data.intern(" -> "),
        http: data.intern("HTTP/1.1 "),
        space: data.intern(" "),
        crlf: data.intern("\r\n"),
        content_type: data.intern("Content-Type: "),
        content_length: data.intern("Content-Length: "),
        connection: data.intern("Connection: close\r\n\r\n"),
        no_route: data.intern("no route: "),
        not_allowed: data.intern("method not allowed: "),
        allowed_open: data.intern(" (allowed: "),
        close_paren: data.intern(")"),
        allow: data.intern("Allow"),
        default_type: data.intern("text/plain; charset=utf-8"),
        empty: data.intern(""),
        join: data.intern(", "),
        response_class: data.intern(RESPONSE_CLASS),
        status: data.intern("status"),
        body: data.intern("body"),
        response_type: data.intern("content_type"),
        headers: data.intern("headers"),
        reason_fallback: data.intern("Status"),
        colon: data.intern(":"),
        colon_raw: data.blob(b":"),
        head: data.intern("HEAD"),
        get: data.intern("GET"),
    }
}

/// The address of a frame slot, whichever displacement it needs.
fn lea(code: &mut Code, dst: u8, slot: i32) {
    if (-128..=127).contains(&slot) {
        code.lea_disp8(dst, RBP, slot as i8);
    } else {
        code.lea_disp32(dst, RBP, slot);
    }
}

fn append(code: &mut Code, builder: i32, text: u32) {
    code.mov_data_address(RSI, text);
    lea(code, RDI, builder);
    code.call("rt_sb_append");
}

fn append_slot(code: &mut Code, builder: i32, slot: i32) {
    code.load(RSI, slot);
    lea(code, RDI, builder);
    code.call("rt_sb_append");
}

fn append_int(code: &mut Code, builder: i32, slot: i32) {
    code.load(RAX, slot);
    code.call("rt_str_int");
    code.mov_rr(RSI, RAX);
    lea(code, RDI, builder);
    code.call("rt_sb_append");
}

/// The `(code, phrase)` pairs: `count, code, phrase, ...`, phrases as
/// addresses the image writer fills in, plus the fallback in the last word.
fn emit_reasons(data: &mut Data, ids: &Ids) -> u32 {
    let mut words: Vec<u64> = Vec::with_capacity(2 + REASONS.len() * 2);
    let mut pointers: Vec<(usize, u32)> = Vec::new();
    words.push(REASONS.len() as u64);
    for (code, phrase) in REASONS {
        words.push(code as u64);
        pointers.push((words.len(), data.intern(phrase)));
        words.push(0);
    }
    pointers.push((words.len(), ids.reason_fallback));
    words.push(0);
    let mut bytes = Vec::with_capacity(words.len() * 8);
    for word in &words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let base = data.blob(&bytes);
    for (index, target) in pointers {
        data.add_pointer(base + index as u32 * 8, target);
    }
    base
}

/// `rt_serve_reason`: `rdi` a status, `rax` its phrase.
fn emit_reason(code: &mut Code, reasons: u32, ids: &Ids) {
    code.label("rt_serve_reason");
    code.mov_data_address(R11, reasons);
    code.load_ptr(R10, R11);
    code.add_imm32(R11, 8);
    code.label("serve_reason_loop");
    code.test_rr(R10, R10);
    code.jcc(CC_E, "serve_reason_none");
    code.load_ptr_disp32(RAX, R11, 0);
    code.cmp_rr(RAX, RDI);
    code.jcc(CC_E, "serve_reason_found");
    code.add_imm32(R11, 16);
    code.dec(R10);
    code.jmp("serve_reason_loop");
    code.label("serve_reason_found");
    code.load_ptr_disp32(RAX, R11, 8);
    code.ret();
    code.label("serve_reason_none");
    code.mov_data_address(RAX, ids.reason_fallback);
    code.ret();
}

/// `rt_serve_write`: the head, then the body unless `rdx` says `HEAD`.
fn emit_write(code: &mut Code, ids: &Ids) {
    code.label("rt_serve_write");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 connection, -16 status, -24 body, -32 content type, -40 headers,
    // -48 head only, -56 the head's descriptor, -64 the dict's length,
    // -72 its index, -80 a header's name, -88 its value, and the builder at
    // -120 (capacity), -112 (length), -104 (bytes).
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-48, RDX);
    code.load_ptr_disp32(RAX, RSI, 0);
    code.store(-16, RAX);
    code.load_ptr_disp32(RAX, RSI, 8);
    code.store(-24, RAX);
    code.load_ptr_disp32(RAX, RSI, 16);
    code.store(-32, RAX);
    code.load_ptr_disp32(RAX, RSI, 24);
    code.store(-40, RAX);
    lea(code, RDI, -120);
    code.call("rt_sb_init");
    append(code, -120, ids.http);
    append_int(code, -120, -16);
    append(code, -120, ids.space);
    code.load(RDI, -16);
    code.call("rt_serve_reason");
    code.mov_rr(RSI, RAX);
    lea(code, RDI, -120);
    code.call("rt_sb_append");
    append(code, -120, ids.crlf);
    // An empty content type leaves the header out (a 204 has no body to type).
    code.load(RAX, -32);
    code.load_ptr(RCX, RAX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "serve_write_no_type");
    append(code, -120, ids.content_type);
    append_slot(code, -120, -32);
    append(code, -120, ids.crlf);
    code.label("serve_write_no_type");
    // 204 and 304 carry no length, exactly as the interpreter writes them.
    code.load(RAX, -16);
    code.cmp_imm32(RAX, 204);
    code.jcc(CC_E, "serve_write_no_length");
    code.load(RAX, -16);
    code.cmp_imm32(RAX, 304);
    code.jcc(CC_E, "serve_write_no_length");
    append(code, -120, ids.content_length);
    code.load(RAX, -24);
    code.load_ptr(RAX, RAX);
    code.call("rt_str_int");
    code.mov_rr(RSI, RAX);
    lea(code, RDI, -120);
    code.call("rt_sb_append");
    append(code, -120, ids.crlf);
    code.label("serve_write_no_length");
    // The program's own headers, in the order its dict keeps them.
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "serve_write_headers_done");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-64, RCX);
    code.xor_rr(RCX, RCX);
    code.store(-72, RCX);
    code.label("serve_write_header");
    code.load(RCX, -72);
    code.load(RDX, -64);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_write_headers_done");
    code.load(R10, -40);
    code.load(RCX, -72);
    code.shl_imm(RCX, 5);
    code.add_imm32(RCX, 16);
    code.add_rr(R10, RCX);
    code.load_ptr_disp32(RAX, R10, 8);
    code.store(-80, RAX);
    code.load_ptr_disp32(RAX, R10, 24);
    code.store(-88, RAX);
    append_slot(code, -120, -80);
    append(code, -120, ids.colon);
    append(code, -120, ids.space);
    append_slot(code, -120, -88);
    append(code, -120, ids.crlf);
    code.load(RCX, -72);
    code.inc(RCX);
    code.store(-72, RCX);
    code.jmp("serve_write_header");
    code.label("serve_write_headers_done");
    append(code, -120, ids.connection);
    lea(code, RDI, -120);
    code.call("rt_sb_finish");
    code.store(-56, RAX);
    code.load(RDI, -8);
    code.load(R11, -56);
    code.lea_disp8(RSI, R11, 8);
    code.load_ptr(RDX, R11);
    code.call("rt_net_send");
    code.load(RAX, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_write_done");
    code.load(RAX, -24);
    code.load_ptr(RDX, RAX);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "serve_write_done");
    code.load(RDI, -8);
    code.lea_disp8(RSI, RAX, 8);
    code.call("rt_net_send");
    code.label("serve_write_done");
    code.leave();
    code.ret();
}

/// `rt_serve_answer`: a handler's `(tag, word)` as status/body/type/headers.
fn emit_answer(code: &mut Code, ids: &Ids) {
    code.label("rt_serve_answer");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 tag, -16 word, -24 the answer block, -32 a field's pair,
    // -40 a display word, -48 its tag, and the builder at -96.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load(R10, -24);
    code.mov_imm32(RCX, 200);
    code.store_ptr(R10, RCX);
    code.mov_data_address(RCX, ids.empty);
    code.store_ptr_disp32(R10, 8, RCX);
    code.mov_data_address(RCX, ids.default_type);
    code.store_ptr_disp32(R10, 16, RCX);
    code.xor_rr(RCX, RCX);
    code.store_ptr_disp32(R10, 24, RCX);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, TAG_UNIT);
    code.jcc(CC_E, "serve_answer_done");
    code.cmp_imm32(RAX, TAG_STR as i32);
    code.jcc(CC_E, "serve_answer_text");
    code.cmp_imm32(RAX, TAG_OBJECT as i32);
    code.jcc(CC_E, "serve_answer_object");
    // Everything else is its display text: `rt_join_repr` spells an int, a
    // float, a boolean, a collection or a null the way the interpreter does.
    code.load(RAX, -16);
    code.store(-40, RAX);
    code.load(RCX, -8);
    code.store(-48, RCX);
    code.jmp("serve_answer_repr");

    code.label("serve_answer_text");
    code.load(R10, -24);
    code.load(RCX, -16);
    code.store_ptr_disp32(R10, 8, RCX);
    code.leave();
    code.ret();

    code.label("serve_answer_object");
    code.load(RDI, -16);
    code.call("rt_obj_class");
    code.mov_data_address(RCX, ids.response_class);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_answer_object_repr");
    // status: an int in 100..599, or 500.
    code.mov_imm32(RCX, 500);
    code.load(R10, -24);
    code.store_ptr(R10, RCX);
    code.load(RAX, -16);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.status);
    code.xor_rr(RDX, RDX);
    code.call("rt_obj_get");
    code.mov_rr(R10, RAX);
    code.load_ptr_disp32(RCX, R10, 0);
    code.cmp_imm32(RCX, TAG_INT as i32);
    code.jcc(CC_NE, "serve_answer_status_done");
    code.load_ptr_disp32(RAX, R10, 8);
    code.cmp_imm32(RAX, 100);
    code.jcc(CC_L, "serve_answer_status_done");
    code.cmp_imm32(RAX, 599);
    code.jcc(CC_G, "serve_answer_status_done");
    code.load(R10, -24);
    code.store_ptr(R10, RAX);
    code.label("serve_answer_status_done");
    // body: its display text.
    code.load(RAX, -16);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.body);
    code.xor_rr(RDX, RDX);
    code.call("rt_obj_get");
    code.mov_rr(R10, RAX);
    code.load_ptr_disp32(RCX, R10, 0);
    code.load_ptr_disp32(RAX, R10, 8);
    code.cmp_imm32(RCX, TAG_STR as i32);
    code.jcc(CC_NE, "serve_answer_body_repr");
    code.load(R10, -24);
    code.store_ptr_disp32(R10, 8, RAX);
    code.jmp("serve_answer_body_done");
    code.label("serve_answer_body_repr");
    code.store(-40, RAX);
    code.store(-48, RCX);
    lea(code, RDI, -96);
    code.call("rt_sb_init");
    code.load(R11, -48);
    code.load(RAX, -40);
    lea(code, RDI, -96);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_join_repr");
    lea(code, RDI, -96);
    code.call("rt_sb_finish");
    code.load(R10, -24);
    code.store_ptr_disp32(R10, 8, RAX);
    code.label("serve_answer_body_done");
    // content type: its display text when it is a string.
    code.load(RAX, -16);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.response_type);
    code.xor_rr(RDX, RDX);
    code.call("rt_obj_get");
    code.mov_rr(R10, RAX);
    code.load_ptr_disp32(RCX, R10, 0);
    code.load_ptr_disp32(RAX, R10, 8);
    code.cmp_imm32(RCX, TAG_STR as i32);
    code.jcc(CC_NE, "serve_answer_type_done");
    code.load(R10, -24);
    code.store_ptr_disp32(R10, 16, RAX);
    code.label("serve_answer_type_done");
    // headers: the dict `reply`/`header` built.
    code.load(RAX, -16);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.headers);
    code.xor_rr(RDX, RDX);
    code.call("rt_obj_get");
    code.mov_rr(R10, RAX);
    code.load_ptr_disp32(RCX, R10, 0);
    code.cmp_imm32(RCX, TAG_DICT as i32);
    code.jcc(CC_NE, "serve_answer_done");
    code.load_ptr_disp32(RAX, R10, 8);
    code.load(R10, -24);
    code.store_ptr_disp32(R10, 24, RAX);
    code.label("serve_answer_done");
    code.leave();
    code.ret();

    code.label("serve_answer_object_repr");
    code.load(RAX, -16);
    code.store(-40, RAX);
    code.mov_imm32(RCX, TAG_OBJECT as i32);
    code.store(-48, RCX);
    code.jmp("serve_answer_repr");

    code.label("serve_answer_repr");
    lea(code, RDI, -96);
    code.call("rt_sb_init");
    code.load(R11, -48);
    code.load(RAX, -40);
    lea(code, RDI, -96);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_join_repr");
    lea(code, RDI, -96);
    code.call("rt_sb_finish");
    code.load(R10, -24);
    code.store_ptr_disp32(R10, 8, RAX);
    code.leave();
    code.ret();
}

/// `rt_serve_join`: a block `{count, desc...}` joined by `, `.
fn emit_join(code: &mut Code, ids: &Ids) {
    code.label("rt_serve_join");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 block, -16 count, -24 index, builder at -56.
    code.sub_rsp(80);
    code.store(-8, RDI);
    code.load_ptr(RAX, RDI);
    code.store(-16, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-24, RAX);
    lea(code, RDI, -56);
    code.call("rt_sb_init");
    code.label("serve_join_loop");
    code.load(RCX, -24);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_join_done");
    code.load(RCX, -24);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "serve_join_piece");
    append(code, -56, ids.join);
    code.label("serve_join_piece");
    code.load(R10, -8);
    code.add_imm32(R10, 8);
    code.load(RCX, -24);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RSI, R10);
    lea(code, RDI, -56);
    code.call("rt_sb_append");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("serve_join_loop");
    code.label("serve_join_done");
    lea(code, RDI, -56);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
}

/// `rt_serve_allow`: every method whose path matches, sorted, with `HEAD`
/// added when `GET` is there (`Allow` on a 405).
fn emit_allow(code: &mut Code, ids: &Ids) {
    code.label("rt_serve_allow");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 route table, -16 path, -24 the block, -32 the route count,
    // -40 the route index, -48 the count written, -56 the route's path,
    // -64 a scan index, -72 the candidate method, -80 the sort's outer index,
    // -88 the sort's inner index, -96 a scratch descriptor, and two flags at
    // -104 (`GET` listed) and -112 (`HEAD` listed).
    code.sub_rsp(144);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load_ptr(RAX, RDI);
    code.store(-32, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);
    code.store(-48, RAX);
    code.store(-104, RAX);
    code.store(-112, RAX);
    code.load(R10, -24);
    code.xor_rr(RCX, RCX);
    code.store_ptr(R10, RCX);

    code.label("serve_allow_route");
    code.load(RCX, -40);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_allow_head");
    code.load(R10, -8);
    code.add_imm32(R10, 8);
    code.load(RCX, -40);
    code.mov_imm32(R11, 40);
    code.imul_rr(RCX, R11);
    code.add_rr(R10, RCX);
    code.load_ptr_disp32(RAX, R10, 0);
    code.store(-72, RAX);
    code.load_ptr_disp32(RAX, R10, 8);
    code.store(-56, RAX);
    // A path with a `:` is a pattern; anything else is compared whole.
    code.load(R11, -56);
    code.load_ptr(RCX, R11);
    code.mov_rr(RDI, R11);
    code.add_imm32(RDI, 8);
    code.mov_rr(RSI, RCX);
    code.mov_data_address(RDX, ids.colon_raw);
    code.mov_imm32(RCX, 1);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "serve_allow_pattern");
    code.load(RAX, -56);
    code.load(RCX, -16);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_allow_next");
    code.jmp("serve_allow_hit");
    code.label("serve_allow_pattern");
    code.load(RDI, -56);
    code.load(RSI, -16);
    code.call("rt_route_match");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "serve_allow_next");
    code.label("serve_allow_hit");
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);
    code.label("serve_allow_seen");
    code.load(RCX, -64);
    code.load(RDX, -48);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_allow_append");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -64);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.load(RCX, -72);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "serve_allow_next");
    code.load(RCX, -64);
    code.inc(RCX);
    code.store(-64, RCX);
    code.jmp("serve_allow_seen");
    code.label("serve_allow_append");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -48);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load(RCX, -72);
    code.store_ptr(R10, RCX);
    code.load(RCX, -48);
    code.inc(RCX);
    code.store(-48, RCX);
    code.load(R10, -24);
    code.store_ptr(R10, RCX);
    code.label("serve_allow_next");
    code.load(RCX, -40);
    code.inc(RCX);
    code.store(-40, RCX);
    code.jmp("serve_allow_route");

    // `GET` means `HEAD` too, unless the program registered a HEAD route.
    code.label("serve_allow_head");
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);
    code.label("serve_allow_flag");
    code.load(RCX, -64);
    code.load(RDX, -48);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_allow_sort_start");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -64);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.mov_data_address(RCX, ids.get);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_allow_flag_next");
    code.mov_imm32(RCX, 1);
    code.store(-104, RCX);
    code.label("serve_allow_flag_next");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -64);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.mov_data_address(RCX, ids.head);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_allow_flag_again");
    code.mov_imm32(RCX, 1);
    code.store(-112, RCX);
    code.label("serve_allow_flag_again");
    code.load(RCX, -64);
    code.inc(RCX);
    code.store(-64, RCX);
    code.jmp("serve_allow_flag");
    code.label("serve_allow_sort_start");
    code.load(RCX, -104);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "serve_allow_sort_init");
    code.load(RCX, -112);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "serve_allow_sort_init");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -48);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.mov_data_address(RCX, ids.head);
    code.store_ptr(R10, RCX);
    code.load(RCX, -48);
    code.inc(RCX);
    code.store(-48, RCX);
    code.load(R10, -24);
    code.store_ptr(R10, RCX);

    // Insertion sort the methods: `Allow` lists them in order.
    code.label("serve_allow_sort_init");
    code.mov_imm32(RCX, 1);
    code.store(-80, RCX);
    code.label("serve_allow_sort_outer");
    code.load(RCX, -80);
    code.load(RDX, -48);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "serve_allow_done");
    code.load(RCX, -80);
    code.store(-88, RCX);
    code.label("serve_allow_sort_inner");
    code.load(RCX, -88);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "serve_allow_sort_next");
    // Compare the entry at -88 with the one before it and swap when smaller.
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -88);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.mov_rr(R11, R10);
    code.sub_imm32(R11, 8);
    code.load_ptr(RCX, R11);
    code.call("rt_cmp_str");
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_GE, "serve_allow_sort_next");
    code.load(R10, -24);
    code.add_imm32(R10, 8);
    code.load(RCX, -88);
    code.shl_imm(RCX, 3);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.store(-96, RAX);
    code.mov_rr(R11, R10);
    code.sub_imm32(R11, 8);
    code.load_ptr(RCX, R11);
    code.store_ptr(R10, RCX);
    code.load(RCX, -96);
    code.store_ptr(R11, RCX);
    code.load(RCX, -88);
    code.dec(RCX);
    code.store(-88, RCX);
    code.jmp("serve_allow_sort_inner");
    code.label("serve_allow_sort_next");
    code.load(RCX, -80);
    code.inc(RCX);
    code.store(-80, RCX);
    code.jmp("serve_allow_sort_outer");
    code.label("serve_allow_done");
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_route_match`: does `path` match `pattern`, and what did it capture?
///
/// Segments are split on `/`; a `:name` segment captures the path's segment
/// (percent-decoded, `+` kept as text, as the interpreter's `match_route`
/// decodes a path), and any other segment must match byte for byte. The two
/// must have the same number of segments.
fn emit_match(code: &mut Code) {
    code.label("rt_route_match");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 pattern, -16 path, -24 pattern length, -32 path length,
    // -40 pattern cursor, -48 path cursor, -56 the params block,
    // -64 the pairs written, -72 the pattern segment's end, -80 the path
    // segment's end, -88 the pattern segment's start, -96 the path segment's
    // start, -104 a captured name, -112 a captured value.
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load_ptr_disp32(RAX, RDI, 0);
    code.store(-24, RAX);
    code.load_ptr_disp32(RAX, RSI, 0);
    code.store(-32, RAX);
    code.mov_imm32(RCX, 1);
    code.store(-40, RCX);
    code.store(-48, RCX);
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);
    // Room for one pair per byte of the pattern, the most a path can have.
    code.load(RDI, -24);
    code.shl_imm(RDI, 4);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.xor_rr(RCX, RCX);
    code.store_ptr(RAX, RCX);

    code.label("rrm_segment");
    code.load(RCX, -40);
    code.store(-88, RCX);
    code.label("rrm_find_p");
    code.load(RCX, -40);
    code.load(RDX, -24);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "rrm_p_end");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -40);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 47);
    code.jcc(CC_E, "rrm_p_end");
    code.load(RCX, -40);
    code.inc(RCX);
    code.store(-40, RCX);
    code.jmp("rrm_find_p");
    code.label("rrm_p_end");
    code.load(RCX, -40);
    code.store(-72, RCX);
    code.load(RCX, -48);
    code.store(-96, RCX);
    code.label("rrm_find_s");
    code.load(RCX, -48);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "rrm_s_end");
    code.load(R11, -16);
    code.add_imm32(R11, 8);
    code.load(R10, -48);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 47);
    code.jcc(CC_E, "rrm_s_end");
    code.load(RCX, -48);
    code.inc(RCX);
    code.store(-48, RCX);
    code.jmp("rrm_find_s");
    code.label("rrm_s_end");
    // One side running out first is a different number of segments.
    code.load(RAX, -40);
    code.load(RCX, -24);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "rrm_p_not_last");
    code.load(RAX, -48);
    code.load(RCX, -32);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "rrm_fail");
    code.jmp("rrm_shape");
    code.label("rrm_p_not_last");
    code.load(RAX, -48);
    code.load(RCX, -32);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_E, "rrm_fail");
    code.label("rrm_shape");
    // A `:name` segment captures; anything else matches byte for byte.
    code.load(RCX, -72);
    code.load(RDX, -88);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_E, "rrm_literal");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -88);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 58);
    code.jcc(CC_E, "rrm_capture");
    code.label("rrm_literal");
    code.load(RAX, -72);
    code.load(RCX, -88);
    code.sub_rr(RAX, RCX);
    code.load(RDX, -48);
    code.load(RCX, -96);
    code.sub_rr(RDX, RCX);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_NE, "rrm_fail");
    code.xor_rr(R9, R9);
    code.label("rrm_compare");
    code.load(RCX, -72);
    code.load(RDX, -88);
    code.sub_rr(RCX, RDX);
    code.cmp_rr(R9, RCX);
    code.jcc(CC_GE, "rrm_advance");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -88);
    code.add_rr(R10, R9);
    code.load_byte_index(RAX, R11, R10);
    code.mov_rr(R8, RAX);
    code.load(R11, -16);
    code.add_imm32(R11, 8);
    code.load(R10, -96);
    code.add_rr(R10, R9);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_rr(R8, RAX);
    code.jcc(CC_NE, "rrm_fail");
    code.inc(R9);
    code.jmp("rrm_compare");

    code.label("rrm_capture");
    // The name is the pattern segment after `:`.
    code.load(RDI, -8);
    code.add_imm32(RDI, 8);
    code.load(RCX, -88);
    code.add_imm32(RCX, 1);
    code.add_rr(RDI, RCX);
    code.load(RSI, -72);
    code.load(RCX, -88);
    code.sub_rr(RSI, RCX);
    code.dec(RSI);
    code.call("rt_http_slice");
    code.store(-104, RAX);
    // The value is the path's segment, decoded (`+` stays a plus).
    code.load(RDI, -16);
    code.add_imm32(RDI, 8);
    code.load(RCX, -96);
    code.add_rr(RDI, RCX);
    code.load(RSI, -48);
    code.load(RCX, -96);
    code.sub_rr(RSI, RCX);
    code.mov_imm32(RDX, 0);
    code.call("rt_server_decode_range");
    code.store(-112, RAX);
    code.load(R10, -56);
    code.add_imm32(R10, 8);
    code.load(RCX, -64);
    code.shl_imm(RCX, 4);
    code.add_rr(R10, RCX);
    code.load(RCX, -104);
    code.store_ptr(R10, RCX);
    code.load(RCX, -112);
    code.store_ptr_disp32(R10, 8, RCX);
    code.load(RCX, -64);
    code.inc(RCX);
    code.store(-64, RCX);
    code.load(RCX, -56);
    code.load(R10, -64);
    code.store_ptr(RCX, R10);

    code.label("rrm_advance");
    code.load(RAX, -72);
    code.load(RCX, -24);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "rrm_more");
    code.load(RAX, -48);
    code.load(RCX, -32);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_NE, "rrm_fail");
    code.load(RAX, -56);
    code.leave();
    code.ret();
    code.label("rrm_more");
    code.load(RCX, -72);
    code.inc(RCX);
    code.store(-40, RCX);
    code.load(RCX, -48);
    code.inc(RCX);
    code.store(-48, RCX);
    code.jmp("rrm_segment");
    code.label("rrm_fail");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_serve`: the accept loop, one connection at a time like the interpreter.
fn emit_serve(code: &mut Code, ids: &Ids, slots: ErrorSlots, table: u32, allow: u32, buffer: u32) {
    code.label("rt_serve");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 listener, -16 connection, -24 the parser's record, -32 the route
    // index, -40 the path params block, -48 the allow block, -56 method,
    // -64 path, -72 the answer's tag, -80 its word, -88 head only, -96 status,
    // -104 body, -112 content type, -120 headers, -128 a message,
    // -136 a scratch descriptor, -144 a scratch number, -152 the port,
    // -200 the answer block, -272 the request's seven words, and the builders
    // at -304 and -336.
    code.sub_rsp(384);
    code.store(-8, RDI);
    code.mov_rr(RAX, RDI);
    code.store(-152, RAX);
    code.call("rt_net_startup");
    code.load(RDI, -8);
    code.call("rt_net_listen");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "serve_failed");
    code.store(-8, RAX);
    // The readiness line, then one line per request.
    lea(code, RDI, -304);
    code.call("rt_sb_init");
    append(code, -304, ids.listening);
    append_int(code, -304, -152);
    lea(code, RDI, -304);
    code.call("rt_sb_finish");
    code.call("rt_print_str");

    code.label("serve_loop");
    code.load(RDI, -8);
    code.call("rt_net_accept");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "serve_loop");
    code.store(-16, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, buffer);
    code.mov_imm32(RDX, BUFFER_SIZE as i32);
    code.call("rt_http_request");
    code.store(-24, RAX);
    code.load(R10, -24);
    code.load_ptr_disp32(RAX, R10, 40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "serve_parsed");
    // A request that could not be read: its status, an empty body, no headers.
    code.load(R10, -24);
    code.load_ptr_disp32(RAX, R10, 40);
    code.store(-96, RAX);
    code.mov_data_address(RCX, ids.empty);
    code.store(-104, RCX);
    code.mov_data_address(RCX, ids.default_type);
    code.store(-112, RCX);
    code.xor_rr(RCX, RCX);
    code.store(-120, RCX);
    code.store(-88, RCX);
    call_write(code);
    lea(code, RDI, -304);
    code.call("rt_sb_init");
    append(code, -304, ids.bad_request);
    append_int(code, -304, -96);
    lea(code, RDI, -304);
    code.call("rt_sb_finish");
    code.call("rt_print_str");
    code.jmp("serve_close");

    code.label("serve_parsed");
    code.load(R10, -24);
    code.load_ptr_disp32(RAX, R10, 0);
    code.store(-56, RAX);
    code.load_ptr_disp32(RAX, R10, 8);
    code.store(-64, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-88, RAX);
    code.load(RDI, -56);
    code.load(RSI, -64);
    code.call("native_match");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "serve_matched");
    // `HEAD` falls back to the path's `GET` route with the body dropped, the
    // interpreter's own rule; a HEAD route of its own answers in full.
    code.load(RAX, -56);
    code.mov_data_address(RCX, ids.head);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "serve_no_route");
    code.mov_imm32(RCX, 1);
    code.store(-88, RCX);
    code.mov_data_address(RDI, ids.get);
    code.load(RSI, -64);
    code.call("native_match");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "serve_no_route");
    code.label("serve_matched");
    code.store(-32, RAX);
    code.store(-40, RDX);
    // The request object: the parser's five strings, the route's captures and
    // the query's pairs.
    code.load(R10, -24);
    code.load_ptr_disp32(RAX, R10, 0);
    code.store(-272, RAX);
    code.load_ptr_disp32(RAX, R10, 8);
    code.store(-264, RAX);
    code.load_ptr_disp32(RAX, R10, 16);
    code.store(-256, RAX);
    code.load_ptr_disp32(RAX, R10, 24);
    code.store(-248, RAX);
    code.load_ptr_disp32(RAX, R10, 32);
    code.store(-240, RAX);
    code.load(RAX, -40);
    code.store(-232, RAX);
    code.load(R10, -24);
    code.load_ptr_disp32(RDI, R10, 16);
    code.call("rt_server_query_pairs");
    code.store(-224, RAX);
    lea(code, RDI, -272);
    code.call("rt_server_request");
    // No error pending from the last request.
    code.mov_data_address(RCX, slots.identity);
    code.xor_rr(RDX, RDX);
    code.store_ptr(RCX, RDX);
    code.mov_rr(RSI, RAX);
    code.load(RDI, -32);
    code.call("native_dispatch");
    code.cmp_imm32(RDX, TAG_RAISED);
    code.jcc(CC_E, "serve_handler_failed");
    code.store(-72, RDX);
    code.store(-80, RAX);
    code.load(RDI, -72);
    code.load(RSI, -80);
    lea(code, RDX, -200);
    code.call("rt_serve_answer");
    code.load(RAX, -200);
    code.store(-96, RAX);
    code.load(RAX, -192);
    code.store(-104, RAX);
    code.load(RAX, -184);
    code.store(-112, RAX);
    code.load(RAX, -176);
    code.store(-120, RAX);
    code.jmp("serve_answer_ready");

    code.label("serve_handler_failed");
    // The pending error's text -- its prefix and then its sentence -- is the
    // body and the log line's tail, exactly what the interpreter answers for a
    // handler that raised, and the server keeps listening.
    lea(code, RDI, -304);
    code.call("rt_sb_init");
    code.mov_data_address(RCX, slots.prefix);
    code.load_ptr(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "serve_handler_message");
    code.store(-136, RAX);
    append_slot(code, -304, -136);
    code.label("serve_handler_message");
    code.mov_data_address(RCX, slots.payload);
    code.load_ptr(RAX, RCX);
    code.store(-136, RAX);
    append_slot(code, -304, -136);
    lea(code, RDI, -304);
    code.call("rt_sb_finish");
    code.store(-136, RAX);
    lea(code, RDI, -304);
    code.call("rt_sb_init");
    append(code, -304, ids.handler_error);
    append_slot(code, -304, -136);
    lea(code, RDI, -304);
    code.call("rt_sb_finish");
    code.call("rt_print_str");
    code.mov_imm32(RCX, 500);
    code.store(-96, RCX);
    code.load(RAX, -136);
    code.store(-104, RAX);
    code.mov_data_address(RCX, ids.default_type);
    code.store(-112, RCX);
    code.xor_rr(RCX, RCX);
    code.store(-120, RCX);
    code.jmp("serve_answer_ready");

    code.label("serve_no_route");
    code.mov_data_address(RDI, table);
    code.load(RSI, -64);
    code.mov_data_address(RDX, allow);
    code.call("rt_serve_allow");
    code.store(-48, RAX);
    code.load_ptr(RCX, RAX);
    code.store(-144, RCX);
    lea(code, RDI, -304);
    code.call("rt_sb_init");
    code.load(RCX, -144);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "serve_method_not_allowed");
    code.mov_imm32(RCX, 404);
    code.store(-96, RCX);
    append(code, -304, ids.no_route);
    append_slot(code, -304, -56);
    append(code, -304, ids.space);
    append_slot(code, -304, -64);
    code.xor_rr(RCX, RCX);
    code.store(-120, RCX);
    code.jmp("serve_no_route_body");
    code.label("serve_method_not_allowed");
    code.mov_imm32(RCX, 405);
    code.store(-96, RCX);
    append(code, -304, ids.not_allowed);
    append_slot(code, -304, -56);
    append(code, -304, ids.space);
    append_slot(code, -304, -64);
    append(code, -304, ids.allowed_open);
    code.load(RDI, -48);
    code.call("rt_serve_join");
    code.store(-136, RAX);
    code.mov_rr(RSI, RAX);
    lea(code, RDI, -304);
    code.call("rt_sb_append");
    append(code, -304, ids.close_paren);
    code.label("serve_no_route_body");
    lea(code, RDI, -304);
    code.call("rt_sb_finish");
    code.store(-104, RAX);
    code.mov_data_address(RCX, ids.default_type);
    code.store(-112, RCX);
    // A 405 announces its methods in `Allow`; a 404 has no headers.
    code.load(RCX, -96);
    code.cmp_imm32(RCX, 404);
    code.jcc(CC_E, "serve_answer_ready");
    code.mov_imm32(RDI, 40);
    code.call("rt_alloc");
    code.store(-160, RAX);
    code.mov_imm32(RCX, 1);
    code.store_ptr(RAX, RCX);
    code.mov_data_address(RCX, ids.allow);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -136);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.mov_rr(RDI, RAX);
    code.call("rt_server_dict_from_pairs");
    code.store(-120, RAX);

    code.label("serve_answer_ready");
    call_write(code);
    // The log line, then the next connection.
    lea(code, RDI, -336);
    code.call("rt_sb_init");
    append_slot(code, -336, -56);
    append(code, -336, ids.space);
    append_slot(code, -336, -64);
    append(code, -336, ids.arrow);
    append_int(code, -336, -96);
    lea(code, RDI, -336);
    code.call("rt_sb_finish");
    code.call("rt_print_str");

    code.label("serve_close");
    code.load(RDI, -16);
    code.call("rt_net_close");
    code.jmp("serve_loop");

    code.label("serve_failed");
    code.mov_imm32_zero(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}

/// Build the answer block from the slots and write it.
fn call_write(code: &mut Code) {
    code.load(RAX, -96);
    code.store(-200, RAX);
    code.load(RAX, -104);
    code.store(-192, RAX);
    code.load(RAX, -112);
    code.store(-184, RAX);
    code.load(RAX, -120);
    code.store(-176, RAX);
    code.load(RDI, -16);
    lea(code, RSI, -200);
    code.load(RDX, -88);
    code.call("rt_serve_write");
}

#[cfg(test)]
mod writer_check {
    use super::*;
    use crate::backend::x86_64::Image;
    use crate::runtime::raise::ErrorSlots;
    use crate::runtime::Target;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn free_port() -> u16 {
        let probe = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        let port = probe.local_addr().expect("the port").port();
        drop(probe);
        port
    }

    fn executable_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "akk-serve-{}-{}{}",
            tag,
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        ))
    }

    /// A program that accepts one connection and answers it with the writer:
    /// a status, a body and a content type, no headers -- then exits.
    fn build(path: &PathBuf, port: u16, status: i32, body: &str, head_only: bool) {
        let target = Target::host().expect("a host target");
        let mut code = Code::new();
        let mut data = Data::default();
        let mut imports = Vec::new();
        let error_prefix = data.reserve_slot();
        let error_identity = data.reserve_slot();
        let error_payload = data.reserve_slot();
        let str_mode = data.reserve_slot();
        let arena = data.reserve_arena(crate::backend::x86_64::ARENA_SIZE as usize);
        let heap = crate::runtime::heap::Heap {
            cur: data.reserve_slot(),
            end: data.reserve_slot(),
            chunk: data.blob(&(crate::backend::x86_64::ARENA_SIZE as u64).to_le_bytes()),
            lists: data.reserve_slots(crate::runtime::heap::FREE_LISTS),
            arena,
            arena_size: crate::backend::x86_64::ARENA_SIZE,
        };
        let table = data.reserve_slots(2);
        let allow = data.reserve_slots(2);
        let answer = data.reserve_slots(4);
        let body_text = data.intern(body);
        let content_type = data.intern("text/plain; charset=utf-8");

        code.label("writer_main");
        code.push(RBP);
        code.mov_rbp_rsp();
        code.sub_rsp(32);
        code.mov_imm32(RDI, port as i32);
        code.call("rt_net_listen");
        code.store(-8, RAX);
        code.mov_rr(RDI, RAX);
        code.call("rt_net_accept");
        code.store(-16, RAX);
        code.mov_data_address(R10, answer);
        code.mov_imm32(RCX, status);
        code.store_ptr_disp32(R10, 0, RCX);
        code.mov_data_address(RCX, body_text);
        code.store_ptr_disp32(R10, 8, RCX);
        code.mov_data_address(RCX, content_type);
        code.store_ptr_disp32(R10, 16, RCX);
        code.xor_rr(RCX, RCX);
        code.store_ptr_disp32(R10, 24, RCX);
        code.load(RDI, -16);
        code.mov_data_address(RSI, answer);
        code.mov_imm32_zero(RDX, if head_only { 1 } else { 0 });
        code.call("rt_serve_write");
        code.mov_imm32_zero(RAX, 0);
        code.call("rt_exit");
        code.ud2();

        // The callbacks the loop names; this test never enters the loop.
        code.label("native_match");
        code.mov_imm32(RAX, -1);
        code.xor_rr(RDX, RDX);
        code.ret();
        code.label("native_dispatch");
        code.xor_rr(RAX, RAX);
        code.mov_imm32(RDX, 0);
        code.ret();

        crate::runtime::emit(
            &mut code,
            &mut data,
            target,
            &mut imports,
            error_prefix,
            error_identity,
            error_payload,
            0,
            0,
            0,
            str_mode,
            heap,
            false,
            false,
        );
        emit(
            &mut code,
            &mut data,
            ErrorSlots {
                prefix: error_prefix,
                identity: error_identity,
                payload: error_payload,
                stack_count: 0,
                stack_frames: 0,
                stacktrace_enabled: 0,
            },
            table,
            allow,
        );
        let (text, data_fixups) = code.finish().expect("the writer assembles");
        let (bytes, data_pointers) = data.into_parts();
        let mut image = Image {
            entry: 0,
            text,
            data: bytes,
            data_fixups,
            data_pointers,
            imports,
        };
        let executable = crate::backend::object::writer(target)
            .write(&mut image)
            .expect("the image writes");
        crate::backend::link::linker(target)
            .write(path, &executable)
            .expect("the executable lands on disk");
    }

    /// Answer one connection and return the bytes it received.
    fn run_case(tag: &str, status: i32, body: &str, head_only: bool) -> String {
        let port = free_port();
        let path = executable_path(tag);
        build(&path, port, status, body, head_only);
        let child = Command::new(&path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the built program starts");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stream = None;
        while Instant::now() < deadline {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(connection) => {
                    stream = Some(connection);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let mut stream = match stream {
            Some(stream) => stream,
            None => {
                let output = child.wait_with_output().expect("the program finishes");
                let _ = std::fs::remove_file(&path);
                panic!(
                    "{}: the program never accepted (exit {:?})",
                    tag,
                    output.status.code()
                );
            }
        };
        stream.flush().expect("the connection flushes");
        let mut received = Vec::new();
        let _ = stream.read_to_end(&mut received);
        drop(stream);
        let output = child.wait_with_output().expect("the program finishes");
        let _ = std::fs::remove_file(&path);
        assert!(
            output.status.success(),
            "{}: the program failed (exit {:?})",
            tag,
            output.status.code()
        );
        String::from_utf8_lossy(&received).replace("\r\n", "\n")
    }

    #[test]
    fn the_writer_sends_the_status_headers_and_body() {
        if Target::host().is_none() {
            return;
        }
        let answer = run_case("plain", 201, "hi", false);
        assert_eq!(
            answer,
            "HTTP/1.1 201 Created\nContent-Type: text/plain; charset=utf-8\nContent-Length: 2\nConnection: close\n\nhi"
        );
    }

    #[test]
    fn a_head_answer_keeps_the_length_and_drops_the_body() {
        if Target::host().is_none() {
            return;
        }
        let answer = run_case("head", 200, "hello", true);
        assert_eq!(
            answer,
            "HTTP/1.1 200 OK\nContent-Type: text/plain; charset=utf-8\nContent-Length: 5\nConnection: close\n\n"
        );
    }

    #[test]
    fn a_204_carries_no_length() {
        if Target::host().is_none() {
            return;
        }
        let answer = run_case("empty", 204, "", false);
        assert_eq!(
            answer,
            "HTTP/1.1 204 No Content\nContent-Type: text/plain; charset=utf-8\nConnection: close\n\n"
        );
    }
}
