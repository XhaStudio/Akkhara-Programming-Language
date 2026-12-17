//! The two callbacks a compiled `serve` gives the runtime: which route answers
//! a request, and which compiled function answers that route.
//!
//! The runtime's loop (`runtime::serve`) owns the socket, the parser and the
//! response, but two things only the program knows have to be code:
//!
//! * `native_match(method, path)` -> `rax` the route index or `-1`, `rdx` the
//!   `path_params` block (0 when the route has none). The table is the
//!   run-time one (`runtime::route_add`): it holds a count and, per route,
//!   `{method, path, shape, handler, line}`. The interpreter tries every
//!   literal route first, then the patterns in registration order, and so does
//!   this: a `/users/me` wins over `/users/:id`.
//! * `native_dispatch(index, request)` -> `rax` the handler's word and `rdx` its
//!   tag, or `rdx = 0xFFFF` when the handler left a run-time failure pending.
//!   The entry's handler name is compared with the names the program
//!   registered (`routes::handlers`), and the matching compiled function is
//!   called.
//!
//! The route table is the same list the `Allow` header is built from, so a
//! route index means one thing everywhere.

use super::encode::*;
use super::{Code, Data, Kind, TypedProgram, R10, R11, R8, R9};
use crate::ir::mir::MirProgram;
use crate::runtime::serve::{TAG_RAISED, TAG_UNIT};
use crate::runtime::value::{
    TAG_DICT, TAG_FLOAT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET, TAG_STR, TAG_TUPLE,
};

/// Emit `native_match` and `native_dispatch` over the run-time `table`.
pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    program: &MirProgram,
    typed: &TypedProgram,
    handlers: &[String],
    table: u32,
    identity: u32,
) -> Result<(), String> {
    emit_match(code, data, table);
    emit_dispatch(code, data, program, typed, handlers, table, identity)
}

/// `entry` = `table` + 8 + `index` * 40: one entry's address.
fn entry_ptr(code: &mut Code, table: u32, index: i32, into: i32) {
    code.load(RCX, index);
    code.mov_imm32_zero(R8, 40);
    code.imul_rr(RCX, R8);
    code.mov_data_address(RAX, table);
    code.add_imm32(RAX, 8);
    code.add_rr(RAX, RCX);
    code.store(into, RAX);
}

/// Whether the entry's path is a pattern (`rt_http_find(path, ":") != -1`):
/// answers `rax` the index of the `:` or `-1`.
fn path_colon(code: &mut Code, colon: u32, entry: i32) {
    code.load(RAX, entry);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.mov_rr(RDI, RAX);
    code.add_imm32(RDI, 8);
    code.load_ptr(RSI, RAX);
    code.mov_data_address(RDX, colon);
    code.mov_imm32_zero(RCX, 1);
    code.call("rt_http_find");
}

/// `native_match`: the interpreter's `find_server_route` over the run-time
/// table: exact paths first, then patterns, each in registration order.
fn emit_match(code: &mut Code, data: &mut Data, table: u32) {
    let colon = data.blob(b":");
    code.label("native_match");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    // -8 method, -16 path, -24 count, -32 index, -40 entry, -48 entry path
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_data_address(RCX, table);
    code.load_ptr(RAX, RCX);
    code.store(-24, RAX);

    // Exact paths first, whatever their registration order.
    code.mov_imm32_zero(R10, 0);
    code.store(-32, R10);
    code.label("match_literal_loop");
    code.load(R10, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "match_patterns_start");
    entry_ptr(code, table, -32, -40);
    path_colon(code, colon, -40);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "match_literal_next");
    code.load(RAX, -8);
    code.load(RCX, -40);
    code.load_ptr(RCX, RCX);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "match_literal_next");
    code.load(RAX, -16);
    code.load(RCX, -40);
    code.load_ptr_disp32(RCX, RCX, 8);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "match_literal_next");
    code.load(RAX, -32);
    code.xor_rr(RDX, RDX);
    code.leave();
    code.ret();
    code.label("match_literal_next");
    code.load(R10, -32);
    code.inc(R10);
    code.store(-32, R10);
    code.jmp("match_literal_loop");

    // Then the patterns, in the order they were registered.
    code.label("match_patterns_start");
    code.mov_imm32_zero(R10, 0);
    code.store(-32, R10);
    code.label("match_pattern_loop");
    code.load(R10, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "match_none");
    entry_ptr(code, table, -32, -40);
    path_colon(code, colon, -40);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "match_pattern_next");
    code.load(RAX, -8);
    code.load(RCX, -40);
    code.load_ptr(RCX, RCX);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "match_pattern_next");
    code.load(RDI, -40);
    code.load_ptr_disp32(RDI, RDI, 8);
    code.load(RSI, -16);
    code.call("rt_route_match");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "match_pattern_next");
    code.mov_rr(RDX, RAX);
    code.load(RAX, -32);
    code.leave();
    code.ret();
    code.label("match_pattern_next");
    code.load(R10, -32);
    code.inc(R10);
    code.store(-32, R10);
    code.jmp("match_pattern_loop");

    code.label("match_none");
    code.mov_imm32(RAX, -1);
    code.xor_rr(RDX, RDX);
    code.leave();
    code.ret();
}

/// `native_dispatch`: route index -> the compiled handler's call, chosen by
/// the handler name the table entry carries.
fn emit_dispatch(
    code: &mut Code,
    data: &mut Data,
    _program: &MirProgram,
    typed: &TypedProgram,
    handlers: &[String],
    table: u32,
    identity: u32,
) -> Result<(), String> {
    code.label("native_dispatch");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    // -8 request, -16 handler descriptor, -24 entry address
    code.store(-8, RSI);
    code.mov_rr(RCX, RDI);
    code.mov_imm32_zero(R8, 40);
    code.imul_rr(RCX, R8);
    code.mov_data_address(RAX, table);
    code.add_imm32(RAX, 8);
    code.add_rr(RAX, RCX);
    code.store(-24, RAX);
    code.load_ptr_disp32(RAX, RAX, 24);
    code.store(-16, RAX);
    for (index, handler) in handlers.iter().enumerate() {
        let next = format!("dispatch_next_{index}");
        code.load(RAX, -16);
        let name = data.intern(handler);
        code.mov_data_address(RCX, name);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, &next);
        let Some(handler_index) = typed.index_of(handler) else {
            return Err(super::unsupported(&format!(
                "a route whose handler \"{}\" is not a function of this program",
                handler
            )));
        };
        let tag = match typed.functions[handler_index].result {
            None => TAG_UNIT as u64,
            Some(Kind::Str) => TAG_STR,
            Some(Kind::Int) => crate::runtime::value::TAG_INT,
            Some(Kind::Float) => TAG_FLOAT,
            Some(Kind::Bool) => crate::runtime::value::TAG_BOOL,
            Some(Kind::Null) => TAG_NULL,
            Some(Kind::List) => TAG_LIST,
            Some(Kind::Tuple) => TAG_TUPLE,
            Some(Kind::Set) => TAG_SET,
            Some(Kind::Dict) => TAG_DICT,
            Some(Kind::Object) => TAG_OBJECT,
            // A function value has no display text, and a dynamic answer has no
            // static tag to send: refusing says so instead of guessing one.
            Some(other) => {
                return Err(super::unsupported(&format!(
                    "a route whose handler \"{}\" answers a {} (its answer's kind is not settled)",
                    handler,
                    other.name()
                )))
            }
        };
        code.load(RDI, -8);
        code.call(&super::gen::function_label(handler_index));
        // A run-time failure is pending: the loop answers 500 and carries on.
        code.mov_data_address(RCX, identity);
        code.load_ptr(RDX, RCX);
        code.test_rr(RDX, RDX);
        code.jcc(CC_NE, "dispatch_raised");
        code.mov_imm32(RDX, tag as i32);
        code.leave();
        code.ret();
        code.label(&next);
    }
    // A handler name the program never registered: nothing, as a handler that
    // never returns one.
    code.xor_rr(RAX, RAX);
    code.mov_imm32(RDX, TAG_NULL as i32);
    code.leave();
    code.ret();
    code.label("dispatch_raised");
    code.xor_rr(RAX, RAX);
    code.mov_imm32(RDX, TAG_RAISED as i32);
    code.leave();
    code.ret();
    Ok(())
}
