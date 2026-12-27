//! The raise runtime: the routine that reports a raise nothing caught, and the
//! one that turns a run-time failure into a pending error a catch clause can
//! take.
//!
//! A pending error lives in three slots the image reserves for it: the text
//! before its message (`E178 လိုင်း N တွင် [name] `), its identity and the
//! message a catch clause binds. Both strings are ordinary descriptors,
//! `{ length: u64, bytes... }`, so writing one is the same `write` the printer
//! uses -- on stderr, and then `exit 1`, exactly what the interpreter does.
//!
//! The identity slot doubles as the "an error is pending" flag every
//! `CheckError` reads, so a run-time panic sets it, clears the prefix (a panic
//! is not a named raise) and leaves the message for `rt_report_error`.

use crate::backend::x86_64::{Code, Data, CC_E, R10, R11, R8, R9, RAX, RBP, RCX};
const CC_LE: u8 = 0xE;

/// The three `.data` slots a pending error lives in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ErrorSlots {
    pub(crate) prefix: u32,
    pub(crate) identity: u32,
    pub(crate) payload: u32,
    pub(crate) stack_count: u32,
    pub(crate) stack_frames: u32,
    pub(crate) stacktrace_enabled: u32,
}

/// Emit `rt_raise_panic` and `rt_report_error`.
pub(crate) fn emit(code: &mut Code, data: &mut Data, slots: ErrorSlots) {
    emit_raise_panic(code, slots);
    emit_report(code, data, slots);
}

/// `rt_raise_panic`: `rax` is the message descriptor and `rcx` the interned
/// identity (`E110`, `E111`), so equal text is the same pointer the catch
/// filter compares against. Nothing is written and nothing exits: the caller's
/// own `CheckError` unwinds the failure to the nearest handler, exactly as a
/// `ပစ်ပါ` raise written at that spot would.
pub(crate) fn emit_raise_panic(code: &mut Code, slots: ErrorSlots) {
    code.label("rt_raise_panic");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.mov_rr(R8, RAX);
    code.mov_data_address(R11, slots.identity);
    code.store_ptr(R11, RCX);
    code.mov_data_address(R11, slots.payload);
    code.store_ptr(R11, R8);
    code.mov_imm32_zero(RAX, 0);
    code.mov_data_address(R11, slots.prefix);
    code.store_ptr(R11, RAX);
    code.leave();
    code.ret();
}

/// `rt_report_error`: print the pending error the way the interpreter prints
/// an uncaught one and exit 1.
fn emit_report(code: &mut Code, data: &mut Data, slots: ErrorSlots) {
    let newline = data.intern("\n");
    code.label("rt_report_error");
    code.push(RBP);
    code.mov_rbp_rsp();
    // A raise fills both slots. A run-time panic (`E036` and the like) has no
    // prefix -- its whole line is the message -- and leaves that slot empty, so
    // an empty slot is skipped rather than dereferenced.
    for slot in [slots.prefix, slots.payload] {
        let skip = format!("report_skip_{slot}");
        code.mov_data_address(RCX, slot);
        code.load_ptr(RAX, RCX);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &skip);
        code.load_ptr(RCX, RAX);
        code.lea_disp8(RAX, RAX, 8);
        code.call("rt_write_err");
        code.label(&skip);
    }
    // Print a brief call stack when slots are available.
    if slots.stack_count != 0 && slots.stack_frames != 0 {
        let in_str = data.intern("  in ");
        let loop_label = format!("stack_trace_loop_{}", slots.stack_count);
        let done_label = format!("stack_trace_done_{}", slots.stack_count);
        let skip_frame = format!("stack_trace_skip_{}", slots.stack_count);
        // Only print when --stacktrace was requested at build time.
        code.mov_data_address(R11, slots.stacktrace_enabled);
        code.load_ptr(RAX, R11);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &done_label);
        code.mov_data_address(R11, slots.stack_count);
        code.load_ptr(RAX, R11);
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &done_label);
        code.add_imm32(RAX, -1);
        code.mov_rr(R10, RAX); // current index
        code.label(&loop_label);
        code.cmp_imm32(R10, -1);
        code.jcc(CC_LE, &done_label);
        // frame addr = frames + index*16
        code.mov_data_address(R8, slots.stack_frames);
        code.mov_rr(R9, R10);
        code.shl_imm(R9, 4);
        code.add_rr(R8, R9);
        code.load_ptr(R9, R8); // name descriptor
        code.test_rr(R9, R9);
        code.jcc(CC_E, &skip_frame);
        // print "  in "
        code.push(R10);
        code.mov_data_address(R9, in_str);
        code.load_ptr(RCX, R9);
        code.lea_disp8(RAX, R9, 8);
        code.call("rt_write_err");
        code.pop(R10);
        // recompute frame addr
        code.mov_data_address(R8, slots.stack_frames);
        code.mov_rr(R9, R10);
        code.shl_imm(R9, 4);
        code.add_rr(R8, R9);
        // print function name
        code.push(R10);
        code.load_ptr(R9, R8);
        code.load_ptr(RCX, R9);
        code.lea_disp8(RAX, R9, 8);
        code.call("rt_write_err");
        code.pop(R10);
        // newline
        code.push(R10);
        code.mov_data_address(RAX, newline + 8);
        code.mov_imm32(RCX, 1);
        code.call("rt_write_err");
        code.pop(R10);
        code.label(&skip_frame);
        code.add_imm32(R10, -1);
        code.jmp(&loop_label);
        code.label(&done_label);
    }
    code.mov_data_address(RAX, newline + 8);
    code.mov_imm32(RCX, 1);
    code.call("rt_write_err");
    code.mov_imm32_zero(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}
