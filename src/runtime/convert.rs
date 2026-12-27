//! Runtime conversion builtins: `int`, `float`, `bool` and `ကိန်း`.
//!
//! Each entry takes the value's runtime tag in `rdi`, its word in `rsi` and
//! the call's source line in `rdx`. The rules match the value model's
//! `convert_value` (and therefore the interpreter): a failed conversion raises
//! the canonical `E055` sentence, catchable like any other panic.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};
use crate::runtime::convert_table::POW10_ENTRIES;
use crate::runtime::value::{TAG_BOOL, TAG_FALSE, TAG_FLOAT, TAG_INT, TAG_STR, TAG_TRUE};

pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let true_word = data.intern("True");
    let false_word = data.intern("False");
    let my_true = data.intern("မှန်");
    let my_false = data.intern("မှား");
    let target_num = data.intern("ကိန်း");
    let target_int = data.intern("ကိန်းပြည့်");
    let target_float = data.intern("ဒဿမကိန်း");
    let target_bool = data.intern("မှန်/မှား");
    let e055_prefix = data.intern("E055 လိုင်း ");
    let e055_mid = data.intern(" တွင် ");
    let e055_after = data.intern(" ကို ");
    let e055_suffix = data.intern(" အဖြစ် ပြောင်းလဲ၍ မရပါ။");
    let e055_identity = data.intern("E055");

    let mut pow10 = Vec::with_capacity(POW10_ENTRIES.len() * 32);
    for (hi, lo, bexp) in POW10_ENTRIES {
        pow10.extend_from_slice(&hi.to_le_bytes());
        pow10.extend_from_slice(&lo.to_le_bytes());
        pow10.extend_from_slice(&(*bexp as u64).to_le_bytes());
        pow10.extend_from_slice(&0u64.to_le_bytes());
    }
    let pow10_table = data.blob(&pow10);

    emit_parse_int(code);
    emit_parse_float(code, pow10_table);
    emit_parse_bool_text(code, true_word, false_word, my_true, my_false);
    emit_error(code, e055_identity, e055_prefix, e055_mid, e055_after, e055_suffix);
    emit_conv_int(code, target_int);
    emit_conv_float(code, target_float);
    emit_conv_bool(code, target_bool);
    emit_conv_num(code, target_num);
}

/// `rt_parse_int`: `rdi` a text descriptor; `rax` the `i64` value and `rdx`
/// 1 on success, or zero with `rdx` 0 when the trimmed text is not an int.
fn emit_parse_int(code: &mut Code) {
    code.label("rt_parse_int");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 trimmed descriptor, -16 byte count, -24 bytes pointer, -32 index,
    // -40 negative flag, -48 first digit index.
    code.sub_rsp(64);
    code.mov_rr(RAX, RDI);
    code.call("rt_trim_str");
    code.store(-8, RAX);
    code.load_ptr(RCX, RAX);
    code.store(-16, RCX);
    code.lea_disp8(R8, RAX, 8);
    code.store(-24, R8);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "cvpi_fail");
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-40, RCX);
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'-' as i32);
    code.jcc(CC_E, "cvpi_negative");
    code.cmp_imm32(RDX, b'+' as i32);
    code.jcc(CC_NE, "cvpi_after_sign");
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.jmp("cvpi_after_sign");
    code.label("cvpi_negative");
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.store(-40, RCX);
    code.label("cvpi_after_sign");
    code.load(RCX, -32);
    code.store(-48, RCX);
    code.load(R8, -24);
    code.load(R9, -16);
    code.mov_rr(R10, RCX);
    code.mov_imm32_zero(R11, 0);
    // The magnitude limit is i64::MAX, or i64::MIN's magnitude when negative;
    // both share quotient 922337203685477580, with remainder 7 or 8.
    code.mov_imm64(RDX, 922_337_203_685_477_580);
    code.mov_imm32(RSI, 7);
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvpi_limit");
    code.mov_imm32(RSI, 8);
    code.label("cvpi_limit");
    code.mov_imm32(RDI, 10);
    code.label("cvpi_loop");
    code.cmp_rr(R10, R9);
    code.jcc(CC_AE, "cvpi_done");
    code.load_byte_index(RAX, R8, R10);
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "cvpi_fail");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "cvpi_fail");
    code.add_imm32(RAX, -(b'0' as i32));
    code.cmp_rr(R11, RDX);
    code.jcc(CC_A, "cvpi_fail");
    code.cmp_rr(R11, RDX);
    code.jcc(CC_NE, "cvpi_mul");
    code.cmp_rr(RAX, RSI);
    code.jcc(CC_A, "cvpi_fail");
    code.label("cvpi_mul");
    code.imul_rr(R11, RDI);
    code.add_rr(R11, RAX);
    code.inc(R10);
    code.jmp("cvpi_loop");
    code.label("cvpi_done");
    code.load(RCX, -48);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_BE, "cvpi_fail");
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvpi_positive");
    code.neg(R11);
    code.label("cvpi_positive");
    code.mov_rr(RAX, R11);
    code.mov_imm32(RDX, 1);
    code.leave();
    code.ret();
    code.label("cvpi_fail");
    code.mov_imm32_zero(RAX, 0);
    code.mov_imm32_zero(RDX, 0);
    code.leave();
    code.ret();
}

/// `rt_parse_float`: `rdi` a text descriptor; `rax` the `f64` bits and `rdx`
/// 1 on success, or zero with `rdx` 0 when the text is not a float. The
/// accepted grammar is `rt_is_num_text`'s (sign, digits/fraction, exponent,
/// `inf`/`infinity`/`nan` in any case). The finite value is computed in x87
/// 64-bit precision from the first 18 significant digits and a generated
/// double-double power-of-ten table, then rounded once to a double, matching
/// Rust's `str::parse::<f64>()` for ordinary and boundary decimals.
fn emit_parse_float(code: &mut Code, table: u32) {
    code.label("rt_parse_float");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 original descriptor, -16 trimmed descriptor, -24 byte count,
    // -32 bytes pointer, -40 index, -48 negative flag, -56 mantissa,
    // -64 decimal exponent, -72 seen-nonzero, -80 after-dot,
    // -88 significant digits kept, -96 exponent magnitude,
    // -104 exponent negative.
    // rsp+0 new x87 control word, rsp+8 saved control word, rsp+16 result,
    // rsp+24 a scratch word for x87 memory operands.
    code.sub_rsp(192);
    code.store(-8, RDI);
    code.mov_rr(RAX, RDI);
    code.call("rt_is_num_text");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvpf_fail");
    code.load(RAX, -8);
    code.call("rt_trim_str");
    code.store(-16, RAX);
    code.load_ptr(RCX, RAX);
    code.store(-24, RCX);
    code.lea_disp8(R8, RAX, 8);
    code.store(-32, R8);
    code.mov_imm32_zero(RCX, 0);
    for slot in [-40, -48, -56, -64, -72, -80, -88, -96, -104] {
        code.store(slot, RCX);
    }
    // Optional sign.
    code.load_byte_index(RDX, R8, RCX);
    code.cmp_imm32(RDX, b'-' as i32);
    code.jcc(CC_E, "cvpf_negative");
    code.cmp_imm32(RDX, b'+' as i32);
    code.jcc(CC_NE, "cvpf_after_sign");
    code.mov_imm32(RCX, 1);
    code.store(-40, RCX);
    code.jmp("cvpf_after_sign");
    code.label("cvpf_negative");
    code.mov_imm32(RCX, 1);
    code.store(-40, RCX);
    code.store(-48, RCX);
    code.label("cvpf_after_sign");
    code.load(R10, -40);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_AE, "cvpf_fail");
    code.load(R8, -32);
    code.load_byte_index(RCX, R8, R10);
    code.cmp_imm32(RCX, b'i' as i32);
    code.jcc(CC_E, "cvpf_inf");
    code.cmp_imm32(RCX, b'I' as i32);
    code.jcc(CC_E, "cvpf_inf");
    code.cmp_imm32(RCX, b'n' as i32);
    code.jcc(CC_E, "cvpf_nan");
    code.cmp_imm32(RCX, b'N' as i32);
    code.jcc(CC_E, "cvpf_nan");

    // Mantissa digits: keep up to 18 significant digits in the u64 mantissa
    // and fold every other position into the decimal exponent.
    code.label("cvpf_mantissa");
    code.load(R10, -40);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_AE, "cvpf_build");
    code.load(R8, -32);
    code.load_byte_index(RCX, R8, R10);
    code.cmp_imm32(RCX, b'e' as i32);
    code.jcc(CC_E, "cvpf_exponent");
    code.cmp_imm32(RCX, b'E' as i32);
    code.jcc(CC_E, "cvpf_exponent");
    code.cmp_imm32(RCX, b'.' as i32);
    code.jcc(CC_E, "cvpf_dot");
    code.add_imm32(RCX, -(b'0' as i32));
    code.load(RAX, -72);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "cvpf_significant");
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "cvpf_first_significant");
    // A leading zero: after the dot it still moves the decimal exponent.
    code.load(RAX, -80);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvpf_digit_done");
    code.load(RAX, -64);
    code.dec(RAX);
    code.store(-64, RAX);
    code.jmp("cvpf_digit_done");
    code.label("cvpf_first_significant");
    code.mov_imm32(RAX, 1);
    code.store(-72, RAX);
    code.label("cvpf_significant");
    code.load(RAX, -88);
    code.cmp_imm32(RAX, 18);
    code.jcc(CC_AE, "cvpf_extra_digit");
    code.load(R9, -56);
    code.mov_imm32(RDI, 10);
    code.imul_rr(R9, RDI);
    code.add_rr(R9, RCX);
    code.store(-56, R9);
    code.inc(RAX);
    code.store(-88, RAX);
    code.load(R9, -80);
    code.test_rr(R9, R9);
    code.jcc(CC_E, "cvpf_digit_done");
    code.load(R9, -64);
    code.dec(R9);
    code.store(-64, R9);
    code.jmp("cvpf_digit_done");
    code.label("cvpf_extra_digit");
    // A dropped digit after the dot changes neither the kept mantissa nor
    // the scale relative to it; a dropped digit before the dot shifts it up.
    code.load(R9, -80);
    code.test_rr(R9, R9);
    code.jcc(CC_NE, "cvpf_digit_done");
    code.load(R9, -64);
    code.inc(R9);
    code.store(-64, R9);
    code.label("cvpf_digit_done");
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("cvpf_mantissa");
    code.label("cvpf_dot");
    code.mov_imm32(RCX, 1);
    code.store(-80, RCX);
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("cvpf_mantissa");

    // Optional exponent: e/E, optional sign, at least one digit.
    code.label("cvpf_exponent");
    code.inc(R10);
    code.store(-40, R10);
    code.load(R8, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_AE, "cvpf_exp_digits");
    code.load_byte_index(RCX, R8, R10);
    code.cmp_imm32(RCX, b'+' as i32);
    code.jcc(CC_E, "cvpf_exp_sign_skip");
    code.cmp_imm32(RCX, b'-' as i32);
    code.jcc(CC_NE, "cvpf_exp_digits");
    code.mov_imm32(RCX, 1);
    code.store(-104, RCX);
    code.label("cvpf_exp_sign_skip");
    code.inc(R10);
    code.store(-40, R10);
    code.label("cvpf_exp_digits");
    code.mov_imm32_zero(R9, 0);
    code.label("cvpf_exp_loop");
    code.load(R10, -40);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_AE, "cvpf_exp_done");
    code.load(R8, -32);
    code.load_byte_index(RCX, R8, R10);
    code.add_imm32(RCX, -(b'0' as i32));
    code.mov_imm32(RDI, 10);
    code.imul_rr(R9, RDI);
    code.add_rr(R9, RCX);
    code.cmp_imm32(R9, 10000);
    code.jcc(CC_LE, "cvpf_exp_store");
    code.mov_imm32(R9, 10000);
    code.label("cvpf_exp_store");
    code.store(-96, R9);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("cvpf_exp_loop");
    code.label("cvpf_exp_done");
    code.load(RAX, -64);
    code.load(RCX, -96);
    code.load(RDX, -104);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvpf_exp_add");
    code.sub_rr(RAX, RCX);
    code.jmp("cvpf_exp_store_e10");
    code.label("cvpf_exp_add");
    code.add_rr(RAX, RCX);
    code.label("cvpf_exp_store_e10");
    code.store(-64, RAX);

    // Build the double from mantissa and decimal exponent.
    code.label("cvpf_build");
    code.load(RAX, -56);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvpf_zero");
    code.load(RAX, -64);
    code.cmp_imm32(RAX, 350);
    code.jcc(CC_G, "cvpf_inf");
    code.cmp_imm32(RAX, -350);
    code.jcc(CC_L, "cvpf_zero");
    code.add_imm32(RAX, 350);
    code.shl_imm(RAX, 5);
    code.mov_data_address(RDI, table);
    code.add_rr(RDI, RAX);
    code.load_ptr_disp32(R9, RDI, 0);
    code.load_ptr_disp32(R10, RDI, 8);
    code.load_ptr_disp32(R11, RDI, 16);

    // Switch x87 to 64-bit precision and round-to-nearest, then compute
    // mantissa * (hi + lo) * 2^bexp and round once to a double.
    code.fnstcw_rsp(8);
    code.load_rsp(RAX, 8);
    code.and_imm32(RAX, -0x0F01);
    code.mov_imm32(RCX, 0x0300);
    code.or_rr(RAX, RCX);
    code.store_rsp(0, RAX);
    code.fldcw_rsp(0);
    code.load(RAX, -56);
    code.store_rsp(24, RAX);
    code.fild_rsp(24);
    code.store_rsp(24, R9);
    code.fld_rsp(24);
    code.store_rsp(24, R10);
    code.fld_rsp(24);
    code.faddp_st1();
    code.fmulp_st1();
    code.store_rsp(24, R11);
    code.fild_rsp(24);
    code.fxch_st1();
    code.fscale();
    code.fstp_rsp(16);
    // Discard the exponent left in ST(0) after FSCALE.
    code.fstp_st0();
    code.load_rsp(RAX, 16);
    code.fldcw_rsp(8);
    code.jmp("cvpf_apply_sign");

    code.label("cvpf_inf");
    code.mov_imm64(RAX, 0x7FF0_0000_0000_0000);
    code.jmp("cvpf_apply_sign");
    code.label("cvpf_nan");
    code.mov_imm64(RAX, 0x7FF8_0000_0000_0000);
    code.jmp("cvpf_apply_sign");
    code.label("cvpf_zero");
    code.mov_imm32_zero(RAX, 0);
    code.label("cvpf_apply_sign");
    code.load(RCX, -48);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "cvpf_positive");
    code.mov_imm64(RDX, 0x8000_0000_0000_0000);
    code.xor_rr(RAX, RDX);
    code.label("cvpf_positive");
    code.mov_imm32(RDX, 1);
    code.leave();
    code.ret();

    code.label("cvpf_fail");
    code.mov_imm32_zero(RAX, 0);
    code.mov_imm32_zero(RDX, 0);
    code.leave();
    code.ret();
}

/// `rt_parse_bool_text`: `rdi` a text descriptor; `rax` 0 or 1 and `rdx` 1
/// when the exact text is `True`/`မှန်` or `False`/`မှား`, else `rdx` 0.
/// The text is not trimmed, matching the value model's spelling rule.
fn emit_parse_bool_text(
    code: &mut Code,
    true_word: u32,
    false_word: u32,
    my_true: u32,
    my_false: u32,
) {
    code.label("rt_parse_bool_text");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(16);
    code.store(-8, RDI);
    let choices = [(true_word, 1), (my_true, 1), (false_word, 0), (my_false, 0)];
    for (index, (word, value)) in choices.iter().enumerate() {
        let next = if index + 1 == choices.len() {
            "cvpb_miss".to_string()
        } else {
            format!("cvpb_next_{}", index)
        };
        code.load(RAX, -8);
        code.mov_data_address(RCX, *word);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, &next);
        if *value == 1 {
            code.mov_imm32(RAX, 1);
        } else {
            code.mov_imm32_zero(RAX, 0);
        }
        code.mov_imm32(RDX, 1);
        code.leave();
        code.ret();
        if index + 1 != choices.len() {
            code.label(&next);
        }
    }
    code.label("cvpb_miss");
    code.mov_imm32_zero(RAX, 0);
    code.mov_imm32_zero(RDX, 0);
    code.leave();
    code.ret();
}

/// `rt_conv_err`: `rdi` value tag, `rsi` word, `rdx` line, `rcx` target-name
/// descriptor; builds the value model's `E055` sentence, raises it and
/// answers zero.
fn emit_error(
    code: &mut Code,
    identity: u32,
    prefix: u32,
    mid: u32,
    after: u32,
    suffix: u32,
) {
    code.label("rt_conv_err");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 tag, -16 word, -24 line, -32 target descriptor; the builder is at
    // -96 (capacity), -88 (length), -80 (bytes).
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.lea_disp32(RDI, RBP, -96);
    code.call("rt_sb_init");
    code.lea_disp32(RDI, RBP, -96);
    code.mov_data_address(RSI, prefix);
    code.call("rt_sb_append");
    code.load(RAX, -24);
    code.call("rt_str_int");
    code.mov_rr(RSI, RAX);
    code.lea_disp32(RDI, RBP, -96);
    code.call("rt_sb_append");
    code.lea_disp32(RDI, RBP, -96);
    code.mov_data_address(RSI, mid);
    code.call("rt_sb_append");
    code.load(R11, -8);
    code.load(RAX, -16);
    code.lea_disp32(RDI, RBP, -96);
    code.mov_imm32(RSI, 1);
    code.call("rt_join_repr");
    code.lea_disp32(RDI, RBP, -96);
    code.mov_data_address(RSI, after);
    code.call("rt_sb_append");
    code.load(RSI, -32);
    code.lea_disp32(RDI, RBP, -96);
    code.call("rt_sb_append");
    code.lea_disp32(RDI, RBP, -96);
    code.mov_data_address(RSI, suffix);
    code.call("rt_sb_append");
    code.lea_disp32(RDI, RBP, -96);
    code.call("rt_sb_finish");
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_conv_int`: `rdi` tag, `rsi` word, `rdx` line; the converted int in
/// `rax`, or `E055` pending.
fn emit_conv_int(code: &mut Code, target: u32) {
    code.label("rt_conv_int");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.cmp_imm32(RDI, TAG_INT as i32);
    code.jcc(CC_E, "cvci_int");
    code.cmp_imm32(RDI, TAG_FLOAT as i32);
    code.jcc(CC_E, "cvci_float");
    code.cmp_imm32(RDI, TAG_BOOL as i32);
    code.jcc(CC_E, "cvci_bool");
    code.cmp_imm32(RDI, TAG_TRUE as i32);
    code.jcc(CC_E, "cvci_true");
    code.cmp_imm32(RDI, TAG_FALSE as i32);
    code.jcc(CC_E, "cvci_false");
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "cvci_str");
    code.jmp("cvci_fail");
    code.label("cvci_int");
    code.mov_rr(RAX, RSI);
    code.leave();
    code.ret();
    code.label("cvci_true");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("cvci_false");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("cvci_bool");
    code.mov_rr(RAX, RSI);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvci_bool_no");
    code.mov_imm32(RAX, 1);
    code.jmp("cvci_bool_done");
    code.label("cvci_bool_no");
    code.mov_imm32_zero(RAX, 0);
    code.label("cvci_bool_done");
    code.leave();
    code.ret();
    code.label("cvci_float");
    code.movq_xmm_gpr(XMM0, RSI);
    code.ucomisd(XMM0, XMM0);
    code.jcc(CC_P, "cvci_float_nan");
    code.mov_imm64(RCX, 0x43E0_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RCX);
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_AE, "cvci_float_big");
    code.mov_imm64(RCX, 0xC3E0_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RCX);
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_B, "cvci_float_small");
    code.cvttsd2si(RAX, XMM0);
    code.leave();
    code.ret();
    code.label("cvci_float_nan");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("cvci_float_big");
    code.mov_imm64(RAX, i64::MAX as u64);
    code.leave();
    code.ret();
    code.label("cvci_float_small");
    code.mov_imm64(RAX, i64::MIN as u64);
    code.leave();
    code.ret();
    code.label("cvci_str");
    code.mov_rr(RDI, RSI);
    code.call("rt_parse_int");
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvci_fail");
    code.leave();
    code.ret();
    code.label("cvci_fail");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_data_address(RCX, target);
    code.call("rt_conv_err");
    code.leave();
    code.ret();
}

/// `rt_conv_float`: `rdi` tag, `rsi` word, `rdx` line; the converted `f64`
/// bits in `rax`, or `E055` pending.
fn emit_conv_float(code: &mut Code, target: u32) {
    code.label("rt_conv_float");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.cmp_imm32(RDI, TAG_FLOAT as i32);
    code.jcc(CC_E, "cvcf_float");
    code.cmp_imm32(RDI, TAG_INT as i32);
    code.jcc(CC_E, "cvcf_int");
    code.cmp_imm32(RDI, TAG_BOOL as i32);
    code.jcc(CC_E, "cvcf_bool");
    code.cmp_imm32(RDI, TAG_TRUE as i32);
    code.jcc(CC_E, "cvcf_one");
    code.cmp_imm32(RDI, TAG_FALSE as i32);
    code.jcc(CC_E, "cvcf_zero");
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "cvcf_str");
    code.jmp("cvcf_fail");
    code.label("cvcf_float");
    code.mov_rr(RAX, RSI);
    code.leave();
    code.ret();
    code.label("cvcf_int");
    code.cvtsi2sd(XMM0, RSI);
    code.movq_gpr_xmm(RAX, XMM0);
    code.leave();
    code.ret();
    code.label("cvcf_bool");
    code.test_rr(RSI, RSI);
    code.jcc(CC_E, "cvcf_zero");
    code.jmp("cvcf_one");
    code.label("cvcf_one");
    code.mov_imm64(RAX, 0x3FF0_0000_0000_0000);
    code.leave();
    code.ret();
    code.label("cvcf_zero");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("cvcf_str");
    code.mov_rr(RDI, RSI);
    code.call("rt_parse_float");
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvcf_fail");
    code.leave();
    code.ret();
    code.label("cvcf_fail");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_data_address(RCX, target);
    code.call("rt_conv_err");
    code.leave();
    code.ret();
}

/// `rt_conv_bool`: `rdi` tag, `rsi` word, `rdx` line; the boolean 0/1 in
/// `rax`, or `E055` pending.
fn emit_conv_bool(code: &mut Code, target: u32) {
    code.label("rt_conv_bool");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.cmp_imm32(RDI, TAG_BOOL as i32);
    code.jcc(CC_E, "cvcb_bool");
    code.cmp_imm32(RDI, TAG_TRUE as i32);
    code.jcc(CC_E, "cvcb_true");
    code.cmp_imm32(RDI, TAG_FALSE as i32);
    code.jcc(CC_E, "cvcb_false");
    code.cmp_imm32(RDI, TAG_INT as i32);
    code.jcc(CC_E, "cvcb_int");
    code.cmp_imm32(RDI, TAG_FLOAT as i32);
    code.jcc(CC_E, "cvcb_float");
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "cvcb_str");
    code.jmp("cvcb_fail");
    code.label("cvcb_true");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("cvcb_false");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("cvcb_bool");
    code.mov_rr(RAX, RSI);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvcb_false");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("cvcb_int");
    code.mov_rr(RAX, RSI);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvcb_false");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("cvcb_float");
    code.mov_rr(RAX, RSI);
    code.shl_imm(RAX, 1);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "cvcb_false");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("cvcb_str");
    code.mov_rr(RDI, RSI);
    code.call("rt_parse_bool_text");
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvcb_fail");
    code.leave();
    code.ret();
    code.label("cvcb_fail");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_data_address(RCX, target);
    code.call("rt_conv_err");
    code.leave();
    code.ret();
}

/// `rt_conv_num`: `rdi` tag, `rsi` word, `rdx` line; a `{ tag, word }` pair
/// for an int, float or numeric text in `rax`, or `E055` pending.
fn emit_conv_num(code: &mut Code, target: u32) {
    code.label("rt_conv_num");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.cmp_imm32(RDI, TAG_INT as i32);
    code.jcc(CC_E, "cvcn_int");
    code.cmp_imm32(RDI, TAG_FLOAT as i32);
    code.jcc(CC_E, "cvcn_float");
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "cvcn_str");
    code.jmp("cvcn_fail");
    code.label("cvcn_int");
    code.mov_rr(RAX, RSI);
    code.mov_rr(R11, RAX);
    code.mov_imm32(RDI, TAG_INT as i32);
    code.mov_rr(RAX, R11);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("cvcn_float");
    code.mov_rr(RAX, RSI);
    code.mov_rr(R11, RAX);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.mov_rr(RAX, R11);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("cvcn_str");
    code.mov_rr(RDI, RSI);
    code.call("rt_parse_int");
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvcn_str_float");
    code.store(-32, RAX);
    code.load(R11, -32);
    code.mov_imm32(RDI, TAG_INT as i32);
    code.mov_rr(RAX, R11);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("cvcn_str_float");
    code.load(RDI, -16);
    code.call("rt_parse_float");
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "cvcn_fail");
    code.store(-32, RAX);
    code.load(R11, -32);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.mov_rr(RAX, R11);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("cvcn_fail");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_data_address(RCX, target);
    code.call("rt_conv_err");
    code.leave();
    code.ret();
}
