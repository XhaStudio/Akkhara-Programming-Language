//! `rt_str_int` and `rt_str_bool`: a value's display text as a fresh string
//! descriptor, for `str(x)` and for a `{x}` placeholder.
//!
//! An int is written in decimal into a stack buffer and then copied into the
//! collection arena as `{ length: u64, bytes... }`; a bool answers one of the
//! two interned descriptors the printer already uses, so `str(true)` and
//! `print(true)` cannot disagree. `rt_str_float` lives in `float.rs`, where the
//! formatter is: it renders into the same buffer a `print` would write and
//! copies it into a string instead.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};

pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let yes = data.intern("True");
    let no = data.intern("False");

    code.label("rt_str_bool");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "str_bool_false");
    code.mov_data_address(RAX, yes);
    code.ret();
    code.label("str_bool_false");
    code.mov_data_address(RAX, no);
    code.ret();

    // The digits are built backwards from `rbp - 31`, just as the int printer
    // does; slots at -8, -16 and -24 sit above them.
    code.label("rt_str_int");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    code.lea_disp8(RSI, RBP, -31);
    code.mov_rr(R10, RAX);
    code.mov_imm32_zero(R11, 0);
    code.test_rr(R10, R10);
    code.jcc(CC_NS, "str_int_abs");
    code.neg(R10);
    code.mov_imm32_zero(R11, 1);
    code.label("str_int_abs");
    code.mov_rr(RAX, R10);
    code.mov_imm32(RCX, 10);
    code.label("str_int_loop");
    code.xor_rr(RDX, RDX);
    code.div(RCX);
    code.add_imm8(RDX, b'0' as i8);
    code.store_byte(RSI, RDX);
    code.dec(RSI);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "str_int_loop");
    code.test_rr(R11, R11);
    code.jcc(CC_E, "str_int_digits");
    code.store_byte_imm(RSI, b'-');
    code.dec(RSI);
    code.label("str_int_digits");
    // `rsi` is one byte before the first one, so the text starts at `rsi + 1`
    // and its length is `rbp - 30 - start`.
    code.lea_disp8(RAX, RSI, 1);
    code.store(-16, RAX);
    code.mov_rr(RCX, RBP);
    code.sub_rr(RCX, RAX);
    code.sub_imm8(RCX, 30);
    code.store(-8, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.load(RSI, -16);
    code.rep_movsb();
    code.load(RAX, -24);
    code.leave();
    code.ret();

    emit_is_num_text(code);
}

/// Jump to `ok` when the byte at `ptr + pos` is `lower` in either case,
/// else to `fail`. `lower` is a lower-case ASCII letter.
fn ci_letter(code: &mut Code, ptr: u8, pos: u8, lower: u8, ok: &str, fail: &str) {
    code.load_byte_index(RDX, ptr, pos);
    code.cmp_imm32(RDX, lower as i32);
    code.jcc(CC_E, ok);
    code.cmp_imm32(RDX, (lower - 32) as i32);
    code.jcc(CC_NE, fail);
    code.jmp(ok);
}

/// `rt_is_num_text`: `rax` a text descriptor; `rax` is 1 when the trimmed
/// text reads as a number the way the value model tests it
/// (`trim().parse::<i64>()` or `parse::<f64>()`): an optional sign, digits
/// with an optional fraction, an optional `e`/`E` exponent with its own
/// sign, or `inf`, `infinity` or `nan` in any case; otherwise 0.
fn emit_is_num_text(code: &mut Code) {
    code.label("rt_is_num_text");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(24);
    code.call("rt_trim_str");
    code.load_ptr(RCX, RAX);
    code.store(-8, RCX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "nt_fail");
    code.lea_disp8(R8, RAX, 8);
    code.store(-16, R8);
    code.mov_imm32_zero(RCX, 0);

    // An optional sign comes first.
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'+' as i32);
    code.jcc(CC_E, "nt_sign");
    code.cmp_imm32(RDX, b'-' as i32);
    code.jcc(CC_NE, "nt_body");
    code.label("nt_sign");
    code.inc(RCX);
    code.label("nt_body");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_fail");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'i' as i32);
    code.jcc(CC_E, "nt_inf");
    code.cmp_imm32(RDX, b'I' as i32);
    code.jcc(CC_E, "nt_inf");
    code.cmp_imm32(RDX, b'n' as i32);
    code.jcc(CC_E, "nt_nan");
    code.cmp_imm32(RDX, b'N' as i32);
    code.jcc(CC_E, "nt_nan");
    code.jmp("nt_mantissa");

    // `inf` and the longer `infinity`.
    code.label("nt_inf");
    code.mov_rr(RAX, RCX);
    code.add_imm8(RAX, 3);
    code.load(RDX, -8);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_A, "nt_fail");
    code.mov_rr(RSI, RCX);
    code.inc(RSI);
    code.load(R8, -16);
    ci_letter(code, R8, RSI, b'n', "nt_inf_n", "nt_fail");
    code.label("nt_inf_n");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b'f', "nt_inf_f", "nt_fail");
    code.label("nt_inf_f");
    code.inc(RSI);
    code.load(RDX, -8);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_E, "nt_ok");
    code.mov_rr(RAX, RSI);
    code.add_imm8(RAX, 5);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_NE, "nt_fail");
    ci_letter(code, R8, RSI, b'i', "nt_inf_i", "nt_fail");
    code.label("nt_inf_i");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b'n', "nt_inf_n2", "nt_fail");
    code.label("nt_inf_n2");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b'i', "nt_inf_i2", "nt_fail");
    code.label("nt_inf_i2");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b't', "nt_inf_t", "nt_fail");
    code.label("nt_inf_t");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b'y', "nt_ok", "nt_fail");

    // `nan`.
    code.label("nt_nan");
    code.mov_rr(RSI, RCX);
    code.inc(RSI);
    code.load(R8, -16);
    ci_letter(code, R8, RSI, b'a', "nt_nan_a", "nt_fail");
    code.label("nt_nan_a");
    code.inc(RSI);
    ci_letter(code, R8, RSI, b'n', "nt_nan_n", "nt_fail");
    code.label("nt_nan_n");
    code.inc(RSI);
    code.load(RDX, -8);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_E, "nt_ok");
    code.jmp("nt_fail");

    // Digits with an optional fraction, then an optional exponent.
    code.label("nt_mantissa");
    code.mov_imm32_zero(R10, 0);
    code.label("nt_int_loop");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_after_int");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'0' as i32);
    code.jcc(CC_B, "nt_after_int");
    code.cmp_imm32(RDX, b'9' as i32);
    code.jcc(CC_A, "nt_after_int");
    code.inc(RCX);
    code.inc(R10);
    code.jmp("nt_int_loop");
    code.label("nt_after_int");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_digits_done");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'.' as i32);
    code.jcc(CC_NE, "nt_digits_done");
    code.inc(RCX);
    code.label("nt_frac_loop");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_digits_done");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'0' as i32);
    code.jcc(CC_B, "nt_digits_done");
    code.cmp_imm32(RDX, b'9' as i32);
    code.jcc(CC_A, "nt_digits_done");
    code.inc(RCX);
    code.inc(R10);
    code.jmp("nt_frac_loop");
    code.label("nt_digits_done");
    code.test_rr(R10, R10);
    code.jcc(CC_E, "nt_fail");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_ok");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'e' as i32);
    code.jcc(CC_E, "nt_exp");
    code.cmp_imm32(RDX, b'E' as i32);
    code.jcc(CC_NE, "nt_fail");
    code.label("nt_exp");
    code.inc(RCX);
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_fail");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'+' as i32);
    code.jcc(CC_E, "nt_exp_sign");
    code.cmp_imm32(RDX, b'-' as i32);
    code.jcc(CC_NE, "nt_exp_loop_start");
    code.label("nt_exp_sign");
    code.inc(RCX);
    code.label("nt_exp_loop_start");
    code.mov_imm32_zero(R11, 0);
    code.label("nt_exp_loop");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "nt_exp_done");
    code.load(R8, -16);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'0' as i32);
    code.jcc(CC_B, "nt_exp_done");
    code.cmp_imm32(RDX, b'9' as i32);
    code.jcc(CC_A, "nt_exp_done");
    code.inc(RCX);
    code.inc(R11);
    code.jmp("nt_exp_loop");
    code.label("nt_exp_done");
    code.test_rr(R11, R11);
    code.jcc(CC_E, "nt_fail");
    code.load(RDX, -8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_NE, "nt_fail");

    code.label("nt_ok");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("nt_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}
