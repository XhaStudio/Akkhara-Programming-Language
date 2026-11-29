//! The `random` library (`ကျပန်း`) in compiled programs.
//!
//! `rt_random_next` is a xorshift64* generator whose state lives in one data
//! slot and is seeded from `rdtsc` the first time it is asked, so a program
//! gets a different sequence every run without a system call, a file or a
//! clock the runtime does not have. `rt_random_int` answers the interpreter's
//! `random_int(min, max)` -- an int in `[min, max)`, refusing an empty range
//! with its `E064` -- `rt_random_float` is `random_float(min, max)`: a double
//! in `[min, max)`, refusing an empty range with its `E065` -- and
//! `rt_random_value` picks one element of a collection descriptor, refusing an
//! empty one with its `E091`.
//!
//! Every failure is a *raise*: the identity slot holds the code and the
//! payload the interpreter's sentence, so `E064 ကို ဖမ်းပါ။` catches one and an
//! uncaught one prints the sentence and exits 1, exactly as a raise written at
//! that spot would. The sentence is built at run time from four interned
//! pieces, because the interpreter puts the two range ends in it.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};

/// Emit the generator and the three library functions.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    // The generator's state, zero until the first call seeds it.
    let state = data.reserve_slot();
    let identity_e064 = data.intern("E064");
    let identity_e091 = data.intern("E091");
    // The interpreter's own sentence, split around the two range ends it puts
    // between the pieces.
    let e064_pre = data.intern("E064 ကျပန်းကိန်း အပိုင်းအခြားမှားနေပါသည်။ အစ (");
    let e064_mid = data.intern(") သည် အဆုံး (");
    let e064_suf = data.intern(") ထက် ငယ်ရပါမည်။");
    let e091 = data.intern("E091 \"တန်ဖိုး\" function အတွက် အချက်အလက် ရှိသင့်သော list/tuple/set/str မှ ရွေးထုတ်ရန် ကြိုးစားသဖြင့် ဗလာ (empty) ဖြစ်နေပါသည်။");
    // `ဒဿမ`'s sentence is the int one with its own code, because the
    // interpreter's `random_float` raises `E065` with the same wording.
    let identity_e065 = data.intern("E065");
    let e065_pre = data.intern("E065 ကျပန်းကိန်း အပိုင်းအခြားမှားနေပါသည်။ အစ (");
    let e065_mid = data.intern(") သည် အဆုံး (");
    let e065_suf = data.intern(") ထက် ငယ်ရပါမည်။");

    emit_next(code, state);
    emit_int(code, identity_e064, e064_pre, e064_mid, e064_suf);
    emit_float(code, identity_e065, e065_pre, e065_mid, e065_suf);
    emit_value(code, identity_e091, e091);
}

/// `rt_random_next`: the next word of the sequence, in `rax`.
fn emit_next(code: &mut Code, state: u32) {
    code.label("rt_random_next");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.mov_data_address(RCX, state);
    code.load_ptr(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "rand_seeded");
    // `rdtsc` puts the counter in `edx:eax`; both halves make the seed, and a
    // zero seed would be a fixed point of the generator, so one bit is set.
    code.rdtsc();
    code.shl_imm(RDX, 32);
    code.mov_rr(RCX, RAX);
    code.mov_rr(RAX, RDX);
    code.or_rr(RAX, RCX);
    code.mov_imm64(R11, 1);
    code.or_rr(RAX, R11);
    code.label("rand_seeded");
    // xorshift64*, the usual 12/25/27 shift triple.
    code.mov_rr(R10, RAX);
    code.mov_rr(RCX, R10);
    code.shr_imm(RCX, 12);
    code.xor_rr(R10, RCX);
    code.mov_rr(RCX, R10);
    code.shl_imm(RCX, 25);
    code.xor_rr(R10, RCX);
    code.mov_rr(RCX, R10);
    code.shr_imm(RCX, 27);
    code.xor_rr(R10, RCX);
    code.mov_data_address(RCX, state);
    code.store_ptr(RCX, R10);
    code.mov_imm64(RAX, 2685821657736338717);
    code.imul_rr(R10, RAX);
    code.mov_rr(RAX, R10);
    code.leave();
    code.ret();
}

/// `rt_random_int`: `rdi` is the range's start, `rsi` its end (exclusive); the
/// answer in `rax` is in `[rdi, rsi)`. An empty range raises `E064` with the
/// interpreter's sentence.
fn emit_int(code: &mut Code, identity: u32, pre: u32, mid: u32, suf: u32) {
    code.label("rt_random_int");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 start, -16 end, -24 the span then the sentence, -32/-40 its numbers.
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.cmp_rr(RSI, RDI);
    code.jcc(CC_LE, "rand_int_empty");
    // `span` is positive here, so the unsigned division below is exact.
    code.mov_rr(RAX, RSI);
    code.sub_rr(RAX, RDI);
    code.store(-24, RAX);
    code.call("rt_random_next");
    code.xor_rr(RDX, RDX);
    code.load(RCX, -24);
    code.div(RCX);
    // The remainder is in `rdx`, so the answer is the start plus it.
    code.load(RAX, -8);
    code.add_rr(RAX, RDX);
    code.leave();
    code.ret();

    code.label("rand_int_empty");
    code.load(RAX, -8);
    code.call("rt_str_int");
    code.store(-32, RAX);
    code.load(RAX, -16);
    code.call("rt_str_int");
    code.store(-40, RAX);
    code.mov_data_address(RAX, pre);
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, mid);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, suf);
    code.call("rt_concat_str");
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_random_float`: `rdi` and `rsi` hold the bits of the range's start and
/// end (exclusive); the answer in `rax` is a double in `[min, max)`. The word
/// from the generator is scaled by `2^-53`, which puts it in `[0, 1)`, so the
/// sum stays below the end. An empty range raises `E065` with the
/// interpreter's sentence, both ends rendered by the same writer `print`
/// uses so the digits cannot differ.
fn emit_float(code: &mut Code, identity: u32, pre: u32, mid: u32, suf: u32) {
    code.label("rt_random_float");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 start, -16 end, -24 the sentence, -32/-40 its numbers.
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.movq_xmm_gpr(XMM0, RDI);
    code.movq_xmm_gpr(XMM1, RSI);
    // The interpreter needs `min < max`; `ucomisd` on (end, start) is above
    // only in that case (equal, lower and unordered all raise).
    code.ucomisd(XMM1, XMM0);
    code.jcc(CC_A, "rand_float_range");
    code.jcc(CC_B, "rand_float_empty");
    code.jcc(CC_E, "rand_float_empty");
    code.jcc(CC_P, "rand_float_empty");
    code.label("rand_float_range");
    code.call("rt_random_next");
    // 53 bits are the double's whole mantissa, so the scaled word is in
    // `[0, 1)` and the answer can never reach `max`.
    code.shr_imm(RAX, 11);
    code.cvtsi2sd(XMM2, RAX);
    code.mov_imm64(RCX, 0x3CA0_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RCX);
    code.mulsd(XMM2, XMM1);
    // `min + (max - min) * u`.
    code.load(RAX, -8);
    code.movq_xmm_gpr(XMM0, RAX);
    code.load(RAX, -16);
    code.movq_xmm_gpr(XMM1, RAX);
    code.subsd(XMM1, XMM0);
    code.mulsd(XMM1, XMM2);
    code.addsd(XMM0, XMM1);
    code.movq_gpr_xmm(RAX, XMM0);
    code.leave();
    code.ret();

    code.label("rand_float_empty");
    code.load(RAX, -8);
    code.call("rt_str_float");
    code.store(-32, RAX);
    code.load(RAX, -16);
    code.call("rt_str_float");
    code.store(-40, RAX);
    code.mov_data_address(RAX, pre);
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, mid);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, suf);
    code.call("rt_concat_str");
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_random_value`: `rdi` is a collection descriptor; the word of one of its
/// elements is the answer. An empty collection raises `E091`, the interpreter's
/// own sentence for `တန်ဖိုး` with nothing to choose from.
fn emit_value(code: &mut Code, identity: u32, message: u32) {
    code.label("rt_random_value");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the length, -16 the descriptor.
    code.sub_rsp(16);
    code.load_ptr_disp32(RAX, RDI, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "rand_value_empty");
    code.store(-8, RAX);
    code.store(-16, RDI);
    code.call("rt_random_next");
    code.xor_rr(RDX, RDX);
    code.load(RCX, -8);
    code.div(RCX);
    // Element `rdx` is one `{ tag, word }` pair after the header.
    code.mov_rr(RCX, RDX);
    code.shl_imm(RCX, 4);
    code.load(R11, -16);
    code.add_rr(RCX, R11);
    code.add_imm32(RCX, 16);
    code.load_ptr_disp32(RAX, RCX, 8);
    code.leave();
    code.ret();

    code.label("rand_value_empty");
    code.mov_data_address(RAX, message);
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}
