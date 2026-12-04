//! The two callbacks a compiled `serve` gives the runtime: which route answers
//! a request, and which compiled function answers that route.
//!
//! The runtime's loop (`runtime::serve`) owns the socket, the parser and the
//! response, but two things only the program knows have to be code:
//!
//! * `native_match(method, path)` -> `rax` the route index or `-1`, `rdx` the
//!   `path_params` block (0 when the route has none). The interpreter tries
//!   every literal route first, then the patterns in registration order, and
//!   so does this: a `/users/me` wins over `/users/:id`.
//! * `native_dispatch(index, request)` -> `rax` the handler's word and `rdx` its
//!   tag, or `rdx = 0xFFFF` when the handler left a run-time failure pending.
//!
//! The route table (`crate::backend::routes`) is the same list the `Allow`
//! header is built from, so a route index means one thing everywhere.

use super::encode::*;
use super::{Code, Data, Kind, TypedProgram};
use crate::backend::routes::Route;
use crate::ir::mir::MirProgram;
use crate::runtime::serve::{TAG_RAISED, TAG_UNIT};
use crate::runtime::value::{
    TAG_DICT, TAG_FLOAT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET, TAG_STR, TAG_TUPLE,
};

/// Emit `native_match` and `native_dispatch` for `routes`.
pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    program: &MirProgram,
    typed: &TypedProgram,
    routes: &[Route],
    identity: u32,
) -> Result<(), String> {
    emit_match(code, data, routes);
    emit_dispatch(code, data, program, typed, routes, identity)
}

/// `native_match`: the interpreter's `find_server_route` as generated code.
fn emit_match(code: &mut Code, data: &mut Data, routes: &[Route]) {
    code.label("native_match");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    // Exact paths first, whatever their registration order.
    for (index, route) in routes.iter().enumerate() {
        if route.path.contains(':') {
            continue;
        }
        let method = data.intern(&route.method);
        let path = data.intern(&route.path);
        let next = format!("match_literal_next_{index}");
        code.load(RAX, -8);
        code.mov_data_address(RCX, method);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, &next);
        code.load(RAX, -16);
        code.mov_data_address(RCX, path);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, &next);
        code.mov_imm32(RAX, index as i32);
        code.xor_rr(RDX, RDX);
        code.leave();
        code.ret();
        code.label(&next);
    }
    // Then the patterns, in the order they were registered.
    for (index, route) in routes.iter().enumerate() {
        if !route.path.contains(':') {
            continue;
        }
        let method = data.intern(&route.method);
        let path = data.intern(&route.path);
        let next = format!("match_pattern_next_{index}");
        code.load(RAX, -8);
        code.mov_data_address(RCX, method);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, &next);
        code.mov_data_address(RDI, path);
        code.load(RSI, -16);
        code.call("rt_route_match");
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &next);
        code.mov_rr(RDX, RAX);
        code.mov_imm32(RAX, index as i32);
        code.leave();
        code.ret();
        code.label(&next);
    }
    code.mov_imm32(RAX, -1);
    code.xor_rr(RDX, RDX);
    code.leave();
    code.ret();
}

/// `native_dispatch`: route index -> the compiled handler's call.
fn emit_dispatch(
    code: &mut Code,
    data: &mut Data,
    program: &MirProgram,
    typed: &TypedProgram,
    routes: &[Route],
    identity: u32,
) -> Result<(), String> {
    code.label("native_dispatch");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RSI);
    for (index, route) in routes.iter().enumerate() {
        let next = format!("dispatch_next_{index}");
        code.cmp_imm32(RDI, index as i32);
        code.jcc(CC_NE, &next);
        let Some(handler) = typed.index_of(&route.handler) else {
            return Err(super::unsupported(&format!(
                "a route whose handler \"{}\" is not a function of this program",
                route.handler
            )));
        };
        let tag = match typed.functions[handler].result {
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
                    route.handler,
                    other.name()
                )))
            }
        };
        code.load(RDI, -8);
        code.call(&super::gen::function_label(handler));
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
    // No route at this index: nothing, as a handler that never returns one.
    code.xor_rr(RAX, RAX);
    code.mov_imm32(RDX, TAG_NULL as i32);
    code.leave();
    code.ret();
    code.label("dispatch_raised");
    code.xor_rr(RAX, RAX);
    code.mov_imm32(RDX, TAG_RAISED);
    code.leave();
    code.ret();
    let _ = (data, program);
    Ok(())
}
