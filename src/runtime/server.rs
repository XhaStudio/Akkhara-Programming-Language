//! The `server` / `ဆာဗာ` library in compiled programs: the response values a
//! handler builds and returns.
//!
//! The interpreter's server library has two halves. One is the value half --
//! `reply(status, body[, content_type])`, `header(response, name, value)` and
//! `redirect(url[, status])` -- which needs nothing from the operating system:
//! it builds the `server-response` object a handler hands back, and a program
//! can read its fields, print it or `str` it without ever opening a socket.
//! This module is that half, with the interpreter's object shape exactly:
//!
//! ```text
//!   server-response {
//!     status: 200, အခြေအနေကုဒ်: 200,
//!     body: "...", အကြောင်းအရာ: "...",
//!     content_type: "text/plain; charset=utf-8", အမျိုးအစား: "...",
//!     headers: {...}, ခေါင်းစီး: {...}
//!   }
//! ```
//!
//! The other half -- binding a port, reading requests, dispatching to a handler
//! by name and writing responses -- is not in the native slice yet: a compiled
//! executable has no listening socket and no way to call back into a compiled
//! function from a runtime loop. `akk build` refuses those calls (`get`,
//! `post`, `put`, `delete`, `patch`, `route`, `serve`) rather than linking half
//! a server, so this module answers only the three functions it can answer
//! byte for byte.
//!
//! Every sentence a wrong argument produces is the interpreter's own `E129`
//! text, assembled around the call's own spelling and source line, so a
//! program that fails on both engines fails identically.
//!
//! * `rt_server_reply` (`rdi` status, `rsi` body word, `rdx` body tag, `rcx`
//!   content type, `r8` line, `r9` function name) -> `rax` the response.
//! * `rt_server_redirect` (`rdi` status, `rsi` url, `r8` line, `r9` function
//!   name) -> `rax` the response: no body, no content type, a `Location`
//!   header.
//! * `rt_server_header` (`rdi` response, `rsi` name, `rdx` value tag, `rcx`
//!   value word, `r8` line, `r9` function name) -> `rax` a copy of the response
//!   with one more header, exactly as the interpreter copies it.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::value::{TAG_DICT, TAG_INT, TAG_OBJECT, TAG_STR};

/// The byte offsets of an object's words (see `runtime::object`).
const OBJ_CLASS: i32 = 8;

/// The content type a reply carries when the program does not pass its own.
/// The interpreter's spelling of a `server-response` class and its fields, in
/// the order `server_reply_value` builds them. Both spellings of every field
/// are set, so a handler can read whichever it writes.
const CLASS: &str = "server-response";

/// The interned descriptors and sentences the routines quote.
struct Ids {
    class: u32,
    status: u32,
    status_mm: u32,
    body: u32,
    body_mm: u32,
    content_type: u32,
    content_type_mm: u32,
    headers: u32,
    headers_mm: u32,
    location: u32,
    empty: u32,
    e129_prefix: u32,
    e129_after_line: u32,
    e129_after_fn: u32,
    e129_suffix: u32,
    want_status: u32,
    want_redirect: u32,
    want_response: u32,
    identity: u32,
}

/// Emit the three routines.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let ids = Ids {
        class: data.intern(CLASS),
        status: data.intern("status"),
        status_mm: data.intern("အခြေအနေကုဒ်"),
        body: data.intern("body"),
        body_mm: data.intern("အကြောင်းအရာ"),
        content_type: data.intern("content_type"),
        content_type_mm: data.intern("အမျိုးအစား"),
        headers: data.intern("headers"),
        headers_mm: data.intern("ခေါင်းစီး"),
        location: data.intern("Location"),
        empty: data.intern(""),
        // `E129 လိုင်း N တွင် ဆာဗာ၏ "<fn>" အလုပ်သည် <want> လိုအပ်ပါသည်။`
        e129_prefix: data.intern("E129 လိုင်း "),
        e129_after_line: data.intern(" တွင် ဆာဗာ၏ \""),
        e129_after_fn: data.intern("\" အလုပ်သည် "),
        e129_suffix: data.intern(" လိုအပ်ပါသည်။"),
        want_status: data.intern("100 မှ 599 အတွင်း HTTP အခြေအနေ ကုဒ်"),
        want_redirect: data.intern("300 မှ 399 အတွင်း redirect အခြေအနေ"),
        want_response: data.intern("\"အဖြေ\" မှ ရသော response တန်ဖိုးတစ်ခုကို ပထမ အချက်အဖြစ်"),
        identity: data.intern("E129"),
    };
    emit_reply(code, &ids);
    emit_redirect(code, &ids);
    emit_header(code, &ids);
}

/// `rt_server_reply`: `reply(status, body[, content_type])`.
fn emit_reply(code: &mut Code, ids: &Ids) {
    code.label("rt_server_reply");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 status, -16 body word, -24 body tag, -32 content type, -40 line,
    // -48 function name, -56 body text, -64 the headers dict, -72 the object,
    // and the message builder at -104 (capacity), -96 (length), -88 (bytes).
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 100);
    code.jcc(CC_L, "srv_reply_bad_status");
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 599);
    code.jcc(CC_G, "srv_reply_bad_status");
    // The body is `display(body)`: a string as it stands, anything else
    // spelled the way `print` spells it.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_STR as i32);
    code.jcc(CC_E, "srv_reply_body_is_str");
    code.lea_disp8(RDI, RBP, -104);
    code.call("rt_sb_init");
    code.load(R11, -24);
    code.load(RAX, -16);
    code.lea_disp8(RDI, RBP, -104);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_join_repr");
    code.lea_disp8(RDI, RBP, -104);
    code.call("rt_sb_finish");
    code.store(-56, RAX);
    code.jmp("srv_reply_body_done");
    code.label("srv_reply_body_is_str");
    code.load(RAX, -16);
    code.store(-56, RAX);
    code.label("srv_reply_body_done");
    // An empty headers dict: one descriptor, one pair slot per header.
    empty_dict(code, -64);
    code.mov_data_address(RDI, ids.class);
    code.call("rt_obj_new");
    code.store(-72, RAX);
    set_field(code, -72, ids.status, TAG_INT as i32, -8);
    set_field(code, -72, ids.status_mm, TAG_INT as i32, -8);
    set_field(code, -72, ids.body, TAG_STR as i32, -56);
    set_field(code, -72, ids.body_mm, TAG_STR as i32, -56);
    set_field(code, -72, ids.content_type, TAG_STR as i32, -32);
    set_field(code, -72, ids.content_type_mm, TAG_STR as i32, -32);
    set_field(code, -72, ids.headers, TAG_DICT as i32, -64);
    set_field(code, -72, ids.headers_mm, TAG_DICT as i32, -64);
    code.load(RAX, -72);
    code.leave();
    code.ret();

    code.label("srv_reply_bad_status");
    raise_e129(code, ids, -40, -48, ids.want_status);
}

/// `rt_server_redirect`: `redirect(url[, status])`.
fn emit_redirect(code: &mut Code, ids: &Ids) {
    code.label("rt_server_redirect");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 status, -16 url, -24 line, -32 function name, -40 the empty text,
    // -48 the headers dict, -56 the object.
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, R8);
    code.store(-32, R9);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 300);
    code.jcc(CC_L, "srv_redirect_bad_status");
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 399);
    code.jcc(CC_G, "srv_redirect_bad_status");
    // A redirect has no body and no content type, so both are the empty text.
    code.mov_data_address(RAX, ids.empty);
    code.store(-40, RAX);
    // The one header: `Location: <url>`.
    code.mov_imm32(RDI, 48);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr(RAX, RCX);
    code.mov_imm32(RCX, 1);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.mov_data_address(RCX, ids.location);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr_disp32(RAX, 32, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 40, RCX);
    code.mov_data_address(RDI, ids.class);
    code.call("rt_obj_new");
    code.store(-56, RAX);
    set_field(code, -56, ids.status, TAG_INT as i32, -8);
    set_field(code, -56, ids.status_mm, TAG_INT as i32, -8);
    set_field(code, -56, ids.body, TAG_STR as i32, -40);
    set_field(code, -56, ids.body_mm, TAG_STR as i32, -40);
    set_field(code, -56, ids.content_type, TAG_STR as i32, -40);
    set_field(code, -56, ids.content_type_mm, TAG_STR as i32, -40);
    set_field(code, -56, ids.headers, TAG_DICT as i32, -48);
    set_field(code, -56, ids.headers_mm, TAG_DICT as i32, -48);
    code.load(RAX, -56);
    code.leave();
    code.ret();

    code.label("srv_redirect_bad_status");
    raise_e129(code, ids, -24, -32, ids.want_redirect);
}

/// `rt_server_header`: the same response with one more header.
///
/// The interpreter copies the response's fields before it adds the header, so
/// the value the program still holds keeps the headers it had; this routine
/// builds a fresh object the same way, in the same field order.
fn emit_header(code: &mut Code, ids: &Ids) {
    code.label("rt_server_header");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 response, -16 name, -24 value tag, -32 value word, -40 line,
    // -48 function name, -56 the header's text, -64 the old dict, -72 its
    // length, -80 the new dict, -88 the loop index, -96 the new object, and
    // the message builder at -128 (capacity), -120 (length), -112 (bytes).
    code.sub_rsp(176);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    // Only a `server-response` value carries headers.
    code.load(RDI, -8);
    code.load_ptr_disp32(RAX, RDI, OBJ_CLASS);
    code.mov_data_address(RCX, ids.class);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "srv_header_bad_response");
    // The header value is `display(value)`.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_STR as i32);
    code.jcc(CC_E, "srv_header_value_is_str");
    code.lea_disp8(RDI, RBP, -128);
    code.call("rt_sb_init");
    code.load(R11, -24);
    code.load(RAX, -32);
    code.lea_disp8(RDI, RBP, -128);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_join_repr");
    code.lea_disp8(RDI, RBP, -128);
    code.call("rt_sb_finish");
    code.store(-56, RAX);
    code.jmp("srv_header_value_done");
    code.label("srv_header_value_is_str");
    code.load(RAX, -32);
    code.store(-56, RAX);
    code.label("srv_header_value_done");
    // The dict the response already carries.
    code.load(RAX, -8);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.headers);
    code.load(RDX, -40);
    code.call("rt_obj_get");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-64, RAX);
    code.load_ptr_disp32(R10, RAX, 8);
    code.store(-72, R10);
    // A fresh dict with one more pair slot, the old pairs copied in order.
    code.load(RDI, -72);
    code.shl_imm(RDI, 5);
    code.add_imm8(RDI, 48);
    code.call("rt_alloc");
    code.store(-80, RAX);
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr(RAX, RCX);
    // The length starts at the old one: an existing name only replaces a
    // value, and the append below raises the count when it adds a pair.
    code.load(RCX, -72);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-88, RCX);
    code.label("srv_header_copy");
    code.load(RCX, -88);
    code.load(R10, -72);
    code.cmp_rr(RCX, R10);
    code.jcc(CC_AE, "srv_header_copy_done");
    code.load(R10, -64);
    code.load(RCX, -88);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(R10, RCX);
    code.load(R11, -80);
    code.load(RCX, -88);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(R11, RCX);
    for offset in [0, 8, 16, 24] {
        code.load_ptr_disp32(RAX, R10, offset);
        code.store_ptr_disp32(R11, offset, RAX);
    }
    code.load(RCX, -88);
    code.inc(RCX);
    code.store(-88, RCX);
    code.jmp("srv_header_copy");
    code.label("srv_header_copy_done");
    // A name that is already there takes the new value and keeps its place;
    // any other name is appended, which is what a dict does.
    code.mov_imm32_zero(RCX, 0);
    code.store(-88, RCX);
    code.label("srv_header_find");
    code.load(RCX, -88);
    code.load(R10, -72);
    code.cmp_rr(RCX, R10);
    code.jcc(CC_AE, "srv_header_append");
    code.load(R10, -80);
    code.load(RCX, -88);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 24);
    code.add_rr(R10, RCX);
    code.load_ptr(RAX, R10);
    code.load(RCX, -16);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "srv_header_update");
    code.load(RCX, -88);
    code.inc(RCX);
    code.store(-88, RCX);
    code.jmp("srv_header_find");
    code.label("srv_header_update");
    code.load(R10, -80);
    code.load(RCX, -88);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 40);
    code.add_rr(R10, RCX);
    code.load(RAX, -56);
    code.store_ptr(R10, RAX);
    code.jmp("srv_header_dict_done");
    code.label("srv_header_append");
    code.load(R10, -80);
    code.load(RCX, -72);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(R10, RCX);
    code.mov_imm32(RAX, TAG_STR as i32);
    code.store_ptr(R10, RAX);
    code.load(RAX, -16);
    code.store_ptr_disp32(R10, 8, RAX);
    code.mov_imm32(RAX, TAG_STR as i32);
    code.store_ptr_disp32(R10, 16, RAX);
    code.load(RAX, -56);
    code.store_ptr_disp32(R10, 24, RAX);
    code.load(RAX, -80);
    code.load(RCX, -72);
    code.inc(RCX);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.label("srv_header_dict_done");
    // The copy: every field but the headers, in the interpreter's order, then
    // the grown dict under both of its names.
    code.mov_data_address(RDI, ids.class);
    code.call("rt_obj_new");
    code.store(-96, RAX);
    for name in [
        ids.status,
        ids.status_mm,
        ids.body,
        ids.body_mm,
        ids.content_type,
        ids.content_type_mm,
    ] {
        code.load(RAX, -8);
        code.mov_imm32(RSI, TAG_OBJECT as i32);
        code.mov_data_address(RCX, name);
        code.load(RDX, -40);
        code.call("rt_obj_get");
        code.mov_rr(R10, RAX);
        code.load_ptr_disp32(RDX, R10, 0);
        code.load_ptr_disp32(RCX, R10, 8);
        code.load(RDI, -96);
        code.mov_data_address(RSI, name);
        code.call("rt_obj_set");
    }
    set_field(code, -96, ids.headers, TAG_DICT as i32, -80);
    set_field(code, -96, ids.headers_mm, TAG_DICT as i32, -80);
    code.load(RAX, -96);
    code.leave();
    code.ret();

    code.label("srv_header_bad_response");
    raise_e129(code, ids, -40, -48, ids.want_response);
}

/// An empty dict descriptor in `slot`: its kind, a length of zero, and room in
/// the block for the pairs a `header` call later appends.
fn empty_dict(code: &mut Code, slot: i32) {
    code.mov_imm32(RDI, 48);
    code.call("rt_alloc");
    code.store(slot, RAX);
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr(RAX, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store_ptr_disp32(RAX, 8, RCX);
}

/// `rdi` = the object in `obj_slot`, then one field: `rsi` its name, `rdx` its
/// tag, `rcx` the word in `word_slot`.
fn set_field(code: &mut Code, obj_slot: i32, name: u32, tag: i32, word_slot: i32) {
    code.load(RDI, obj_slot);
    code.mov_data_address(RSI, name);
    code.mov_imm32(RDX, tag);
    code.load(RCX, word_slot);
    code.call("rt_obj_set");
}

/// The `E129` sentence a wrong argument raises, built from the call's line and
/// its own spelling, then raised as a pending error (`CheckError` unwinds it,
/// so a `စမ်းရန်`/`ဖမ်းပါ` catches it exactly as it does when interpreted).
fn raise_e129(code: &mut Code, ids: &Ids, line_slot: i32, fn_slot: i32, want: u32) {
    code.lea_disp8(RDI, RBP, -128);
    code.call("rt_sb_init");
    append(code, -128, ids.e129_prefix);
    code.load(RAX, line_slot);
    code.call("rt_str_int");
    append_reg(code, -128, RAX);
    append(code, -128, ids.e129_after_line);
    append_slot(code, -128, fn_slot);
    append(code, -128, ids.e129_after_fn);
    append(code, -128, want);
    append(code, -128, ids.e129_suffix);
    code.lea_disp8(RDI, RBP, -128);
    code.call("rt_sb_finish");
    code.mov_data_address(RCX, ids.identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn append(code: &mut Code, builder: i8, word: u32) {
    code.mov_data_address(RSI, word);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

fn append_slot(code: &mut Code, builder: i8, slot: i32) {
    code.load(RSI, slot);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

fn append_reg(code: &mut Code, builder: i8, from: u8) {
    code.mov_rr(RSI, from);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}
