//! The `json` / `ဂျေဆန်` library in compiled programs.
//!
//! `rt_json_write` turns a value into JSON text: `stringify` is the compact
//! form and `pretty` the indented one, exactly the shapes
//! `crate::stdlib::json::write` and `write_pretty(tree, 2)` produce. The walk
//! follows the same tag vocabulary the collection printer uses, so a string is
//! escaped, an int is decimal, a float always carries a `.` or an exponent, a
//! list/tuple/set is an array, a dict is an object with its keys in insertion
//! order, and `null` is `null`. A function has no JSON form: that is the
//! interpreter's `E133`, raised without the line clause a compiled call cannot
//! carry.
//!
//! `rt_json_get` is the lenient member read: `rdi` is a dict descriptor and
//! `rsi` a key string; the answer in `rax` is the address of the value's
//! `{ tag, word }` pair, or zero when the key is absent. The caller loads the
//! word it already knows the kind of, or answers the default.
//!
//! `parse` is resolved at build time: a JSON text that is a known constant is
//! read by the same Rust parser the interpreter uses and emitted as a data
//! descriptor, so the tree is exactly the one an interpreting run would build.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R8, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::value::{
    TAG_BOOL, TAG_DICT, TAG_FALSE, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET,
    TAG_STR, TAG_TRUE, TAG_TUPLE,
};

/// Emit the JSON writer, its helpers and the lenient lookup.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let quote = data.intern("\"");
    let back = data.intern("\\\\");
    let quote_esc = data.intern("\\\"");
    let escape_n = data.intern("\\n");
    let escape_r = data.intern("\\r");
    let escape_t = data.intern("\\t");
    let escape_b = data.intern("\\b");
    let escape_f = data.intern("\\f");
    let open_list = data.intern("[");
    let close_list = data.intern("]");
    let open_dict = data.intern("{");
    let close_dict = data.intern("}");
    let comma = data.intern(",");
    let colon = data.intern(":");
    let colon_spaced = data.intern(": ");
    let newline = data.intern("\n");
    let indent = data.intern("  ");
    let dot_zero = data.intern(".0");
    let null = data.intern("null");
    let tru = data.intern("true");
    let fals = data.intern("false");
    let identity = data.intern("E133");
    let function_message = data.intern("E133 function ကို JSON အဖြစ် ရေး၍မရပါ။");
    let object_message = data.intern("E133 class object ကို JSON အပြစ် ရေး၍မရပါ။");

    emit_write(code);
    emit_value(code, null, tru, fals);
    emit_collection(
        code,
        open_list,
        close_list,
        open_dict,
        close_dict,
        comma,
        colon,
        colon_spaced,
    );
    emit_pad(code, newline, indent);
    emit_append_string(
        code, data, quote, back, quote_esc, escape_n, escape_r, escape_t, escape_b, escape_f,
    );
    emit_append_float(code, dot_zero);
    emit_hex(code);
    emit_raise(code, identity, function_message, object_message);
    emit_get(code);
}

/// `rt_json_write`: `rdi` the tag, `rsi` the word, `rdx` 1 for the indented
/// form; the answer in `rax` is a fresh string.
fn emit_write(code: &mut Code) {
    code.label("rt_json_write");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-40, RDI);
    code.store(-48, RSI);
    code.store(-56, RDX);
    // The builder is three words at `rbp - 32` (capacity, length, block).
    code.lea_disp8(RDI, RBP, -32);
    code.call("rt_sb_init");
    code.load(RDI, -40);
    code.load(RSI, -48);
    code.lea_disp8(RDX, RBP, -32);
    code.mov_imm32_zero(RCX, 0);
    code.load(R8, -56);
    code.call("rt_json_value");
    code.lea_disp8(RDI, RBP, -32);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
}

/// The dispatch on the value's tag: `rt_json_value`.
fn emit_value(code: &mut Code, null: u32, tru: u32, fals: u32) {
    code.label("rt_json_value");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    for (tag, label) in [
        (TAG_NULL, "jv_null"),
        (TAG_TRUE, "jv_true"),
        (TAG_FALSE, "jv_false"),
        (TAG_BOOL, "jv_bool"),
        (TAG_INT, "jv_int"),
        (TAG_FLOAT, "jv_float"),
        (TAG_STR, "jv_str"),
        (TAG_LIST, "jv_array"),
        (TAG_TUPLE, "jv_array"),
        (TAG_SET, "jv_array"),
        (TAG_DICT, "jv_object"),
        (TAG_OBJECT, "jv_bad_object"),
    ] {
        code.load(RDI, -8);
        code.cmp_imm32(RDI, tag as i32);
        code.jcc(CC_E, label);
    }
    code.jmp("jv_bad_function");

    code.label("jv_null");
    code.mov_data_address(RAX, null);
    code.jmp("jv_plain_text");
    code.label("jv_true");
    code.mov_data_address(RAX, tru);
    code.jmp("jv_plain_text");
    code.label("jv_false");
    code.mov_data_address(RAX, fals);
    code.jmp("jv_plain_text");
    code.label("jv_bool");
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jv_bool_false");
    code.mov_data_address(RAX, tru);
    code.jmp("jv_plain_text");
    code.label("jv_bool_false");
    code.mov_data_address(RAX, fals);

    code.label("jv_plain_text");
    code.store(-48, RAX);
    code.load(RDI, -24);
    code.load(RSI, -48);
    code.call("rt_sb_append");
    code.leave();
    code.ret();

    code.label("jv_int");
    code.load(RAX, -16);
    code.call("rt_str_int");
    code.store(-48, RAX);
    code.load(RDI, -24);
    code.load(RSI, -48);
    code.call("rt_sb_append");
    code.leave();
    code.ret();

    code.label("jv_float");
    // JSON has no NaN or infinity, so the interpreter writes `null` for them:
    // an exponent field of all ones is one of those two.
    code.load(RAX, -16);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 52);
    code.and_imm32(RCX, 0x7ff);
    code.cmp_imm32(RCX, 0x7ff);
    code.jcc(CC_E, "jv_float_special");
    code.load(RDI, -24);
    code.load(RSI, -16);
    code.call("rt_json_append_float");
    code.leave();
    code.ret();

    code.label("jv_float_special");
    code.mov_data_address(RAX, null);
    code.jmp("jv_plain_text");

    code.label("jv_str");
    code.load(RDI, -24);
    code.load(RSI, -16);
    code.call("rt_json_append_string");
    code.leave();
    code.ret();

    for label in ["jv_array", "jv_object"] {
        code.label(label);
        code.load(RDI, -8);
        code.load(RSI, -16);
        code.load(RDX, -24);
        code.load(RCX, -32);
        code.load(R8, -40);
        code.call("rt_json_collection");
        code.leave();
        code.ret();
    }

    code.label("jv_bad_function");
    code.jmp("rt_json_raise_function");
    code.label("jv_bad_object");
    code.jmp("rt_json_raise_object");
}

/// `rt_json_collection`: `rdi` the tag, `rsi` the descriptor, `rdx` the
/// builder, `rcx` the depth, `r8` the pretty flag.
fn emit_collection(
    code: &mut Code,
    open_list: u32,
    close_list: u32,
    open_dict: u32,
    close_dict: u32,
    comma: u32,
    colon: u32,
    colon_spaced: u32,
) {
    code.label("rt_json_collection");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(80);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.load_ptr_disp32(RAX, RSI, 8);
    code.store(-56, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-64, RAX);

    // The opening bracket.
    code.load(RDI, -8);
    code.cmp_imm32(RDI, TAG_DICT as i32);
    code.jcc(CC_E, "jc_open_object");
    code.mov_data_address(RAX, open_list);
    code.jmp("jc_open_append");
    code.label("jc_open_object");
    code.mov_data_address(RAX, open_dict);
    code.label("jc_open_append");
    code.store(-72, RAX);
    code.load(RDI, -24);
    code.load(RSI, -72);
    code.call("rt_sb_append");

    code.label("jc_loop");
    code.load(RCX, -64);
    code.load(RDX, -56);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jc_done");
    // A separator between members.
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "jc_no_comma");
    code.load(RDI, -24);
    code.mov_data_address(RSI, comma);
    code.call("rt_sb_append");
    code.label("jc_no_comma");
    // The indented form puts each member on its own line.
    code.load(R8, -40);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "jc_no_pad");
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.add_imm8(RSI, 1);
    code.call("rt_json_pad");
    code.label("jc_no_pad");

    code.load(RDI, -8);
    code.cmp_imm32(RDI, TAG_DICT as i32);
    code.jcc(CC_E, "jc_dict_item");

    // An array member: one `{ tag, word }` pair.
    code.load(RCX, -64);
    code.shl_imm(RCX, 4);
    code.add_imm8(RCX, 16);
    code.load(RDX, -16);
    code.add_rr(RDX, RCX);
    code.load_ptr_disp32(RDI, RDX, 0);
    code.load_ptr_disp32(RSI, RDX, 8);
    code.load(RDX, -24);
    code.load(RCX, -32);
    code.add_imm8(RCX, 1);
    code.load(R8, -40);
    code.call("rt_json_value");
    code.jmp("jc_next");

    // An object member: the key as a string, then the value.
    code.label("jc_dict_item");
    code.load(RCX, -64);
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 16);
    code.load(RDX, -16);
    code.add_rr(RDX, RCX);
    code.store(-80, RDX);
    code.load(RDI, -24);
    code.load_ptr_disp32(RSI, RDX, 8);
    code.call("rt_json_append_string");
    // `": "` when indented, `":"` otherwise.
    code.load(RDI, -24);
    code.load(R8, -40);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "jc_colon_plain");
    code.mov_data_address(RSI, colon_spaced);
    code.jmp("jc_colon_append");
    code.label("jc_colon_plain");
    code.mov_data_address(RSI, colon);
    code.label("jc_colon_append");
    code.call("rt_sb_append");
    code.load(RDX, -80);
    code.load_ptr_disp32(RDI, RDX, 16);
    code.load_ptr_disp32(RSI, RDX, 24);
    code.load(RDX, -24);
    code.load(RCX, -32);
    code.add_imm8(RCX, 1);
    code.load(R8, -40);
    code.call("rt_json_value");

    code.label("jc_next");
    code.load(RCX, -64);
    code.inc(RCX);
    code.store(-64, RCX);
    code.jmp("jc_loop");

    code.label("jc_done");
    // An empty collection stays on one line, so the closing pad needs members.
    code.load(R8, -40);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "jc_close");
    code.load(RCX, -56);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "jc_close");
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.call("rt_json_pad");
    code.label("jc_close");
    code.load(RDI, -8);
    code.cmp_imm32(RDI, TAG_DICT as i32);
    code.jcc(CC_E, "jc_close_object");
    code.mov_data_address(RAX, close_list);
    code.jmp("jc_close_append");
    code.label("jc_close_object");
    code.mov_data_address(RAX, close_dict);
    code.label("jc_close_append");
    code.store(-72, RAX);
    code.load(RDI, -24);
    code.load(RSI, -72);
    code.call("rt_sb_append");
    code.leave();
    code.ret();
}

/// `rt_json_pad`: `rdi` the builder, `rsi` the depth; a newline and two spaces
/// per level.
fn emit_pad(code: &mut Code, newline: u32, indent: u32) {
    code.label("rt_json_pad");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load(RDI, -8);
    code.mov_data_address(RSI, newline);
    code.call("rt_sb_append");
    code.mov_imm32_zero(RAX, 0);
    code.store(-24, RAX);
    code.label("jp_loop");
    code.load(RCX, -24);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jp_done");
    code.load(RDI, -8);
    code.mov_data_address(RSI, indent);
    code.call("rt_sb_append");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("jp_loop");
    code.label("jp_done");
    code.leave();
    code.ret();
}

/// `rt_json_append_string`: `rdi` the builder, `rsi` the string; the quoted,
/// escaped form. Bytes below 0x20 that have no short escape become `\u00XX`.
#[allow(clippy::too_many_arguments)]
fn emit_append_string(
    code: &mut Code,
    data: &mut Data,
    quote: u32,
    back: u32,
    quote_esc: u32,
    escape_n: u32,
    escape_r: u32,
    escape_t: u32,
    escape_b: u32,
    escape_f: u32,
) {
    let _ = data;
    code.label("rt_json_append_string");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    // A one-byte string descriptor and the six-byte `\u00XX` one.
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-40, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.load(RDI, -8);
    code.mov_data_address(RSI, quote);
    code.call("rt_sb_append");
    code.load(RAX, -16);
    code.load_ptr(RDX, RAX);
    code.store(-32, RDX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-24, RAX);

    code.label("js_loop");
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "js_done");
    code.load(RAX, -16);
    code.add_imm8(RAX, 8);
    code.load_byte_index(RDX, RAX, RCX);
    for (byte, label) in [
        (b'"' as i32, "js_quote"),
        (b'\\' as i32, "js_back"),
        (0x0A, "js_nl"),
        (0x0D, "js_cr"),
        (0x09, "js_tab"),
        (0x08, "js_bs"),
        (0x0C, "js_ff"),
    ] {
        code.cmp_imm32(RDX, byte);
        code.jcc(CC_E, label);
    }
    code.cmp_imm32(RDX, 0x20);
    code.jcc(CC_AE, "js_plain");
    code.jmp("js_control");

    for (label, escaped) in [
        ("js_quote", quote_esc),
        ("js_back", back),
        ("js_nl", escape_n),
        ("js_cr", escape_r),
        ("js_tab", escape_t),
        ("js_bs", escape_b),
        ("js_ff", escape_f),
    ] {
        code.label(label);
        code.load(RDI, -8);
        code.mov_data_address(RSI, escaped);
        code.call("rt_sb_append");
        code.jmp("js_next");
    }

    code.label("js_plain");
    code.load(RAX, -40);
    code.mov_imm32(RCX, 1);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -24);
    code.load(RAX, -16);
    code.add_imm8(RAX, 8);
    code.load_byte_index(RDX, RAX, RCX);
    code.mov_rr(RCX, RDX);
    code.load(RAX, -40);
    code.add_imm8(RAX, 8);
    code.store_byte(RAX, RCX);
    code.load(RDI, -8);
    code.load(RSI, -40);
    code.call("rt_sb_append");
    code.jmp("js_next");

    code.label("js_control");
    // `\u00XX`: the four fixed bytes, then two hex digits.
    code.load(RAX, -48);
    code.mov_imm32(RCX, 6);
    code.store_ptr(RAX, RCX);
    code.load(RAX, -48);
    code.add_imm8(RAX, 8);
    code.mov_imm32(RCX, b'\\' as i32);
    code.store_byte(RAX, RCX);
    code.add_imm8(RAX, 1);
    code.mov_imm32(RCX, b'u' as i32);
    code.store_byte(RAX, RCX);
    code.add_imm8(RAX, 1);
    code.mov_imm32(RCX, b'0' as i32);
    code.store_byte(RAX, RCX);
    code.add_imm8(RAX, 1);
    code.store_byte(RAX, RCX);
    // High nibble.
    code.load(RCX, -24);
    code.load(RAX, -16);
    code.add_imm8(RAX, 8);
    code.load_byte_index(RDI, RAX, RCX);
    code.shr_imm(RDI, 4);
    code.call("rt_json_hex");
    code.mov_rr(RCX, RAX);
    code.load(RAX, -48);
    code.add_imm8(RAX, 12);
    code.store_byte(RAX, RCX);
    // Low nibble.
    code.load(RCX, -24);
    code.load(RAX, -16);
    code.add_imm8(RAX, 8);
    code.load_byte_index(RDI, RAX, RCX);
    code.and_imm32(RDI, 0xF);
    code.call("rt_json_hex");
    code.mov_rr(RCX, RAX);
    code.load(RAX, -48);
    code.add_imm8(RAX, 13);
    code.store_byte(RAX, RCX);
    code.load(RDI, -8);
    code.load(RSI, -48);
    code.call("rt_sb_append");

    code.label("js_next");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("js_loop");

    code.label("js_done");
    code.load(RDI, -8);
    code.mov_data_address(RSI, quote);
    code.call("rt_sb_append");
    code.leave();
    code.ret();
}

/// `rt_json_hex`: `rdi` a nibble, the digit's byte in `rax`.
fn emit_hex(code: &mut Code) {
    code.label("rt_json_hex");
    code.cmp_imm32(RDI, 10);
    code.jcc(CC_B, "jx_digit");
    code.mov_rr(RAX, RDI);
    code.add_imm8(RAX, 0x57);
    code.ret();
    code.label("jx_digit");
    code.mov_rr(RAX, RDI);
    code.add_imm8(RAX, 0x30);
    code.ret();
}

/// `rt_json_append_float`: `rdi` the builder, `rsi` the bits. The print form,
/// plus `.0` when it has neither a `.` nor an exponent, so the text reads back
/// as a float.
fn emit_append_float(code: &mut Code, dot_zero: u32) {
    code.label("rt_json_append_float");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load(RAX, -16);
    code.call("rt_str_float");
    code.store(-24, RAX);
    code.load_ptr(RDX, RAX);
    code.store(-32, RDX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-40, RAX);
    code.label("jf_scan");
    code.load(RCX, -40);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jf_plain");
    code.load(RAX, -24);
    code.add_imm8(RAX, 8);
    code.load_byte_index(RDI, RAX, RCX);
    code.cmp_imm32(RDI, b'.' as i32);
    code.jcc(CC_E, "jf_plain");
    code.cmp_imm32(RDI, b'e' as i32);
    code.jcc(CC_E, "jf_plain");
    code.cmp_imm32(RDI, b'E' as i32);
    code.jcc(CC_E, "jf_plain");
    code.load(RCX, -40);
    code.inc(RCX);
    code.store(-40, RCX);
    code.jmp("jf_scan");
    code.label("jf_plain");
    code.load(RDI, -8);
    code.load(RSI, -24);
    code.call("rt_sb_append");
    // The scan ends on the first matching byte, or at the end; only the
    // latter needs the `.0`, and the flags from `cmp_rr` are gone by now, so
    // the position tells the two apart.
    code.load(RCX, -40);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_B, "jf_done");
    code.load(RDI, -8);
    code.mov_data_address(RSI, dot_zero);
    code.call("rt_sb_append");
    code.label("jf_done");
    code.leave();
    code.ret();
}

/// `rt_json_raise_function` / `rt_json_raise_object`: the interpreter's
/// `E133`, raised without its line clause.
fn emit_raise(code: &mut Code, identity: u32, function_message: u32, object_message: u32) {
    code.label("rt_json_raise_function");
    code.mov_data_address(RAX, function_message);
    code.jmp("rt_json_raise_common");
    code.label("rt_json_raise_object");
    code.mov_data_address(RAX, object_message);
    code.label("rt_json_raise_common");
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_json_get`: `rdi` a dict descriptor, `rsi` a key string; the address of
/// the value's `{ tag, word }` pair in `rax`, or zero when the key is absent.
fn emit_get(code: &mut Code) {
    code.label("rt_json_get");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_imm32_zero(RAX, 0);
    code.store(-24, RAX);
    code.label("jg_loop");
    code.load(RCX, -24);
    code.load(RDX, -8);
    code.load_ptr_disp32(RDX, RDX, 8);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "jg_missing");
    // A dict pair is `[key_tag, key, value_tag, value]`, so the value's
    // `{ tag, word }` pair starts sixteen bytes into it.
    code.shl_imm(RCX, 5);
    code.add_imm8(RCX, 32);
    code.load(RDX, -8);
    code.add_rr(RDX, RCX);
    code.store(-32, RDX);
    code.load_ptr_disp32(RAX, RDX, -8);
    code.load(RCX, -16);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "jg_found");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("jg_loop");
    code.label("jg_found");
    code.load(RAX, -32);
    code.leave();
    code.ret();
    code.label("jg_missing");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}
