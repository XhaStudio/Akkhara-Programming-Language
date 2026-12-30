//! The `json.parse` run-time reader for compiled programs.
//!
//! A compiled program cannot read JSON text with the compiler's own Rust
//! parser: the text is only known when the program runs. This module emits the
//! same grammar as a routine in the image, so `json.parse(<text>)` answers the
//! tree the interpreter's `crate::stdlib::json::parse` would build:
//!
//! - an array is a list descriptor `{ TAG_LIST, length, { tag, word } ... }`;
//! - an object is a dict descriptor `{ TAG_DICT, length, { key tag, key,
//!   value tag, value } ... }`, with a key written twice keeping its first
//!   position and taking the later value, as the interpreter's parser does;
//! - a string, an int, a float, `true`, `false` and `null` keep their own tags,
//!   and a number with a fraction or an exponent is a float.
//!
//! The tree is a *dynamic* value: its tag travels beside its word in a
//! `{ tag, word }` pair, so printing, `json.stringify`, a member read
//! (`value[key]`, `value[index]`) and `len` all dispatch on the tag the text
//! produced. Anything that needs a static kind (`+`, a typed binding) is
//! refused where it is written, exactly as any other value whose tag is only
//! known at run time.
//!
//! Errors are the interpreter's `E132`, raised as a pending error the nearest
//! `စမ်းရန်`/`catch` can take, with the byte position left out: a compiled
//! program has no line/position clause for a library message. A depth limit of
//! 128 keeps `[[[[...` from overflowing the stack.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{
    Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI,
};
use crate::runtime::value::{
    TAG_BOOL, TAG_DICT, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_NULL, TAG_SET, TAG_STR, TAG_TUPLE,
};

/// The deepest nesting the reader accepts, the interpreter's `MAX_DEPTH`.
const MAX_DEPTH: i32 = 128;

/// Emit the reader. Everything it calls (`rt_alloc`, `rt_raise_panic`,
/// `rt_cmp_str`, `rt_clusters_list`) is emitted before the JSON library, so
/// every label declared here is the module's own.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let identity = data.intern("E132");
    let message = data.intern("E132 JSON စာသားကို ဖတ်၍မရပါ။");
    let tru = data.intern("true");
    let fals = data.intern("false");
    let nul = data.intern("null");
    let len_identity = data.intern("E092");
    let len_message = data.intern("E092 ကိန်းအရေအတွက် မရှိသော တန်ဖိုး ဖြစ်ပါသည်။");
    let index_identity = data.intern("E089");
    let index_message = data.intern("E089 အညွှန်းဖြင့် ဖတ်၍မရသော တန်ဖိုး ဖြစ်ပါသည်။");

    emit_ws(code);
    emit_peek(code);
    emit_adv(code);
    emit_fail(code, identity, message);
    emit_pair(code);
    emit_word(code);
    emit_string(code);
    emit_number(code);
    emit_array(code);
    emit_object(code);
    emit_value(code, tru, fals, nul);
    emit_entry(code);
    emit_dynamic(code, len_identity, len_message, index_identity, index_message);
}

/// `rt_jp_ws`: `rdi` the cursor; skip JSON whitespace (space, tab, newline and
/// carriage return), leaving `pos` on the first other byte.
fn emit_ws(code: &mut Code) {
    code.label("rt_jp_ws");
    code.label("jp_ws_loop");
    code.load_ptr_disp32(RCX, RDI, 16);
    code.load_ptr_disp32(RDX, RDI, 8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jp_ws_done");
    code.load_ptr(R8, RDI);
    code.load_byte_index(RAX, R8, RCX);
    for byte in [b' ', b'\t', b'\n', b'\r'] {
        code.cmp_imm32(RAX, byte as i32);
        code.jcc(CC_E, "jp_ws_skip");
    }
    code.jmp("jp_ws_done");
    code.label("jp_ws_skip");
    code.inc(RCX);
    code.store_ptr_disp32(RDI, 16, RCX);
    code.jmp("jp_ws_loop");
    code.label("jp_ws_done");
    code.ret();
}

/// `rt_jp_peek`: the byte at the cursor in `rax`, or `-1` at the end.
fn emit_peek(code: &mut Code) {
    code.label("rt_jp_peek");
    code.load_ptr_disp32(RCX, RDI, 16);
    code.load_ptr_disp32(RDX, RDI, 8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_B, "jp_peek_ok");
    code.mov_imm32(RAX, -1);
    code.ret();
    code.label("jp_peek_ok");
    code.load_ptr(R8, RDI);
    code.load_byte_index(RAX, R8, RCX);
    code.ret();
}

/// `rt_jp_adv`: step the cursor over one byte.
fn emit_adv(code: &mut Code) {
    code.label("rt_jp_adv");
    code.load_ptr_disp32(RCX, RDI, 16);
    code.inc(RCX);
    code.store_ptr_disp32(RDI, 16, RCX);
    code.ret();
}

/// `rt_jp_fail`: leave the `E132` message pending and answer zero.
fn emit_fail(code: &mut Code, identity: u32, message: u32) {
    code.label("rt_jp_fail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(16);
    code.mov_data_address(RAX, message);
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_jp_pair`: `rdi` a tag and `rsi` a word; a fresh `{ tag, word }` pair in
/// `rax`.
fn emit_pair(code: &mut Code) {
    code.label("rt_jp_pair");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.leave();
    code.ret();
}

/// `rt_jp_word`: `rdi` the cursor, `rsi` a text descriptor and `rdx` its
/// length; whether the text sits at the cursor (and, when it does, the cursor
/// steps over it). The answer is `1` or `0`.
fn emit_word(code: &mut Code) {
    code.label("rt_jp_word");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load_ptr_disp32(RCX, RDI, 16);
    code.store(-32, RCX);
    code.mov_rr(R8, RCX);
    code.add_rr(R8, RDX);
    code.load_ptr_disp32(R9, RDI, 8);
    code.cmp_rr(R8, R9);
    code.jcc(CC_A, "jp_word_no");
    code.mov_imm32_zero(RAX, 0);
    code.store(-40, RAX);
    code.label("jp_word_loop");
    code.load(RAX, -40);
    code.load(RDX, -24);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_AE, "jp_word_yes");
    // The text's byte: `base + pos + i`.
    code.load(R8, -8);
    code.load_ptr(R8, R8);
    code.load(RCX, -32);
    code.add_rr(RCX, RAX);
    code.load_byte_index(R11, R8, RCX);
    // The literal's byte: `literal + 8 + i`.
    code.load(R9, -16);
    code.add_imm8(R9, 8);
    code.add_rr(R9, RAX);
    code.mov_imm32_zero(RCX, 0);
    code.load_byte_index(R10, R9, RCX);
    code.cmp_rr(R11, R10);
    code.jcc(CC_NE, "jp_word_no");
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.jmp("jp_word_loop");
    code.label("jp_word_yes");
    code.load(RCX, -32);
    code.load(RDX, -24);
    code.add_rr(RCX, RDX);
    code.load(R8, -8);
    code.store_ptr_disp32(R8, 16, RCX);
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("jp_word_no");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_jp_string`: `rdi` the cursor, sitting on the opening quote; a fresh
/// string descriptor in `rax`, or zero with `E132` pending.
///
/// The bytes are copied into a growing block; `\u` escapes are decoded to
/// UTF-8, a surrogate pair included, and a lone surrogate is refused the way
/// the interpreter refuses it.
fn emit_string(code: &mut Code) {
    code.label("rt_jp_string");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(176);
    code.store(-8, RDI);
    code.call("rt_jp_adv");
    code.mov_imm32(RDI, 72);
    code.call("rt_alloc");
    code.store(-16, RAX);
    code.mov_imm32(RCX, 64);
    code.store(-32, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-24, RCX);

    code.label("jp_str_loop");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_str_fail");
    code.cmp_imm32(RAX, b'"' as i32);
    code.jcc(CC_E, "jp_str_end");
    code.cmp_imm32(RAX, b'\\' as i32);
    code.jcc(CC_E, "jp_str_escape");
    code.mov_rr(RCX, RAX);
    code.call("jp_str_put");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_str_loop");

    // One byte, with the block grown when it is full.
    code.label("jp_str_put");
    code.load(RAX, -24);
    code.load(RDX, -32);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_B, "jp_str_room");
    code.store(-40, RCX);
    code.load(RDI, -32);
    code.shl_imm(RDI, 1);
    code.store(-32, RDI);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-112, RAX);
    code.load(RDI, -112);
    code.load(RSI, -16);
    code.load(RCX, -24);
    code.add_imm8(RCX, 8);
    code.rep_movsb();
    code.load(RAX, -112);
    code.store(-16, RAX);
    code.load(RCX, -40);
    code.label("jp_str_room");
    code.load(RAX, -16);
    code.add_imm8(RAX, 8);
    code.load(RDX, -24);
    code.add_rr(RAX, RDX);
    code.store_byte(RAX, RCX);
    code.load(RAX, -24);
    code.inc(RAX);
    code.store(-24, RAX);
    code.ret();

    code.label("jp_str_escape");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_str_fail");
    code.cmp_imm32(RAX, b'u' as i32);
    code.jcc(CC_E, "jp_str_unicode");
    code.mov_rr(RCX, RAX);
    for (byte, label) in [
        (b'"' as i32, "jp_str_emit"),
        (b'\\' as i32, "jp_str_emit"),
        (b'/' as i32, "jp_str_emit"),
    ] {
        code.cmp_imm32(RAX, byte);
        code.jcc(CC_E, label);
    }
    for (byte, value, label) in [
        (b'b' as i32, 8i32, "jp_str_bs"),
        (b'f' as i32, 12, "jp_str_ff"),
        (b'n' as i32, 10, "jp_str_nl"),
        (b'r' as i32, 13, "jp_str_cr"),
        (b't' as i32, 9, "jp_str_tab"),
    ] {
        code.cmp_imm32(RAX, byte);
        code.jcc(CC_E, label);
        code.label(label);
        code.mov_imm32(RCX, value);
        code.jmp("jp_str_emit");
    }
    code.jmp("jp_str_fail");

    code.label("jp_str_emit");
    code.call("jp_str_put");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_str_loop");

    code.label("jp_str_unicode");
    code.call("jp_str_hex4");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_str_fail");
    code.store(-48, RAX);
    code.cmp_imm32(RAX, 0xD800);
    code.jcc(CC_L, "jp_uni_single");
    code.cmp_imm32(RAX, 0xDBFF);
    code.jcc(CC_G, "jp_uni_single");
    // A high surrogate: the low one has to follow as `\uXXXX`.
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'\\' as i32);
    code.jcc(CC_NE, "jp_str_fail");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'u' as i32);
    code.jcc(CC_NE, "jp_str_fail");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.call("jp_str_hex4");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_str_fail");
    code.cmp_imm32(RAX, 0xDC00);
    code.jcc(CC_L, "jp_str_fail");
    code.cmp_imm32(RAX, 0xDFFF);
    code.jcc(CC_G, "jp_str_fail");
    code.load(RCX, -48);
    code.sub_imm32(RCX, 0xD800);
    code.shl_imm(RCX, 10);
    code.add_imm32(RCX, 0x10000);
    code.sub_imm32(RAX, 0xDC00);
    code.add_rr(RCX, RAX);
    code.store(-48, RCX);

    code.label("jp_uni_single");
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 0xDC00);
    code.jcc(CC_L, "jp_uni_encode");
    code.cmp_imm32(RAX, 0xDFFF);
    code.jcc(CC_G, "jp_uni_encode");
    code.jmp("jp_str_fail");

    code.label("jp_uni_encode");
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 0x80);
    code.jcc(CC_B, "jp_enc1");
    code.cmp_imm32(RAX, 0x800);
    code.jcc(CC_B, "jp_enc2");
    code.cmp_imm32(RAX, 0x10000);
    code.jcc(CC_B, "jp_enc3");
    // Four bytes.
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 18);
    code.mov_imm32(R8, 0xF0);
    code.or_rr(RCX, R8);
    code.store_byte(RAX, RCX);
    code.load(RAX, -48);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 12);
    code.and_imm32(RCX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RCX, R8);
    code.store(-64, RCX);
    code.load(RAX, -48);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 6);
    code.and_imm32(RCX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RCX, R8);
    code.store(-72, RCX);
    code.load(RAX, -48);
    code.and_imm32(RAX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RAX, R8);
    code.store(-80, RAX);
    // The first byte was computed before the block was touched; recompute it.
    code.load(RAX, -48);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 18);
    code.mov_imm32(R8, 0xF0);
    code.or_rr(RCX, R8);
    code.call("jp_str_put");
    code.load(RCX, -64);
    code.call("jp_str_put");
    code.load(RCX, -72);
    code.call("jp_str_put");
    code.load(RCX, -80);
    code.call("jp_str_put");
    code.jmp("jp_str_loop");

    code.label("jp_enc3");
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 12);
    code.mov_imm32(R8, 0xE0);
    code.or_rr(RCX, R8);
    code.store(-56, RCX);
    code.load(RAX, -48);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 6);
    code.and_imm32(RCX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RCX, R8);
    code.store(-64, RCX);
    code.load(RAX, -48);
    code.and_imm32(RAX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RAX, R8);
    code.store(-72, RAX);
    code.load(RCX, -56);
    code.call("jp_str_put");
    code.load(RCX, -64);
    code.call("jp_str_put");
    code.load(RCX, -72);
    code.call("jp_str_put");
    code.jmp("jp_str_loop");

    code.label("jp_enc2");
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 6);
    code.mov_imm32(R8, 0xC0);
    code.or_rr(RCX, R8);
    code.store(-56, RCX);
    code.load(RAX, -48);
    code.and_imm32(RAX, 0x3F);
    code.mov_imm32(R8, 0x80);
    code.or_rr(RAX, R8);
    code.store(-64, RAX);
    code.load(RCX, -56);
    code.call("jp_str_put");
    code.load(RCX, -64);
    code.call("jp_str_put");
    code.jmp("jp_str_loop");

    code.label("jp_enc1");
    code.mov_rr(RCX, RAX);
    code.call("jp_str_put");
    code.jmp("jp_str_loop");

    // Four hex digits, their value in `rax` (`-1` when they are not hex).
    code.label("jp_str_hex4");
    code.mov_imm32_zero(RCX, 0);
    code.store(-96, RCX);
    code.store(-104, RCX);
    code.label("jp_hex_loop");
    code.load(RCX, -96);
    code.cmp_imm32(RCX, 4);
    code.jcc(CC_AE, "jp_hex_done");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_hex_bad");
    code.mov_rr(RCX, RAX);
    code.cmp_imm32(RCX, b'0' as i32);
    code.jcc(CC_L, "jp_hex_alpha");
    code.cmp_imm32(RCX, b'9' as i32);
    code.jcc(CC_G, "jp_hex_alpha");
    code.sub_imm32(RCX, b'0' as i32);
    code.jmp("jp_hex_add");
    code.label("jp_hex_alpha");
    code.cmp_imm32(RCX, b'a' as i32);
    code.jcc(CC_L, "jp_hex_upper");
    code.cmp_imm32(RCX, b'f' as i32);
    code.jcc(CC_G, "jp_hex_upper");
    code.sub_imm32(RCX, b'a' as i32 - 10);
    code.jmp("jp_hex_add");
    code.label("jp_hex_upper");
    code.cmp_imm32(RCX, b'A' as i32);
    code.jcc(CC_L, "jp_hex_bad");
    code.cmp_imm32(RCX, b'F' as i32);
    code.jcc(CC_G, "jp_hex_bad");
    code.sub_imm32(RCX, b'A' as i32 - 10);
    code.label("jp_hex_add");
    code.load(RAX, -104);
    code.shl_imm(RAX, 4);
    code.add_rr(RAX, RCX);
    code.store(-104, RAX);
    code.load(RCX, -96);
    code.inc(RCX);
    code.store(-96, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_hex_loop");
    code.label("jp_hex_done");
    code.load(RAX, -104);
    code.ret();
    code.label("jp_hex_bad");
    code.mov_imm32(RAX, -1);
    code.ret();

    code.label("jp_str_end");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RAX, -16);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.leave();
    code.ret();
    code.label("jp_str_fail");
    code.call("rt_jp_fail");
    code.leave();
    code.ret();
}

/// `rt_jp_number`: `rdi` the cursor; the number as a `{ tag, word }` pair in
/// `rax`, an int when it has neither a fraction nor an exponent.
fn emit_number(code: &mut Code) {
    code.label("rt_jp_number");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.mov_imm32_zero(RCX, 0);
    code.store(-16, RCX);
    code.store(-24, RCX);
    code.store(-32, RCX);
    code.store(-48, RCX);
    code.store(-56, RCX);
    code.store(-64, RCX);

    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'-' as i32);
    code.jcc(CC_NE, "jp_num_int");
    code.mov_imm32(RCX, 1);
    code.store(-16, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");

    code.label("jp_num_int");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_fail");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_fail");
    code.label("jp_num_int_loop");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_frac");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_frac");
    code.load(RCX, -24);
    code.mov_imm32(R8, 10);
    code.imul_rr(RCX, R8);
    code.sub_imm32(RAX, b'0' as i32);
    code.add_rr(RCX, RAX);
    code.store(-24, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_num_int_loop");

    code.label("jp_num_frac");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'.' as i32);
    code.jcc(CC_NE, "jp_num_exp");
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_fail");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_fail");
    code.xorpd(XMM0, XMM0);
    code.mov_imm64(R9, 10.0f64.to_bits());
    code.movq_xmm_gpr(XMM1, R9);
    code.mov_imm32(RCX, 1);
    code.store(-48, RCX);
    code.label("jp_num_frac_loop");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_frac_done");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_frac_done");
    code.sub_imm32(RAX, b'0' as i32);
    code.mulsd(XMM0, XMM1);
    code.cvtsi2sd(XMM2, RAX);
    code.addsd(XMM0, XMM2);
    code.load(RCX, -48);
    code.mov_imm32(R8, 10);
    code.imul_rr(RCX, R8);
    code.store(-48, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_num_frac_loop");

    code.label("jp_num_frac_done");
    code.movq_gpr_xmm(RAX, XMM0);
    code.store(-40, RAX);

    code.label("jp_num_exp");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'e' as i32);
    code.jcc(CC_E, "jp_num_exp_go");
    code.cmp_imm32(RAX, b'E' as i32);
    code.jcc(CC_E, "jp_num_exp_go");
    code.jmp("jp_num_build");
    code.label("jp_num_exp_go");
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'-' as i32);
    code.jcc(CC_NE, "jp_num_exp_plus");
    code.mov_imm32(RCX, 1);
    code.store(-64, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_num_exp_digits");
    code.label("jp_num_exp_plus");
    code.cmp_imm32(RAX, b'+' as i32);
    code.jcc(CC_NE, "jp_num_exp_digits");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.label("jp_num_exp_digits");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_fail");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_fail");
    code.label("jp_num_exp_loop");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_num_build");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_num_build");
    code.sub_imm32(RAX, b'0' as i32);
    code.load(RCX, -56);
    code.mov_imm32(R8, 10);
    code.imul_rr(RCX, R8);
    code.add_rr(RCX, RAX);
    code.cmp_imm32(RCX, 1000);
    code.jcc(CC_LE, "jp_num_exp_store");
    code.mov_imm32(RCX, 1000);
    code.label("jp_num_exp_store");
    code.store(-56, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_num_exp_loop");

    code.label("jp_num_build");
    code.load(RAX, -32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "jp_num_float");
    code.load(RSI, -24);
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_num_int_pos");
    code.neg(RSI);
    code.label("jp_num_int_pos");
    code.mov_imm32(RDI, TAG_INT as i32);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_num_float");
    code.load(RAX, -24);
    code.cvtsi2sd(XMM0, RAX);
    code.load(RAX, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_num_scale");
    code.load(RDX, -40);
    code.movq_xmm_gpr(XMM1, RDX);
    code.cvtsi2sd(XMM2, RAX);
    code.divsd(XMM1, XMM2);
    code.addsd(XMM0, XMM1);
    code.label("jp_num_scale");
    code.mov_imm64(R9, 10.0f64.to_bits());
    code.movq_xmm_gpr(XMM1, R9);
    code.load(R8, -56);
    code.label("jp_num_scale_loop");
    code.test_rr(R8, R8);
    code.jcc(CC_E, "jp_num_sign");
    code.load(RAX, -64);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "jp_num_div");
    code.mulsd(XMM0, XMM1);
    code.jmp("jp_num_scale_next");
    code.label("jp_num_div");
    code.divsd(XMM0, XMM1);
    code.label("jp_num_scale_next");
    code.dec(R8);
    code.jmp("jp_num_scale_loop");
    code.label("jp_num_sign");
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_num_bits");
    code.mov_imm64(R9, (-1.0f64).to_bits());
    code.movq_xmm_gpr(XMM1, R9);
    code.mulsd(XMM0, XMM1);
    code.label("jp_num_bits");
    code.movq_gpr_xmm(RAX, XMM0);
    code.mov_rr(RSI, RAX);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_num_fail");
    code.call("rt_jp_fail");
    code.leave();
    code.ret();
}

/// `rt_jp_array`: `rdi` the cursor on `[`, `rsi` the depth; a list descriptor
/// in `rax`, or zero with `E132` pending.
fn emit_array(code: &mut Code) {
    code.label("rt_jp_array");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_jp_adv");
    code.mov_imm32(RDI, 16 + 16 * 8);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32(RCX, 8);
    code.store(-40, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b']' as i32);
    code.jcc(CC_E, "jp_arr_close");

    code.label("jp_arr_loop");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.add_imm8(RSI, 1);
    code.call("rt_jp_value");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_arr_fail");
    code.store(-48, RAX);
    // Grow the block when it is full: double it and copy the pairs written so
    // far, header included.
    code.load(RCX, -32);
    code.load(RDX, -40);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_B, "jp_arr_room");
    code.load(RDI, -40);
    code.shl_imm(RDI, 1);
    code.store(-40, RDI);
    code.mov_rr(R8, RDI);
    code.shl_imm(R8, 4);
    code.add_imm8(R8, 16);
    code.mov_rr(RDI, R8);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.load(RDI, -56);
    code.load(RSI, -24);
    code.load(RCX, -32);
    code.shl_imm(RCX, 4);
    code.add_imm8(RCX, 16);
    code.rep_movsb();
    code.load(RAX, -56);
    code.store(-24, RAX);
    code.label("jp_arr_room");
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.shl_imm(RCX, 4);
    code.add_imm8(RCX, 16);
    code.add_rr(RAX, RCX);
    code.load(RDX, -48);
    code.load_ptr(RCX, RDX);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load_ptr_disp32(RCX, RDX, 8);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b',' as i32);
    code.jcc(CC_E, "jp_arr_comma");
    code.cmp_imm32(RAX, b']' as i32);
    code.jcc(CC_E, "jp_arr_close");
    code.jmp("jp_arr_fail");
    code.label("jp_arr_comma");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_arr_loop");

    code.label("jp_arr_close");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_rr(RSI, RAX);
    code.mov_imm32(RDI, TAG_LIST as i32);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();
    code.label("jp_arr_fail");
    code.call("rt_jp_fail");
    code.leave();
    code.ret();
}

/// `rt_jp_object`: `rdi` the cursor on `{`, `rsi` the depth; a dict descriptor
/// in `rax`, or zero with `E132` pending. A key written twice keeps its first
/// position and takes the later value.
fn emit_object(code: &mut Code) {
    code.label("rt_jp_object");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_jp_adv");
    code.mov_imm32(RDI, 16 + 32 * 4);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, TAG_DICT as i32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32(RCX, 4);
    code.store(-40, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'}' as i32);
    code.jcc(CC_E, "jp_obj_close");

    code.label("jp_obj_loop");
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b'"' as i32);
    code.jcc(CC_NE, "jp_obj_fail");
    code.load(RDI, -8);
    code.call("rt_jp_string");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_obj_fail");
    code.store(-56, RAX);
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b':' as i32);
    code.jcc(CC_NE, "jp_obj_fail");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.add_imm8(RSI, 1);
    code.call("rt_jp_value");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_obj_fail");
    code.store(-48, RAX);

    // A key that is already there takes the later value and keeps its place.
    code.mov_imm32_zero(RCX, 0);
    code.store(-64, RCX);
    code.label("jp_obj_dup_loop");
    code.load(RCX, -64);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jp_obj_append");
    code.load(RAX, -24);
    code.load(RCX, -64);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(RCX, RAX);
    code.load_ptr_disp32(RAX, RCX, 8);
    code.load(RCX, -56);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_obj_replace");
    code.load(RCX, -64);
    code.inc(RCX);
    code.store(-64, RCX);
    code.jmp("jp_obj_dup_loop");
    code.label("jp_obj_replace");
    code.load(RAX, -24);
    code.load(RCX, -64);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(RCX, RAX);
    code.load(RDX, -48);
    code.load_ptr_disp32(R8, RDX, 0);
    code.store_ptr_disp32(RCX, 16, R8);
    code.load_ptr_disp32(R8, RDX, 8);
    code.store_ptr_disp32(RCX, 24, R8);
    code.jmp("jp_obj_after");

    code.label("jp_obj_append");
    code.load(RCX, -32);
    code.load(RDX, -40);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_B, "jp_obj_room");
    code.load(RDI, -40);
    code.shl_imm(RDI, 1);
    code.store(-40, RDI);
    code.mov_rr(R8, RDI);
    code.shl_imm(R8, 5);
    code.add_imm8(R8, 16);
    code.mov_rr(RDI, R8);
    code.call("rt_alloc");
    code.store(-72, RAX);
    code.load(RDI, -72);
    code.load(RSI, -24);
    code.load(RCX, -32);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.rep_movsb();
    code.load(RAX, -72);
    code.store(-24, RAX);
    code.label("jp_obj_room");
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.add_rr(RAX, RCX);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.store_ptr_disp32(RAX, 0, RDX);
    code.load(RDX, -56);
    code.store_ptr_disp32(RAX, 8, RDX);
    code.load(RDX, -48);
    code.load_ptr(R8, RDX);
    code.store_ptr_disp32(RAX, 16, R8);
    code.load_ptr_disp32(R8, RDX, 8);
    code.store_ptr_disp32(RAX, 24, R8);
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);

    code.label("jp_obj_after");
    code.load(RDI, -8);
    code.call("rt_jp_ws");
    code.load(RDI, -8);
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, b',' as i32);
    code.jcc(CC_E, "jp_obj_comma");
    code.cmp_imm32(RAX, b'}' as i32);
    code.jcc(CC_E, "jp_obj_close");
    code.jmp("jp_obj_fail");
    code.label("jp_obj_comma");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.jmp("jp_obj_loop");

    code.label("jp_obj_close");
    code.load(RDI, -8);
    code.call("rt_jp_adv");
    code.load(RAX, -24);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_rr(RSI, RAX);
    code.mov_imm32(RDI, TAG_DICT as i32);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();
    code.label("jp_obj_fail");
    code.call("rt_jp_fail");
    code.leave();
    code.ret();
}

/// `rt_jp_value`: `rdi` the cursor, `rsi` the depth; the value's pair in
/// `rax`, or zero with `E132` pending.
fn emit_value(code: &mut Code, tru: u32, fals: u32, nul: u32) {
    code.label("rt_jp_value");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.cmp_imm32(RSI, MAX_DEPTH);
    code.jcc(CC_A, "jp_value_fail");
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_jp_ws");
    code.call("rt_jp_peek");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "jp_value_fail");
    for (byte, label) in [
        (b'{' as i32, "jp_value_object"),
        (b'[' as i32, "jp_value_array"),
        (b'"' as i32, "jp_value_string"),
        (b't' as i32, "jp_value_true"),
        (b'f' as i32, "jp_value_false"),
        (b'n' as i32, "jp_value_null"),
    ] {
        code.cmp_imm32(RAX, byte);
        code.jcc(CC_E, label);
    }
    code.cmp_imm32(RAX, b'-' as i32);
    code.jcc(CC_E, "jp_value_number");
    code.cmp_imm32(RAX, b'0' as i32);
    code.jcc(CC_L, "jp_value_fail");
    code.cmp_imm32(RAX, b'9' as i32);
    code.jcc(CC_G, "jp_value_fail");
    code.jmp("jp_value_number");

    code.label("jp_value_object");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.add_imm8(RSI, 1);
    code.call("rt_jp_object");
    code.leave();
    code.ret();

    code.label("jp_value_array");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.add_imm8(RSI, 1);
    code.call("rt_jp_array");
    code.leave();
    code.ret();

    code.label("jp_value_string");
    code.load(RDI, -8);
    code.call("rt_jp_string");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_value_return");
    code.mov_rr(RSI, RAX);
    code.mov_imm32(RDI, TAG_STR as i32);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_value_number");
    code.load(RDI, -8);
    code.call("rt_jp_number");
    code.leave();
    code.ret();

    code.label("jp_value_true");
    code.load(RDI, -8);
    code.mov_data_address(RSI, tru);
    code.mov_imm32(RDX, 4);
    code.call("rt_jp_word");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_value_fail");
    code.mov_imm32(RDI, TAG_BOOL as i32);
    code.mov_imm32(RSI, 1);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_value_false");
    code.load(RDI, -8);
    code.mov_data_address(RSI, fals);
    code.mov_imm32(RDX, 5);
    code.call("rt_jp_word");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_value_fail");
    code.mov_imm32(RDI, TAG_BOOL as i32);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_value_null");
    code.load(RDI, -8);
    code.mov_data_address(RSI, nul);
    code.mov_imm32(RDX, 4);
    code.call("rt_jp_word");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_value_fail");
    code.mov_imm32(RDI, TAG_NULL as i32);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_jp_pair");
    code.leave();
    code.ret();

    code.label("jp_value_fail");
    code.call("rt_jp_fail");
    code.label("jp_value_return");
    code.leave();
    code.ret();
}

/// `rt_json_parse`: `rax` a text descriptor; the tree's `{ tag, word }` pair in
/// `rax`, or zero with `E132` pending. Whitespace after the value has to be the
/// end of the text, as `parse` requires.
fn emit_entry(code: &mut Code) {
    code.label("rt_json_parse");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RAX);
    code.mov_imm32(RDI, 24);
    code.call("rt_alloc");
    code.store(-16, RAX);
    code.load(RCX, -8);
    code.lea_disp8(R8, RCX, 8);
    code.store_ptr_disp32(RAX, 0, R8);
    code.load_ptr(RDX, RCX);
    code.store_ptr_disp32(RAX, 8, RDX);
    code.mov_imm32_zero(R9, 0);
    code.store_ptr_disp32(RAX, 16, R9);
    code.mov_rr(RDI, RAX);
    code.mov_imm32_zero(RSI, 0);
    code.call("rt_jp_value");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jp_parse_fail");
    code.store(-24, RAX);
    code.load(RDI, -16);
    code.call("rt_jp_ws");
    code.load(RDI, -16);
    code.load_ptr_disp32(RCX, RDI, 16);
    code.load_ptr_disp32(RDX, RDI, 8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_NE, "jp_parse_fail");
    code.load(RAX, -24);
    code.leave();
    code.ret();
    code.label("jp_parse_fail");
    code.call("rt_jp_fail");
    code.leave();
    code.ret();
}

/// The reads that need a value's tag at run time: `rt_dyn_len` and
/// `rt_dyn_index`.
fn emit_dynamic(
    code: &mut Code,
    len_identity: u32,
    len_message: u32,
    index_identity: u32,
    index_message: u32,
) {
    // `rt_dyn_len`: `rdi` the value's pair; its length in `rax`.
    code.label("rt_dyn_len");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.load_ptr(RCX, RDI);
    code.cmp_imm32(RCX, TAG_LIST as i32);
    code.jcc(CC_E, "jp_len_seq");
    code.cmp_imm32(RCX, TAG_TUPLE as i32);
    code.jcc(CC_E, "jp_len_seq");
    code.cmp_imm32(RCX, TAG_SET as i32);
    code.jcc(CC_E, "jp_len_seq");
    code.cmp_imm32(RCX, TAG_DICT as i32);
    code.jcc(CC_E, "jp_len_seq");
    code.cmp_imm32(RCX, TAG_STR as i32);
    code.jcc(CC_E, "jp_len_str");
    code.mov_data_address(RAX, len_message);
    code.mov_data_address(RCX, len_identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("jp_len_str");
    code.load(RAX, -8);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.call("rt_clusters_list");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.leave();
    code.ret();
    code.label("jp_len_seq");
    code.load(RAX, -8);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.leave();
    code.ret();

    // `rt_dyn_index`: `rdi` the value's pair, `rsi` the index word, `rdx` the
    // index's tag, `rcx` the source line; the element's pair in `rax`.
    code.label("rt_dyn_index");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.load_ptr(RCX, RDI);
    code.cmp_imm32(RCX, TAG_DICT as i32);
    code.jcc(CC_E, "jp_idx_dict");
    code.cmp_imm32(RCX, TAG_LIST as i32);
    code.jcc(CC_E, "jp_idx_seq");
    code.cmp_imm32(RCX, TAG_TUPLE as i32);
    code.jcc(CC_E, "jp_idx_seq");
    code.cmp_imm32(RCX, TAG_SET as i32);
    code.jcc(CC_E, "jp_idx_seq");
    code.mov_data_address(RAX, index_message);
    code.mov_data_address(RCX, index_identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("jp_idx_dict");
    code.load(RDI, -8);
    code.load_ptr_disp32(RAX, RDI, 8);
    code.load(RDX, -16);
    code.load(RSI, -24);
    code.load(R8, -32);
    code.call("rt_index_dict_ref");
    code.leave();
    code.ret();
    code.label("jp_idx_seq");
    code.load(RDI, -8);
    code.load_ptr_disp32(RAX, RDI, 8);
    code.load(RCX, -16);
    code.load(R8, -32);
    code.call("rt_index_seq_ref");
    code.leave();
    code.ret();
}
