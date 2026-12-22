//! The `အချိန်` library (`time`) in compiled programs.
//!
//! `rt_time_now` answers the interpreter's `time::now()`: whole seconds since
//! the Unix epoch, read from the operating system. `rt_time_wait` is
//! `time::wait(secs, Seconds)`: it sleeps for a non-negative, finite number of
//! seconds and answers nothing, refusing anything else with the interpreter's
//! `E061` sentence.
//!
//! Windows goes through `kernel32.dll` (`GetSystemTimeAsFileTime` and `Sleep`);
//! Linux uses the `clock_gettime` and `nanosleep` syscalls. Both sleep calls
//! take a whole number of their unit, so a sub-millisecond wait rounds down --
//! a compiled program still waits, and never waits on a negative amount.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};
use crate::runtime::print::call_import;
use crate::runtime::Target;

/// Emit the two routines. `sleep` and `now` are the loader-filled import
/// slots on Windows, or `None` where the shims are syscalls (Linux and
/// Darwin, each with its own syscall numbers).
pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    target: Target,
    sleep: Option<u32>,
    now: Option<u32>,
) {
    let identity_e061 = data.intern("E061");
    let e061_pre = data.intern("E061 စောင့်ရန် အချိန်တန်ဖိုး (");
    let e061_suf = data.intern(") သည် မှန်ကန်သော ကိန်းဂဏန်း မဟုတ်ပါ။");

    emit_now(code, target, now);
    emit_wait(code, target, sleep, identity_e061, e061_pre, e061_suf);
    emit_display(code);
}

/// `rt_time_display`: the number the way the interpreter's own `format!`
/// writes it, for the `E061` sentence. The language's float display is the
/// print form, which keeps a `.0` on a whole number; this text drops it, so
/// `-1` reads as `-1` and `2.5` as `2.5`.
fn emit_display(code: &mut Code) {
    code.label("rt_time_display");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.call("rt_str_float");
    code.store(-8, RAX);
    code.load_ptr(RCX, RAX);
    code.store(-16, RCX);
    code.cmp_imm32(RCX, 2);
    code.jcc(CC_B, "td_done");
    code.lea_disp8(RAX, RAX, 8);
    code.mov_rr(RDX, RCX);
    code.sub_imm8(RDX, 2);
    code.load_byte_index(R8, RAX, RDX);
    code.cmp_imm32(R8, b'.' as i32);
    code.jcc(CC_NE, "td_done");
    code.mov_rr(RDX, RCX);
    code.sub_imm8(RDX, 1);
    code.load_byte_index(R8, RAX, RDX);
    code.cmp_imm32(R8, b'0' as i32);
    code.jcc(CC_NE, "td_done");
    code.load(RCX, -16);
    code.sub_imm8(RCX, 2);
    code.store(-24, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.load(RCX, -24);
    code.store_ptr(RAX, RCX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.load(RSI, -8);
    code.add_imm8(RSI, 8);
    code.load(RCX, -24);
    code.rep_movsb();
    code.load(RAX, -32);
    code.leave();
    code.ret();
    code.label("td_done");
    code.load(RAX, -8);
    code.leave();
    code.ret();
}

/// `rt_time_now`: the answer in `rax` is seconds since 1970-01-01T00:00:00Z.
///
/// Windows hands back a `FILETIME` in 100-nanosecond ticks since 1601; the
/// difference between the two epochs is 11644473600 seconds, which is the
/// constant subtracted below before the division into seconds.
fn emit_now(code: &mut Code, target: Target, now: Option<u32>) {
    code.label("rt_time_now");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    match now {
        Some(slot) => {
            // FILETIME at `rbp - 8`; the frame holds the 32-byte shadow space
            // the Windows calling convention wants above `rsp`.
            code.lea_disp8(RCX, RBP, -8);
            call_import(code, slot);
            code.load(RAX, -8);
            code.mov_imm64(RCX, 116_444_736_000_000_000);
            code.sub_rr(RAX, RCX);
            code.mov_imm32(RCX, 10_000_000);
            code.xor_rr(RDX, RDX);
            code.div(RCX);
        }
        None => match target {
            Target::MacX86_64 => {
                // `gettimeofday(&timeval, NULL)`: syscall 116; tv_sec is the
                // first word of the `{ sec, usec }` pair at `rbp - 16`.
                code.lea_disp8(RDI, RBP, -16);
                code.mov_imm32_zero(RSI, 0);
                code.mov_imm64(RAX, 0x200_0074);
                code.syscall();
                code.load(RAX, -16);
            }
            _ => {
                // `clock_gettime(CLOCK_REALTIME = 0, &timespec)`.
                code.mov_imm32_zero(RDI, 0);
                code.lea_disp8(RSI, RBP, -16);
                code.mov_imm32_zero(RAX, 228);
                code.syscall();
                code.load(RAX, -16);
            }
        },
    }
    code.leave();
    code.ret();
}

/// `rt_time_wait`: `rdi` holds the double's bits. A non-finite or negative
/// amount raises `E061` with the interpreter's sentence, the number rendered
/// by the same writer `print` uses.
fn emit_wait(
    code: &mut Code,
    target: Target,
    sleep: Option<u32>,
    identity: u32,
    pre: u32,
    suf: u32,
) {
    code.label("rt_time_wait");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the bits, -16/-24 text work, -32/-24 the timespec pair on Linux.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.movq_xmm_gpr(XMM0, RDI);
    // NaN: `ucomisd` reports it unordered.
    code.ucomisd(XMM0, XMM0);
    code.jcc(CC_P, "tw_error");
    // Negative.
    code.xorpd(XMM1, XMM1);
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_B, "tw_error");
    // Infinity: after a shift left the exponent is all ones and the mantissa
    // is zero, so the bits are at or above `0xFFE0...`.
    code.load(RAX, -8);
    code.shl_imm(RAX, 1);
    code.mov_imm64(RCX, 0xFFE0_0000_0000_0000);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "tw_error");

    match sleep {
        Some(slot) => {
            // `Sleep(milliseconds)`: seconds * 1000, truncated.
            code.mov_imm64(RCX, 0x408F_4000_0000_0000);
            code.movq_xmm_gpr(XMM1, RCX);
            code.mulsd(XMM0, XMM1);
            code.cvttsd2si(RCX, XMM0);
            call_import(code, slot);
        }
        None => {
            // Whole seconds first; the pair at `rbp - 32` is contiguous.
            code.cvttsd2si(RCX, XMM0);
            code.store(-32, RCX);
            code.cvtsi2sd(XMM1, RCX);
            code.subsd(XMM0, XMM1);
            match target {
                Target::MacX86_64 => {
                    // `select(0, NULL, NULL, NULL, &timeval)`: syscall 93; the
                    // remainder becomes microseconds (`1e6`, not nanoseconds).
                    code.mov_imm64(RCX, 0x412E_8480_0000_0000);
                    code.movq_xmm_gpr(XMM1, RCX);
                    code.mulsd(XMM0, XMM1);
                    code.cvttsd2si(RCX, XMM0);
                    code.store(-24, RCX);
                    code.xor_rr(RDI, RDI);
                    code.xor_rr(RSI, RSI);
                    code.xor_rr(RDX, RDX);
                    code.xor_rr(R10, R10);
                    code.lea_disp8(R8, RBP, -32);
                    code.mov_imm64(RAX, 0x200_005D);
                    code.syscall();
                }
                _ => {
                    // `nanosleep(&timespec)`: whole seconds and the rest in
                    // nanoseconds; `rbp - 32` is the `{ sec, nsec }` pair.
                    code.mov_imm64(RCX, 0x41CD_CD65_0000_0000);
                    code.movq_xmm_gpr(XMM1, RCX);
                    code.mulsd(XMM0, XMM1);
                    code.cvttsd2si(RCX, XMM0);
                    code.store(-24, RCX);
                    code.lea_disp8(RDI, RBP, -32);
                    code.mov_imm32_zero(RSI, 0);
                    code.mov_imm32_zero(RAX, 35);
                    code.syscall();
                }
            }
        }
    }
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();

    code.label("tw_error");
    // The sentence: prefix, the number, suffix.
    code.load(RAX, -8);
    code.call("rt_time_display");
    code.store(-16, RAX);
    code.mov_data_address(RAX, pre);
    code.load(RCX, -16);
    code.call("rt_concat_str");
    code.store(-16, RAX);
    code.load(RAX, -16);
    code.mov_data_address(RCX, suf);
    code.call("rt_concat_str");
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}
