//! The `server-request` object compiled programs hand a handler: step 3 of the
//! native plan (`Step.md`).
//!
//! When interpreted, the server library builds one object per request, with
//! every field under both spellings so a handler reads whichever it writes:
//!
//! ```text
//!   server-request {
//!     method: "GET", နည်းလမ်း: "GET",
//!     path: "/a/b", လမ်း: "/a/b",
//!     query: "x=1", မေးခွန်း: "x=1",
//!     body: "", ကိုယ်ထည်: "",
//!     headers: "Host: x\n", ခေါင်းစီး: "Host: x\n",
//!     path_params: {"id": "42"}, လမ်းအပိုင်း: {"id": "42"},
//!     query_params: {"x": "1"}, မေးခွန်းအပိုင်း: {"x": "1"}
//!   }
//! ```
//!
//! This module builds that object from the six pieces step 2's parser answers,
//! plus the two parameter blocks the route matcher (step 4) and the query
//! splitter below produce. Nothing here opens a socket or dispatches: `serve`
//! is still refused with `E177`, so the routines are linked and tested but no
//! compiled statement reaches them yet.
//!
//! The routines, all following the runtime convention (arguments in `rdi`,
//! `rsi`, `rdx`; answer in `rax`):
//!
//! * `rt_server_decode_range` -- `rdi` base, `rsi` length, `rdx` non-zero when
//!   `+` means a space (query text) -> `rax` a fresh string descriptor.
//! * `rt_server_decode` -- `rdi` a string descriptor, `rsi` the plus flag ->
//!   `rax` the decoded copy.
//! * `rt_server_query_pairs` -- `rdi` the raw query text (what the request
//!   object carries as `query`) -> `rax` a block `{count, name, value, ...}`,
//!   split on `&` and `=`, both sides decoded the way the interpreter's
//!   `split_query` does (a repeated name keeps its first place and its last
//!   value when the block becomes a dict).
//! * `rt_server_dict_from_pairs` -- `rdi` such a block, or 0 -> `rax` a dict
//!   with one pair per entry (0 is the empty dict).
//! * `rt_server_request` -- `rdi` a seven-word block: method, path, query,
//!   body, headers, path-parameter block, query-parameter block -> `rax` the
//!   request object, fields in the interpreter's order.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::value::{TAG_DICT, TAG_STR};

/// The interpreter's class name and field spellings, in `server_request_value`
/// order.
const CLASS: &str = "server-request";

struct Ids {
    class: u32,
    method: u32,
    method_mm: u32,
    path: u32,
    path_mm: u32,
    query: u32,
    query_mm: u32,
    body: u32,
    body_mm: u32,
    headers: u32,
    headers_mm: u32,
    path_params: u32,
    path_params_mm: u32,
    query_params: u32,
    query_params_mm: u32,
    empty: u32,
}

/// The words of the block `rt_server_request` reads.
const PART_METHOD: i32 = 0;
const PART_PATH: i32 = 8;
const PART_QUERY: i32 = 16;
const PART_BODY: i32 = 24;
const PART_HEADERS: i32 = 32;
const PART_PATH_PAIRS: i32 = 40;
const PART_QUERY_PAIRS: i32 = 48;

pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let ids = Ids {
        class: data.intern(CLASS),
        method: data.intern("method"),
        method_mm: data.intern("နည်းလမ်း"),
        path: data.intern("path"),
        path_mm: data.intern("လမ်း"),
        query: data.intern("query"),
        query_mm: data.intern("မေးခွန်း"),
        body: data.intern("body"),
        body_mm: data.intern("ကိုယ်ထည်"),
        headers: data.intern("headers"),
        headers_mm: data.intern("ခေါင်းစီး"),
        path_params: data.intern("path_params"),
        path_params_mm: data.intern("လမ်းအပိုင်း"),
        query_params: data.intern("query_params"),
        query_params_mm: data.intern("မေးခွန်းအပိုင်း"),
        empty: data.intern(""),
    };
    emit_hex(code);
    emit_decode_range(code);
    emit_decode(code);
    emit_query_pairs(code, &ids);
    emit_dict_from_pairs(code);
    emit_request(code, &ids);
}

/// `rt_server_hex`: `rax` a byte, `rax` its value as a hex digit or `-1`.
fn emit_hex(code: &mut Code) {
    code.label("req_hex");
    code.cmp_imm32(RAX, 48);
    code.jcc(CC_L, "req_hex_bad");
    code.cmp_imm32(RAX, 57);
    code.jcc(CC_LE, "req_hex_digit");
    code.cmp_imm32(RAX, 65);
    code.jcc(CC_L, "req_hex_bad");
    code.cmp_imm32(RAX, 70);
    code.jcc(CC_LE, "req_hex_upper");
    code.cmp_imm32(RAX, 97);
    code.jcc(CC_L, "req_hex_bad");
    code.cmp_imm32(RAX, 102);
    code.jcc(CC_LE, "req_hex_lower");
    code.jmp("req_hex_bad");
    code.label("req_hex_digit");
    code.sub_imm32(RAX, 48);
    code.ret();
    code.label("req_hex_upper");
    code.sub_imm32(RAX, 55);
    code.ret();
    code.label("req_hex_lower");
    code.sub_imm32(RAX, 87);
    code.ret();
    code.label("req_hex_bad");
    code.mov_imm32(RAX, -1);
    code.ret();
}

/// `rt_server_decode_range`: percent-decode `length` bytes at `base`.
///
/// A `%XX` becomes the byte it names, `+` a space when `plus` is non-zero, and
/// everything else (a stray `%`, an incomplete escape) is copied as it came --
/// the interpreter's `decode_component`. A decoded byte is never longer than
/// the text it came from, so the copy is allocated at the source length.
fn emit_decode_range(code: &mut Code) {
    code.label("rt_server_decode_range");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 base, -16 length, -24 plus flag, -32 the answer, -40 index,
    // -48 its length, -56 the high nibble.
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load(RDI, -16);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);
    code.store(-48, RAX);

    code.label("req_dec_loop");
    code.load(RAX, -40);
    code.load(RCX, -16);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "req_dec_done");
    code.load(R11, -8);
    code.load(R10, -40);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 37);
    code.jcc(CC_NE, "req_dec_plain");
    // An escape needs two more bytes.
    code.load(RCX, -40);
    code.add_imm32(RCX, 2);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "req_dec_plain");
    code.load(RCX, -40);
    code.inc(RCX);
    code.load_byte_index(RAX, R11, RCX);
    code.call("req_hex");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "req_dec_plain");
    code.store(-56, RAX);
    code.load(RCX, -40);
    code.add_imm32(RCX, 2);
    code.load_byte_index(RAX, R11, RCX);
    code.call("req_hex");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "req_dec_plain");
    code.load(RCX, -56);
    code.shl_imm(RCX, 4);
    code.add_rr(RCX, RAX);
    code.load(R10, -32);
    code.add_imm32(R10, 8);
    code.load(RDX, -48);
    code.store_byte_index(R10, RDX, RCX);
    code.load(RDX, -40);
    code.add_imm32(RDX, 3);
    code.store(-40, RDX);
    code.jmp("req_dec_grow");

    code.label("req_dec_plain");
    code.load(R11, -8);
    code.load(R10, -40);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 43);
    code.jcc(CC_NE, "req_dec_copy");
    code.load(RCX, -24);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "req_dec_copy");
    code.mov_imm32(RAX, 32);
    code.label("req_dec_copy");
    code.load(R10, -32);
    code.add_imm32(R10, 8);
    code.load(RDX, -48);
    code.store_byte_index(R10, RDX, RAX);
    code.load(RDX, -40);
    code.inc(RDX);
    code.store(-40, RDX);

    code.label("req_dec_grow");
    code.load(RDX, -48);
    code.inc(RDX);
    code.store(-48, RDX);
    code.jmp("req_dec_loop");

    code.label("req_dec_done");
    code.load(R10, -32);
    code.load(RDX, -48);
    code.store_ptr(R10, RDX);
    code.load(RAX, -32);
    code.leave();
    code.ret();
}

/// `rt_server_decode`: decode a whole string descriptor.
fn emit_decode(code: &mut Code) {
    code.label("rt_server_decode");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load_ptr_disp32(RSI, RDI, 0);
    code.load(RDI, -8);
    code.add_imm32(RDI, 8);
    code.load(RDX, -16);
    code.call("rt_server_decode_range");
    code.leave();
    code.ret();
}

/// `rt_server_query_pairs`: the query text as `{count, name, value, ...}`.
///
/// The same split the interpreter's `split_query` does: `&` ends a pair, the
/// first `=` divides name from value, a piece with no `=` has an empty value,
/// an empty piece is skipped, and both sides are decoded with `+` as a space.
fn emit_query_pairs(code: &mut Code, ids: &Ids) {
    code.label("rt_server_query_pairs");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 text, -16 length, -24 cursor, -32 pieces, -40 inside a piece,
    // -48 the block, -56 the pairs written, -64 the piece's start, -72 the
    // `=` position (the piece's end when there is none), -80 a test cursor,
    // -88 the decoded name, -96 the decoded value.
    code.sub_rsp(144);
    code.store(-8, RDI);
    code.load_ptr_disp32(RAX, RDI, 0);
    code.store(-16, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-24, RAX);
    code.store(-32, RAX);
    code.store(-40, RAX);

    // How many non-empty pieces there are.
    code.label("req_qp_count_loop");
    code.load(RAX, -24);
    code.load(RCX, -16);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "req_qp_count_done");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -24);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 38);
    code.jcc(CC_NE, "req_qp_count_mark");
    code.load(RCX, -40);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "req_qp_count_clear");
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);
    code.label("req_qp_count_clear");
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);
    code.jmp("req_qp_count_next");
    code.label("req_qp_count_mark");
    code.mov_imm32(RCX, 1);
    code.store(-40, RCX);
    code.label("req_qp_count_next");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("req_qp_count_loop");
    code.label("req_qp_count_done");
    code.load(RCX, -40);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "req_qp_ready");
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);

    // The block: a count word, then a name and a value per pair.
    code.label("req_qp_ready");
    code.load(RDI, -32);
    code.shl_imm(RDI, 4);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.load(RCX, -32);
    code.store_ptr(RAX, RCX);
    code.xor_rr(RAX, RAX);
    code.store(-56, RAX);
    code.store(-24, RAX);

    code.label("req_qp_piece");
    code.load(RCX, -24);
    code.store(-64, RCX);
    code.label("req_qp_find_end");
    code.load(RAX, -24);
    code.load(RCX, -16);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "req_qp_end_found");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -24);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, 38);
    code.jcc(CC_E, "req_qp_end_found");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("req_qp_find_end");

    code.label("req_qp_end_found");
    code.load(RCX, -24);
    code.load(RDX, -64);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_LE, "req_qp_next");
    // The `=`: the end of the piece until one is found.
    code.load(RCX, -24);
    code.store(-72, RCX);
    code.load(RCX, -64);
    code.store(-80, RCX);
    code.label("req_qp_find_eq");
    code.load(RAX, -80);
    code.load(RCX, -24);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "req_qp_eq_done");
    code.load(R11, -8);
    code.add_imm32(R11, 8);
    code.load(R10, -80);
    code.load_byte_index(RCX, R11, R10);
    code.cmp_imm32(RCX, 61);
    code.jcc(CC_NE, "req_qp_eq_next");
    code.load(RCX, -80);
    code.store(-72, RCX);
    code.jmp("req_qp_eq_done");
    code.label("req_qp_eq_next");
    code.load(RCX, -80);
    code.inc(RCX);
    code.store(-80, RCX);
    code.jmp("req_qp_find_eq");

    code.label("req_qp_eq_done");
    code.load(RDI, -8);
    code.add_imm32(RDI, 8);
    code.load(RCX, -64);
    code.add_rr(RDI, RCX);
    code.load(RSI, -72);
    code.load(RCX, -64);
    code.sub_rr(RSI, RCX);
    code.mov_imm32(RDX, 1);
    code.call("rt_server_decode_range");
    code.store(-88, RAX);
    // A piece with no `=` has the empty value.
    code.load(RCX, -72);
    code.load(RDX, -24);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "req_qp_no_value");
    code.load(RDI, -8);
    code.add_imm32(RDI, 8);
    code.load(RCX, -72);
    code.add_rr(RDI, RCX);
    code.inc(RDI);
    code.load(RSI, -24);
    code.load(RCX, -72);
    code.sub_rr(RSI, RCX);
    code.dec(RSI);
    code.mov_imm32(RDX, 1);
    code.call("rt_server_decode_range");
    code.jmp("req_qp_store");
    code.label("req_qp_no_value");
    code.mov_data_address(RAX, ids.empty);
    code.label("req_qp_store");
    code.store(-96, RAX);
    code.load(R10, -48);
    code.add_imm32(R10, 8);
    code.load(RDX, -56);
    code.shl_imm(RDX, 4);
    code.add_rr(R10, RDX);
    code.load(RCX, -88);
    code.store_ptr(R10, RCX);
    code.load(RCX, -96);
    code.store_ptr_disp32(R10, 8, RCX);
    code.load(RDX, -56);
    code.inc(RDX);
    code.store(-56, RDX);

    code.label("req_qp_next");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.load(RCX, -16);
    code.load(RAX, -24);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_L, "req_qp_piece");
    code.load(RAX, -48);
    code.leave();
    code.ret();
}

/// `rt_server_dict_from_pairs`: a parameter block as a dict (0 is empty).
fn emit_dict_from_pairs(code: &mut Code) {
    code.label("rt_server_dict_from_pairs");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 block, -16 count, -24 dict, -32 index.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.test_rr(RDI, RDI);
    code.jcc(CC_NE, "req_dp_pairs");
    code.mov_imm32(RDI, 48);
    code.call("rt_alloc");
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr(RAX, RCX);
    code.xor_rr(RCX, RCX);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.leave();
    code.ret();

    code.label("req_dp_pairs");
    code.load_ptr(RAX, RDI);
    code.store(-16, RAX);
    code.load(RDI, -16);
    code.shl_imm(RDI, 5);
    code.add_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.xor_rr(RCX, RCX);
    code.store(-32, RCX);
    code.label("req_dp_copy");
    code.load(RCX, -32);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_GE, "req_dp_done");
    code.load(R10, -8);
    code.add_imm32(R10, 8);
    code.load(RCX, -32);
    code.shl_imm(RCX, 4);
    code.add_rr(R10, RCX);
    code.load(R11, -24);
    code.add_imm32(R11, 16);
    code.load(RCX, -32);
    code.shl_imm(RCX, 5);
    code.add_rr(R11, RCX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr_disp32(R11, 0, RCX);
    code.load_ptr_disp32(RAX, R10, 0);
    code.store_ptr_disp32(R11, 8, RAX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr_disp32(R11, 16, RCX);
    code.load_ptr_disp32(RAX, R10, 8);
    code.store_ptr_disp32(R11, 24, RAX);
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);
    code.jmp("req_dp_copy");
    code.label("req_dp_done");
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_server_request`: the object, with the interpreter's field order.
fn emit_request(code: &mut Code, ids: &Ids) {
    code.label("rt_server_request");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the parts block, -16 the object, -24 the path pairs as a dict,
    // -32 the query pairs as a dict.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.mov_data_address(RDI, ids.class);
    code.call("rt_obj_new");
    code.store(-16, RAX);

    for (name, offset) in [
        (ids.method, PART_METHOD),
        (ids.method_mm, PART_METHOD),
        (ids.path, PART_PATH),
        (ids.path_mm, PART_PATH),
        (ids.query, PART_QUERY),
        (ids.query_mm, PART_QUERY),
        (ids.body, PART_BODY),
        (ids.body_mm, PART_BODY),
        (ids.headers, PART_HEADERS),
        (ids.headers_mm, PART_HEADERS),
    ] {
        code.load(RDI, -16);
        code.mov_data_address(RSI, name);
        code.mov_imm32(RDX, TAG_STR as i32);
        code.load(RCX, -8);
        code.load_ptr_disp32(RCX, RCX, offset);
        code.call("rt_obj_set");
    }

    code.load(RAX, -8);
    code.load_ptr_disp32(RDI, RAX, PART_PATH_PAIRS);
    code.call("rt_server_dict_from_pairs");
    code.store(-24, RAX);
    code.load(RAX, -8);
    code.load_ptr_disp32(RDI, RAX, PART_QUERY_PAIRS);
    code.call("rt_server_dict_from_pairs");
    code.store(-32, RAX);

    for (name, slot) in [
        (ids.path_params, -24),
        (ids.path_params_mm, -24),
        (ids.query_params, -32),
        (ids.query_params_mm, -32),
    ] {
        code.load(RDI, -16);
        code.mov_data_address(RSI, name);
        code.mov_imm32(RDX, TAG_DICT as i32);
        code.load(RCX, slot);
        code.call("rt_obj_set");
    }

    code.load(RAX, -16);
    code.leave();
    code.ret();
}

// The check
// ---------------------------------------------------------------------------

/// The object is not reachable from the language yet (`serve` is step 4), so
/// the check builds its own program: listen, accept one connection, parse the
/// request, split its query, build the request object and print its `repr`.
/// What the program prints is compared with the interpreter's own rendering of
/// `server_request_value` for the same request -- so the field order, both
/// spellings, the dicts and the decoding are proven against the engine a
/// program would run on today.
#[cfg(test)]
mod request_check {
    use super::*;
    use crate::backend::x86_64::encode::CC_NE;
    use crate::backend::x86_64::Image;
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
            "akk-request-{}-{}{}",
            tag,
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        ))
    }

    /// Build a program that parses one request, builds the request object and
    /// prints its repr. `path_pair` adds one hand-built path parameter
    /// (`id` -> `42`), the piece the route matcher (step 4) will supply.
    fn build(path: &PathBuf, port: u16, capacity: u32, path_pair: bool) {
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
        let buffer = data.reserve_arena(capacity as usize);
        let pair_name = data.intern("id");
        let pair_value = data.intern("42");

        code.push(RBP);
        code.mov_rbp_rsp();
        // -24 the parser's record, -80 the parts block (seven words).
        code.sub_rsp(0x90);
        code.mov_imm32(RDI, port as i32);
        code.call("rt_net_listen");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "req_check_listen_failed");
        code.mov_rr(RDI, RAX);
        code.call("rt_net_accept");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "req_check_accept_failed");
        code.mov_rr(RDI, RAX);
        code.mov_data_address(RSI, buffer);
        code.mov_imm32(RDX, capacity as i32);
        code.call("rt_http_request");
        code.store(-24, RAX);
        code.load(R10, -24);
        code.load_ptr_disp32(RAX, R10, 40);
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, "req_check_parsed");

        // The five text fields straight from the parser's record.
        for offset in [0, 8, 16, 24, 32] {
            code.load(R10, -24);
            code.load_ptr_disp32(RAX, R10, offset);
            code.store(-80 + offset, RAX);
        }
        // The path parameters, a block of one pair when the case asks for it.
        if path_pair {
            code.mov_imm32(RDI, 24);
            code.call("rt_alloc");
            code.store(-40, RAX);
            code.mov_imm32(RCX, 1);
            code.store_ptr(RAX, RCX);
            code.mov_data_address(RCX, pair_name);
            code.store_ptr_disp32(RAX, 8, RCX);
            code.mov_data_address(RCX, pair_value);
            code.store_ptr_disp32(RAX, 16, RCX);
        } else {
            code.xor_rr(RAX, RAX);
            code.store(-40, RAX);
        }
        // The query parameters, split and decoded by the runtime.
        code.load(R10, -24);
        code.load_ptr_disp32(RDI, R10, 16);
        code.call("rt_server_query_pairs");
        code.store(-32, RAX);

        code.lea_disp8(RDI, RBP, -80);
        code.call("rt_server_request");
        code.mov_rr(RDI, RAX);
        code.call("rt_obj_to_str");
        code.call("rt_print_str");
        code.mov_imm32_zero(RAX, 0);
        code.call("rt_exit");

        code.label("req_check_parsed");
        code.mov_imm32_zero(RAX, 0);
        code.call("rt_exit");
        code.label("req_check_listen_failed");
        code.mov_imm32_zero(RAX, 2);
        code.call("rt_exit");
        code.label("req_check_accept_failed");
        code.mov_imm32_zero(RAX, 3);
        code.call("rt_exit");

        crate::runtime::emit(
            &mut code,
            &mut data,
            target,
            &mut imports,
            error_prefix,
            error_identity,
            error_payload,
            str_mode,
            heap,
            false,
            false,
        );
        emit(&mut code, &mut data);
        let (text, data_fixups) = code.finish().expect("the request runtime assembles");
        let (bytes, data_pointers) = data.into_parts();
        let mut image = Image {
            entry: 0,
            text,
            data: bytes,
            data_fixups,
            data_pointers,
            imports,
        };
        let executable = match target {
            Target::WindowsX86_64 => crate::backend::object::pe::write(&mut image),
            Target::LinuxX86_64 => Ok(crate::backend::object::elf::write(&mut image)),
        }
        .expect("the image writes");
        crate::backend::link::write(path, &executable).expect("the executable lands on disk");
    }

    /// Send `request` to a fresh build and return what it printed.
    fn run_case(tag: &str, capacity: u32, path_pair: bool, request: &[u8]) -> String {
        let port = free_port();
        let path = executable_path(tag);
        build(&path, port, capacity, path_pair);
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
                    "{}: the program never accepted (exit {:?}, stderr {:?})",
                    tag,
                    output.status.code(),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        };
        stream.write_all(request).expect("the request reaches it");
        stream.flush().expect("the request is flushed");
        let mut ignored = Vec::new();
        let _ = stream.read_to_end(&mut ignored);
        drop(stream);
        let output = child.wait_with_output().expect("the program finishes");
        let _ = std::fs::remove_file(&path);
        assert!(
            output.status.success(),
            "{}: the program failed (exit {:?}, stderr {:?})",
            tag,
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
    }

    #[test]
    fn the_request_object_has_the_interpreter_shape() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case(
            "shape",
            256,
            true,
            b"GET /a/b?x=1&y=2 HTTP/1.1\r\nHost: example\r\n\r\n",
        );
        let expected = crate::value::server_request_repr(
            "GET",
            "/a/b",
            "x=1&y=2",
            "",
            "Host: example\n",
            &[("id".to_string(), "42".to_string())],
            &[
                ("x".to_string(), "1".to_string()),
                ("y".to_string(), "2".to_string()),
            ],
        );
        assert_eq!(printed, expected + "\n");
    }

    #[test]
    fn an_empty_query_and_no_route_parameters_are_empty_dicts() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case("empty", 256, false, b"GET / HTTP/1.1\r\n\r\n");
        let expected = crate::value::server_request_repr("GET", "/", "", "", "", &[], &[]);
        assert_eq!(printed, expected + "\n");
    }

    #[test]
    fn the_query_is_split_and_percent_decoded_like_the_interpreter() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case(
            "decode",
            256,
            false,
            "GET /u?name=%E1%80%99&x=a+b%2Bc&flag HTTP/1.1\r\n\r\n".as_bytes(),
        );
        let expected = crate::value::server_request_repr(
            "GET",
            "/u",
            "name=%E1%80%99&x=a+b%2Bc&flag",
            "",
            "",
            &[],
            &[
                ("name".to_string(), "မ".to_string()),
                ("x".to_string(), "a b+c".to_string()),
                ("flag".to_string(), "".to_string()),
            ],
        );
        assert_eq!(printed, expected + "\n");
    }
}
