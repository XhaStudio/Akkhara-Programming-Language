//! A value read out of a collection that holds more than one kind.
//!
//! The descriptor already stores a `{ tag, word }` pair beside every element,
//! so the reader keeps the address of that pair instead of guessing a kind:
//! printing, `str`, `len`, indexing and equality all dispatch on the stored
//! tag. This module holds the pieces that build such a pair and the ones that
//! run an operator over two tags, so arithmetic, ordering, `sum` and `sort`
//! answer from the values themselves.
//!
//! When the two tags cannot be used together the routine raises the value
//! model's own sentence -- `E040` for arithmetic, `E042` for ordering, the
//! no-line `E110` for `sum`, and the `E110` with the call's line for `sort` --
//! as a pending error through `rt_raise_panic`, so a catch clause takes it
//! like any other panic. The sentence is built at run time because the kind
//! names are only known then.

use super::value::{
    TAG_BOOL, TAG_DICT, TAG_FLOAT, TAG_FUNCTION, TAG_INT, TAG_LIST, TAG_NULL, TAG_OBJECT,
    TAG_SET, TAG_STR, TAG_TUPLE,
};
use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};
use crate::shared::errors::{KIND_BOOL_MM, KIND_FLOAT_MM, KIND_INT_MM, KIND_STR_MM};

/// The interned text every routine here needs.
struct Text {
    e040_prefix: u32,
    e042_prefix: u32,
    line_mid: u32,
    and_mid: u32,
    ku_mid: u32,
    e040_suffix: u32,
    e042_open: u32,
    e042_close: u32,
    /// The five arithmetic words: ပေါင်း, နှတ်, မြှောက်, စား, ကြွင်းကိန်းရှာ.
    op_names: [u32; 5],
    /// The ordering operators that can fail: `<`, `<=`, `>`, `>=`.
    cmp_ops: [u32; 4],
    kind_int: u32,
    kind_float: u32,
    kind_bool: u32,
    kind_str: u32,
    kind_list: u32,
    kind_tuple: u32,
    kind_set: u32,
    kind_dict: u32,
    kind_object: u32,
    kind_null: u32,
    kind_function: u32,
    kind_unknown: u32,
    /// `E036 လိုင်း `, `E037 လိုင်း `, `E038 လိုင်း `, `E039 လိုင်း `.
    zero_prefix: [u32; 4],
    zero_suffix_div: u32,
    zero_suffix_rem: u32,
    sum_prefix: u32,
    sum_suffix: u32,
    sort_prefix: u32,
    sort_head: u32,
    sort_and: u32,
    e040: u32,
    e042: u32,
    e110: u32,
    /// `E043`'s condition sentence, whose kind name is known at run time.
    e043_prefix: u32,
    e043_mid: u32,
    e043_suffix: u32,
    e043: u32,
    /// `E103`'s sentence pieces: a typed declaration whose value has the
    /// wrong kind. Built at run time because the kind name is only known then.
    e103_prefix: u32,
    e103_open: u32,
    e103_mid: u32,
    e103_expect: u32,
    e103_suffix: u32,
    e103: u32,
    zero: [u32; 4],
}

impl Text {
    fn new(data: &mut Data) -> Text {
        Text {
            e040_prefix: data.intern("E040 လိုင်း "),
            e042_prefix: data.intern("E042 လိုင်း "),
            line_mid: data.intern(" တွင် "),
            and_mid: data.intern(" နှင့် "),
            ku_mid: data.intern(" ကို "),
            e040_suffix: data.intern("၍မရပါ။"),
            e042_open: data.intern(" ကို \""),
            e042_close: data.intern("\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။"),
            op_names: [
                data.intern("ပေါင်း"),
                data.intern("နှတ်"),
                data.intern("မြှောက်"),
                data.intern("စား"),
                data.intern("ကြွင်းကိန်းရှာ"),
            ],
            cmp_ops: [
                data.intern("<"),
                data.intern("<="),
                data.intern(">"),
                data.intern(">="),
            ],
            kind_int: data.intern(KIND_INT_MM),
            kind_float: data.intern(KIND_FLOAT_MM),
            kind_bool: data.intern(KIND_BOOL_MM),
            kind_str: data.intern(KIND_STR_MM),
            kind_list: data.intern("စာရင်း"),
            kind_tuple: data.intern("အစု"),
            kind_set: data.intern("အုပ်စု"),
            kind_dict: data.intern("အဘိဓာန်"),
            kind_object: data.intern("class object"),
            kind_null: data.intern("null"),
            kind_function: data.intern("function"),
            kind_unknown: data.intern("အမျိုးမျိုးသော တန်ဖိုး"),
            zero_prefix: [
                data.intern("E036 လိုင်း "),
                data.intern("E037 လိုင်း "),
                data.intern("E038 လိုင်း "),
                data.intern("E039 လိုင်း "),
            ],
            zero_suffix_div: data.intern(" တွင် သုညဖြင့် စား၍မရပါ။"),
            zero_suffix_rem: data.intern(" တွင် သုညဖြင့် ကြွင်းကိန်းရှာ၍မရပါ။"),
            sum_prefix: data.intern("E110 sum() ကိန်းများ လိုအပ်ပါသည်၊ "),
            sum_suffix: data.intern(" ရပါသည်"),
            sort_prefix: data.intern("E110 လိုင်း "),
            sort_head: data.intern("sort() can only compare numbers or strings, got "),
            sort_and: data.intern(" and "),
            e040: data.intern("E040"),
            e042: data.intern("E042"),
            e110: data.intern("E110"),
            e043_prefix: data.intern("E043 လိုင်း "),
            e043_mid: data.intern(" တွင် "),
            e043_suffix: data.intern(" တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။"),
            e043: data.intern("E043"),
            e103_prefix: data.intern("E103 လိုင်း "),
            e103_open: data.intern(" ကို \""),
            e103_mid: data.intern("\" သို့ သတ်မှတ်၍မရပါ (:"),
            e103_expect: data.intern(" ဟု ကြေညာထားသဖြင့် တန်ဖိုးသည် "),
            e103_suffix: data.intern(" ဖြစ်ရပါမည်)။"),
            e103: data.intern("E103"),
            zero: [
                data.intern("E036"),
                data.intern("E037"),
                data.intern("E038"),
                data.intern("E039"),
            ],
        }
    }
}

/// The builder sits at `rbp - 72`: capacity, length and block pointer, the
/// shape `rt_sb_*` reads. The arguments live below it, at `rbp - 8` .. `- 48`.
const BUILDER: i8 = -72;

/// Emit every dynamic helper the code generator can call.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let text = Text::new(data);
    emit_pair_make(code);
    emit_kind_name(code, &text);
    emit_condition_err(code, &text);
    emit_neg(code, &text);
    emit_zero(code, &text);
    emit_e040(code, &text);
    emit_e042(code, &text);
    emit_e110_sum(code, &text);
    emit_e110_sort(code, &text);
    emit_pair_arith(code, &text);
    emit_compare(code, &text);
    emit_sum(code, &text);
    emit_sort(code);
    emit_sort_cmp(code, &text);
    emit_decl_err(code, &text);
    emit_e110_builtin(code, &text);
}

/// `rt_pair_make`: `rdi` is the tag and `rax` the word; the answer in `rax` is
/// a fresh 16-byte `{ tag, word }` pair, the shape an element of a
/// heterogeneous collection stores and every dynamic read points at.
fn emit_pair_make(code: &mut Code) {
    code.label("rt_pair_make");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.leave();
    code.ret();
}

/// The frame every message builder uses: `size` bytes, with the string
/// builder at [`BUILDER`] already initialised.
fn begin(code: &mut Code, size: u32) {
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(size);
}

/// Start the builder in the frame.
fn init_builder(code: &mut Code) {
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_init");
}

/// Append the interned text `piece` to the builder.
fn append(code: &mut Code, piece: u32) {
    code.lea_disp8(RDI, RBP, BUILDER);
    code.mov_data_address(RSI, piece);
    code.call("rt_sb_append");
}

/// Append the descriptor in `rax`.
fn append_text(code: &mut Code) {
    code.mov_rr(RSI, RAX);
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_append");
}

/// Append the line number in the frame slot `slot` as its decimal text.
fn append_line(code: &mut Code, slot: i32) {
    code.load(RAX, slot);
    code.call("rt_str_int");
    append_text(code);
}

/// Finish the message: `rax` is a fresh string and the routine returns.
fn finish(code: &mut Code) {
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
}

/// `rt_dyn_kind_name`: `rdi` is a tag; `rax` is the Myanmar name the value
/// model uses for a value of that kind.
fn emit_kind_name(code: &mut Code, text: &Text) {
    code.label("rt_dyn_kind_name");
    let names = [
        (TAG_INT, text.kind_int),
        (TAG_FLOAT, text.kind_float),
        (TAG_BOOL, text.kind_bool),
        (1, text.kind_bool),
        (2, text.kind_bool),
        (TAG_STR, text.kind_str),
        (TAG_LIST, text.kind_list),
        (TAG_TUPLE, text.kind_tuple),
        (TAG_SET, text.kind_set),
        (TAG_DICT, text.kind_dict),
        (TAG_OBJECT, text.kind_object),
        (TAG_NULL, text.kind_null),
        (TAG_FUNCTION, text.kind_function),
    ];
    for (tag, name) in names {
        let next = format!("dyn_kind_next_{tag}");
        code.cmp_imm32(RDI, tag as i32);
        code.jcc(CC_NE, &next);
        code.mov_data_address(RAX, name);
        code.ret();
        code.label(&next);
    }
    code.mov_data_address(RAX, text.kind_unknown);
    code.ret();
}

/// `rt_dyn_condition_err`: `rdi` the tag of a non-bool condition and `rsi`
/// the condition's line. Raises the value model's `E043` sentence with the
/// kind name, so a clause for `E043` catches it.
fn emit_condition_err(code: &mut Code, text: &Text) {
    code.label("rt_dyn_condition_err");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    init_builder(code);
    append(code, text.e043_prefix);
    append_line(code, -16);
    append(code, text.e043_mid);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.e043_suffix);
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_finish");
    raise(code, text.e043);
}

/// `rt_dyn_neg`: `rdi` the tag of the value to negate, `rsi` its word and
/// `rdx` the operator's line; `rax` is a fresh `{ tag, word }` pair, an int
/// negated or a float with its sign bit flipped. Any other tag raises the
/// value model's `E040` with the line and the kind name, so a clause for
/// `E040` catches it.
fn emit_neg(code: &mut Code, text: &Text) {
    code.label("rt_dyn_neg");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load(RCX, -8);
    code.cmp_imm32(RCX, TAG_INT as i32);
    code.jcc(CC_E, "dn_int");
    code.cmp_imm32(RCX, TAG_FLOAT as i32);
    code.jcc(CC_E, "dn_float");
    code.jmp("dn_type_error");
    code.label("dn_int");
    code.load(RAX, -16);
    code.neg(RAX);
    code.mov_imm32(RDI, TAG_INT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("dn_float");
    code.load(RAX, -16);
    code.mov_imm64(RCX, 0x8000_0000_0000_0000);
    code.xor_rr(RAX, RCX);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("dn_type_error");
    init_builder(code);
    append(code, text.e040_prefix);
    append_line(code, -24);
    append(code, text.line_mid);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.ku_mid);
    append(code, text.op_names[1]);
    append(code, text.e040_suffix);
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_finish");
    raise(code, text.e040);
}

/// `rt_dyn_zero`: `rdi` picks the code (0 `E036`, 1 `E037`, 2 `E038`,
/// 3 `E039`) and `rsi` is the line; `rax` is the sentence.
fn emit_zero(code: &mut Code, text: &Text) {
    code.label("rt_dyn_zero");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    init_builder(code);
    let prefix_done = "dyn_zero_prefix_done";
    for (index, prefix) in text.zero_prefix.iter().enumerate() {
        let next = format!("dyn_zero_prefix_next_{index}");
        code.load(RCX, -8);
        code.cmp_imm32(RCX, index as i32);
        code.jcc(CC_NE, &next);
        append(code, *prefix);
        code.jmp(prefix_done);
        code.label(&next);
    }
    code.label(prefix_done);
    append_line(code, -16);
    let suffix_done = "dyn_zero_suffix_done";
    for (index, suffix) in [
        text.zero_suffix_div,
        text.zero_suffix_div,
        text.zero_suffix_rem,
        text.zero_suffix_rem,
    ]
    .iter()
    .enumerate()
    {
        let next = format!("dyn_zero_suffix_next_{index}");
        code.load(RCX, -8);
        code.cmp_imm32(RCX, index as i32);
        code.jcc(CC_NE, &next);
        append(code, *suffix);
        code.jmp(suffix_done);
        code.label(&next);
    }
    code.label(suffix_done);
    finish(code);
}

/// `rt_dyn_e040`: `rdi`/`rsi` the two tags, `rdx` the operator (0 `+`, 1 `-`,
/// 2 `*`, 3 `/`, 4 `%`) and `rcx` the line; `rax` is the value model's
/// arithmetic sentence.
fn emit_e040(code: &mut Code, text: &Text) {
    code.label("rt_dyn_e040");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    init_builder(code);
    append(code, text.e040_prefix);
    append_line(code, -32);
    append(code, text.line_mid);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.and_mid);
    code.load(RDI, -16);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.ku_mid);
    let op_done = "dyn_e040_op_done";
    for (index, name) in text.op_names.iter().enumerate() {
        let next = format!("dyn_e040_op_next_{index}");
        code.load(RCX, -24);
        code.cmp_imm32(RCX, index as i32);
        code.jcc(CC_NE, &next);
        append(code, *name);
        code.jmp(op_done);
        code.label(&next);
    }
    code.label(op_done);
    append(code, text.e040_suffix);
    finish(code);
}

/// `rt_dyn_e042`: `rdi`/`rsi` the two tags, `rdx` the operator index (0 for
/// `<`, 1 `<=`, 2 `>`, 3 `>=`) and `rcx` the line; `rax` is the value model's
/// ordering sentence.
fn emit_e042(code: &mut Code, text: &Text) {
    code.label("rt_dyn_e042");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    init_builder(code);
    append(code, text.e042_prefix);
    append_line(code, -32);
    append(code, text.line_mid);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.and_mid);
    code.load(RDI, -16);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.e042_open);
    let op_done = "dyn_e042_op_done";
    for (index, name) in text.cmp_ops.iter().enumerate() {
        let next = format!("dyn_e042_op_next_{index}");
        code.load(RCX, -24);
        code.cmp_imm32(RCX, index as i32);
        code.jcc(CC_NE, &next);
        append(code, *name);
        code.jmp(op_done);
        code.label(&next);
    }
    code.label(op_done);
    append(code, text.e042_close);
    finish(code);
}

/// `rt_dyn_e110_sum`: `rdi` the tag of the element that is not a number;
/// `rax` is the value model's `sum()` sentence, without a line.
fn emit_e110_sum(code: &mut Code, text: &Text) {
    code.label("rt_dyn_e110_sum");
    begin(code, 96);
    code.store(-8, RDI);
    init_builder(code);
    append(code, text.sum_prefix);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.sum_suffix);
    finish(code);
}

/// `rt_e110_builtin`: `rdi` the interned text before the kind name, `rsi`
/// the text after it and `rdx` the argument's tag. Raises the value model's
/// `E110` sentence for a builtin given a value of the wrong kind.
fn emit_e110_builtin(code: &mut Code, text: &Text) {
    code.label("rt_e110_builtin");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    init_builder(code);
    code.load(RAX, -8);
    append_text(code);
    code.load(RDI, -24);
    code.call("rt_dyn_kind_name");
    append_text(code);
    code.load(RAX, -16);
    append_text(code);
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_finish");
    raise(code, text.e110);
}

/// `rt_dyn_decl_err`: `rdi` the tag of the value a typed declaration holds,
/// `rsi` the declared name, `rdx` the declared type, `rcx` the type's
/// expectation phrase and `r8` the line. Raises the value model's `E103`
/// sentence, so a clause for `E103` catches it and an uncaught one reports
/// the same text the interpreter writes.
fn emit_decl_err(code: &mut Code, text: &Text) {
    code.label("rt_dyn_decl_err");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    init_builder(code);
    append(code, text.e103_prefix);
    append_line(code, -40);
    append(code, text.line_mid);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.e103_open);
    code.load(RAX, -16);
    append_text(code);
    append(code, text.e103_mid);
    code.load(RAX, -24);
    append_text(code);
    append(code, text.e103_expect);
    code.load(RAX, -32);
    append_text(code);
    append(code, text.e103_suffix);
    code.lea_disp8(RDI, RBP, BUILDER);
    code.call("rt_sb_finish");
    raise(code, text.e103);
}

/// `rt_dyn_e110_sort`: `rdi`/`rsi` the two tags `sort` cannot compare and
/// `rdx` the call's line; `rax` is the value model's `sort()` sentence.
fn emit_e110_sort(code: &mut Code, text: &Text) {
    code.label("rt_dyn_e110_sort");
    begin(code, 96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    init_builder(code);
    append(code, text.sort_prefix);
    append_line(code, -24);
    append(code, text.line_mid);
    append(code, text.sort_head);
    code.load(RDI, -8);
    code.call("rt_dyn_kind_name");
    append_text(code);
    append(code, text.sort_and);
    code.load(RDI, -16);
    code.call("rt_dyn_kind_name");
    append_text(code);
    finish(code);
}

/// Raise the message in `rax` with `identity` and leave the routine with 0.
fn raise(code: &mut Code, identity: u32) {
    code.mov_data_address(RCX, identity);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_dyn_arith`: `rdi` the operator (0 `+`, 1 `-`, 2 `*`, 3 `/`, 4 `%`),
/// `rsi`/`rdx` the left tag and word, `rcx`/`r8` the right ones and `r9` the
/// line. The answer in `rax` is a fresh `{ tag, word }` pair. Two texts join
/// with `+`; two numbers promote to a double when either is one (a `/` always
/// answers a float, as the value model does); any other pair raises `E040`.
fn emit_pair_arith(code: &mut Code, text: &Text) {
    code.label("rt_dyn_arith");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(80);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    // Two texts: only `+` joins them.
    for slot in [-16, -32] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_STR as i32);
        code.jcc(CC_E, "da_string");
    }
    code.jmp("da_numeric");
    code.label("da_string");
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 0);
    code.jcc(CC_NE, "da_type_error");
    for slot in [-16, -32] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_STR as i32);
        code.jcc(CC_NE, "da_type_error");
    }
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.call("rt_concat_str");
    code.mov_rr(RDX, RAX);
    code.mov_imm32(RDI, TAG_STR as i32);
    code.jmp("da_pair");

    code.label("da_numeric");
    // Both tags must name a number.
    for (slot, ok) in [(-16, "da_left_ok"), (-32, "da_right_ok")] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_INT as i32);
        code.jcc(CC_E, ok);
        code.cmp_imm32(RCX, TAG_FLOAT as i32);
        code.jcc(CC_NE, "da_type_error");
        code.label(ok);
    }
    // A zero divisor is `E036`/`E038` for two ints and `E037`/`E039` when a
    // float is involved, before the operation runs.
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 3);
    code.jcc(CC_E, "da_zero_div");
    code.cmp_imm32(RCX, 4);
    code.jcc(CC_E, "da_zero_rem");
    code.jmp("da_operate");

    code.label("da_zero_div");
    code.load(RCX, -32);
    code.cmp_imm32(RCX, TAG_FLOAT as i32);
    code.jcc(CC_E, "da_zero_div_float");
    code.load(RCX, -40);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "da_operate");
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -48);
    code.call("rt_dyn_zero");
    raise(code, text.zero[0]);
    code.label("da_zero_div_float");
    code.load(RCX, -40);
    code.shl_imm(RCX, 1);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "da_operate");
    code.mov_imm32_zero(RDI, 1);
    code.load(RSI, -48);
    code.call("rt_dyn_zero");
    raise(code, text.zero[1]);

    code.label("da_zero_rem");
    code.load(RCX, -32);
    code.cmp_imm32(RCX, TAG_FLOAT as i32);
    code.jcc(CC_E, "da_zero_rem_float");
    code.load(RCX, -40);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "da_operate");
    code.mov_imm32_zero(RDI, 2);
    code.load(RSI, -48);
    code.call("rt_dyn_zero");
    raise(code, text.zero[2]);
    code.label("da_zero_rem_float");
    code.load(RCX, -40);
    code.shl_imm(RCX, 1);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "da_operate");
    code.mov_imm32_zero(RDI, 3);
    code.load(RSI, -48);
    code.call("rt_dyn_zero");
    raise(code, text.zero[3]);

    code.label("da_operate");
    // `%` of two ints stays an int; `/` is always a float; `+ - *` stay an int
    // for two ints and promote otherwise.
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 4);
    code.jcc(CC_E, "da_remainder");
    code.cmp_imm32(RCX, 3);
    code.jcc(CC_E, "da_float_operands");
    for slot in [-16, -32] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_FLOAT as i32);
        code.jcc(CC_E, "da_float_operands");
    }
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.load(RDX, -8);
    code.cmp_imm32(RDX, 0);
    code.jcc(CC_NE, "da_int_sub");
    code.add_rr(RAX, RCX);
    code.jmp("da_int_pair");
    code.label("da_int_sub");
    code.cmp_imm32(RDX, 1);
    code.jcc(CC_NE, "da_int_mul");
    code.sub_rr(RAX, RCX);
    code.jmp("da_int_pair");
    code.label("da_int_mul");
    code.imul_rr(RAX, RCX);
    code.label("da_int_pair");
    code.mov_imm32(RDI, TAG_INT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();

    code.label("da_remainder");
    // `rem_euclid`: `rdx = a % b`, then made non-negative.
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.cqo();
    code.idiv(RCX);
    code.test_rr(RDX, RDX);
    code.jcc(CC_NS, "da_rem_done");
    code.mov_rr(R10, RCX);
    code.test_rr(R10, R10);
    code.jcc(CC_NS, "da_rem_add");
    code.neg(R10);
    code.label("da_rem_add");
    code.add_rr(RDX, R10);
    code.label("da_rem_done");
    code.mov_rr(RAX, RDX);
    code.mov_imm32(RDI, TAG_INT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();

    code.label("da_float_operands");
    for (slot, wordslot, xmm, bits, done) in [
        (-16, -24, XMM0, "da_left_bits", "da_left_done"),
        (-32, -40, XMM1, "da_right_bits", "da_right_done"),
    ] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_FLOAT as i32);
        code.jcc(CC_E, bits);
        code.load(RAX, wordslot);
        code.cvtsi2sd(xmm, RAX);
        code.jmp(done);
        code.label(bits);
        code.load(RAX, wordslot);
        code.movq_xmm_gpr(xmm, RAX);
        code.label(done);
    }
    let float_pair = "da_float_pair";
    code.load(RCX, -8);
    for (index, label) in [
        (0, "da_float_add"),
        (1, "da_float_sub"),
        (2, "da_float_mul"),
        (3, "da_float_div"),
    ] {
        let next = format!("da_float_next_{index}");
        code.cmp_imm32(RCX, index);
        code.jcc(CC_NE, &next);
        code.jmp(label);
        code.label(&next);
    }
    // 4 (`%`) with a float: the runtime's own x87 remainder.
    code.movq_gpr_xmm(RAX, XMM0);
    code.movq_gpr_xmm(RCX, XMM1);
    code.call("rt_rem_float");
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("da_float_add");
    code.addsd(XMM0, XMM1);
    code.jmp(float_pair);
    code.label("da_float_sub");
    code.subsd(XMM0, XMM1);
    code.jmp(float_pair);
    code.label("da_float_mul");
    code.mulsd(XMM0, XMM1);
    code.jmp(float_pair);
    code.label("da_float_div");
    code.divsd(XMM0, XMM1);
    code.label(float_pair);
    code.movq_gpr_xmm(RAX, XMM0);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();

    code.label("da_pair");
    code.mov_rr(RAX, RDX);
    code.call("rt_pair_make");
    code.leave();
    code.ret();

    code.label("da_type_error");
    code.load(RDI, -16);
    code.load(RSI, -32);
    code.load(RDX, -8);
    code.load(RCX, -48);
    code.call("rt_dyn_e040");
    raise(code, text.e040);
}

/// `rt_dyn_cmp`: `rdi` the operator (0 `==`, 1 `!=`, 2 `<`, 3 `<=`, 4 `>`,
/// 5 `>=`), `rsi`/`rdx` the left tag and word, `rcx`/`r8` the right ones and
/// `r9` the line. The answer in `rax` is 0 or 1. Equality is the runtime's own
/// rule over the two tags; ordering compares two numbers or two texts, and any
/// other pair raises `E042`.
fn emit_compare(code: &mut Code, text: &Text) {
    code.label("rt_dyn_cmp");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(80);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 1);
    code.jcc(CC_LE, "dc_equality");
    code.jmp("dc_ordering");
    code.label("dc_equality");
    code.load(RDI, -16);
    code.load(RSI, -32);
    code.load(RAX, -24);
    code.load(RDX, -40);
    code.call("rt_value_eq");
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 1);
    code.jcc(CC_NE, "dc_return");
    code.mov_imm32(RCX, 1);
    code.xor_rr(RAX, RCX);
    code.label("dc_return");
    code.leave();
    code.ret();

    code.label("dc_ordering");
    // Two numbers, or two texts, are ordered; anything else is `E042`.
    for (slot, ok) in [(-16, "dc_left_number"), (-32, "dc_right_number")] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_INT as i32);
        code.jcc(CC_E, ok);
        code.cmp_imm32(RCX, TAG_FLOAT as i32);
        code.jcc(CC_NE, "dc_maybe_text");
        code.label(ok);
    }
    code.jmp("dc_numbers");
    code.label("dc_maybe_text");
    for slot in [-16, -32] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_STR as i32);
        code.jcc(CC_NE, "dc_type_error");
    }
    code.load(RAX, -24);
    code.load(RCX, -40);
    code.call("rt_cmp_str");
    for (op, signed, _) in [(2, CC_L, CC_B), (3, CC_LE, CC_BE), (4, CC_G, CC_A), (5, CC_GE, CC_AE)] {
        let next = format!("dc_text_next_{op}");
        let done = "dc_text_done";
        code.load(RDX, -8);
        code.cmp_imm32(RDX, op);
        code.jcc(CC_NE, &next);
        code.cmp_imm8(RAX, 0);
        code.setcc(signed);
        code.jmp(done);
        code.label(&next);
    }
    code.label("dc_text_done");
    code.leave();
    code.ret();

    code.label("dc_numbers");
    for (slot, wordslot, xmm, bits, done) in [
        (-16, -24, XMM0, "dc_left_bits", "dc_left_done"),
        (-32, -40, XMM1, "dc_right_bits", "dc_right_done"),
    ] {
        code.load(RCX, slot);
        code.cmp_imm32(RCX, TAG_FLOAT as i32);
        code.jcc(CC_E, bits);
        code.load(RAX, wordslot);
        code.cvtsi2sd(xmm, RAX);
        code.jmp(done);
        code.label(bits);
        code.load(RAX, wordslot);
        code.movq_xmm_gpr(xmm, RAX);
        code.label(done);
    }
    for (op, _, unsigned) in [(2, CC_L, CC_B), (3, CC_LE, CC_BE), (4, CC_G, CC_A), (5, CC_GE, CC_AE)] {
        let next = format!("dc_number_next_{op}");
        let done = "dc_number_done";
        code.load(RDX, -8);
        code.cmp_imm32(RDX, op);
        code.jcc(CC_NE, &next);
        code.ucomisd(XMM0, XMM1);
        code.jcc(CC_P, "dc_unordered");
        code.setcc(unsigned);
        code.jmp(done);
        code.label(&next);
    }
    // `==` never reaches here, so the chain always answers.
    code.label("dc_number_done");
    code.leave();
    code.ret();
    code.label("dc_unordered");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();

    code.label("dc_type_error");
    code.load(RDI, -16);
    code.load(RSI, -32);
    code.load(RDX, -8);
    code.sub_imm8(RDX, 2);
    code.load(RCX, -48);
    code.call("rt_dyn_e042");
    raise(code, text.e042);
}

/// Convert the double in `xmm0` to its saturating `as i64`, the cast the value
/// model's `sum` uses for an integer answer. The answer is in `rax`.
fn saturating_int(code: &mut Code) {
    code.ucomisd(XMM0, XMM0);
    code.jcc(CC_P, "dyn_f2i_nan");
    code.mov_imm64(RCX, 0x43E0_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RCX);
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_AE, "dyn_f2i_big");
    code.mov_imm64(RCX, 0xC3E0_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RCX);
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_B, "dyn_f2i_small");
    code.cvttsd2si(RAX, XMM0);
    code.jmp("dyn_f2i_done");
    code.label("dyn_f2i_nan");
    code.mov_imm32_zero(RAX, 0);
    code.jmp("dyn_f2i_done");
    code.label("dyn_f2i_big");
    code.mov_imm64(RAX, i64::MAX as u64);
    code.jmp("dyn_f2i_done");
    code.label("dyn_f2i_small");
    code.mov_imm64(RAX, i64::MIN as u64);
    code.label("dyn_f2i_done");
}

/// `rt_dyn_sum`: `rdi` a list descriptor; `rax` is a fresh pair holding the
/// total. Every number adds as a double, as the value model does, and the
/// answer is an int when every element was one. A non-number raises `E110`.
fn emit_sum(code: &mut Code, text: &Text) {
    code.label("rt_dyn_sum");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.load_ptr_disp32(RCX, RDI, 8);
    code.store(-16, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-24, RCX);
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.xorpd(XMM0, XMM0);
    code.label("dyn_sum_loop");
    code.load(RCX, -24);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "dyn_sum_done");
    code.load(R10, -8);
    code.mov_rr(RDX, RCX);
    code.shl_imm(RDX, 4);
    code.add_imm8(RDX, 16);
    code.add_rr(RDX, R10);
    code.load_ptr(R11, RDX);
    code.load_ptr_disp32(RAX, RDX, 8);
    code.cmp_imm32(R11, TAG_INT as i32);
    code.jcc(CC_E, "dyn_sum_int");
    code.cmp_imm32(R11, TAG_FLOAT as i32);
    code.jcc(CC_E, "dyn_sum_float");
    code.mov_rr(RDI, R11);
    code.call("rt_dyn_e110_sum");
    raise(code, text.e110);
    code.label("dyn_sum_int");
    code.cvtsi2sd(XMM1, RAX);
    code.addsd(XMM0, XMM1);
    code.jmp("dyn_sum_next");
    code.label("dyn_sum_float");
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.movq_xmm_gpr(XMM1, RAX);
    code.addsd(XMM0, XMM1);
    code.label("dyn_sum_next");
    code.load(RCX, -24);
    code.inc(RCX);
    code.store(-24, RCX);
    code.jmp("dyn_sum_loop");
    code.label("dyn_sum_done");
    code.load(RCX, -32);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "dyn_sum_answer_float");
    saturating_int(code);
    code.mov_imm32(RDI, TAG_INT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
    code.label("dyn_sum_answer_float");
    code.movq_gpr_xmm(RAX, XMM0);
    code.mov_imm32(RDI, TAG_FLOAT as i32);
    code.call("rt_pair_make");
    code.leave();
    code.ret();
}

/// `rt_dyn_sort`: `rax` a list descriptor and `rdi` the call's line; the
/// answer in `rax` is a fresh, stably sorted copy. Elements are moved as whole
/// `{ tag, word }` pairs, and the comparison is the tag-aware one; a pair of
/// kinds with no order raises `E110` through `rt_dyn_sort_cmp`.
fn emit_sort(code: &mut Code) {
    code.label("rt_dyn_sort");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RAX);
    code.store(-72, RDI);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-16, RCX);
    code.mov_rr(RDI, RCX);
    code.shl_imm(RDI, 4);
    code.add_imm8(RDI, 16);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.load(RCX, -8);
    code.load_ptr(RDX, RCX);
    code.store_ptr_disp32(RAX, 0, RDX);
    code.load(RDX, -16);
    code.store_ptr_disp32(RAX, 8, RDX);
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.label("dyn_sort_copy");
    code.load(RCX, -32);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "dyn_sort_copied");
    code.load(RAX, -8);
    code.mov_rr(R8, RCX);
    code.shl_imm(R8, 4);
    code.add_imm8(R8, 16);
    code.add_rr(R8, RAX);
    code.load(R9, -24);
    code.mov_rr(R10, RCX);
    code.shl_imm(R10, 4);
    code.add_imm8(R10, 16);
    code.add_rr(R10, R9);
    code.load_ptr(R11, R8);
    code.store_ptr_disp32(R10, 0, R11);
    code.load_ptr_disp32(R11, R8, 8);
    code.store_ptr_disp32(R10, 8, R11);
    code.load(RCX, -32);
    code.inc(RCX);
    code.store(-32, RCX);
    code.jmp("dyn_sort_copy");
    code.label("dyn_sort_copied");
    code.mov_imm32(RCX, 1);
    code.store(-40, RCX);
    code.label("dyn_sort_outer");
    code.load(RCX, -40);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "dyn_sort_done");
    code.store(-48, RCX);
    code.label("dyn_sort_inner");
    code.load(RCX, -48);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "dyn_sort_next");
    code.load(RAX, -24);
    code.mov_rr(R8, RCX);
    code.shl_imm(R8, 4);
    code.add_imm8(R8, 16);
    code.add_rr(R8, RAX);
    code.mov_rr(R9, R8);
    code.sub_imm8(R9, 16);
    code.store(-56, R9);
    code.store(-64, R8);
    code.load_ptr(RDI, R9);
    code.load_ptr_disp32(RSI, R9, 8);
    code.load_ptr(RDX, R8);
    code.load_ptr_disp32(RCX, R8, 8);
    code.load(R8, -72);
    code.call("rt_dyn_sort_cmp");
    code.cmp_imm8(RAX, 0);
    code.jcc(CC_LE, "dyn_sort_next");
    code.load(R9, -56);
    code.load(R8, -64);
    code.load_ptr(R10, R9);
    code.load_ptr_disp32(R11, R9, 8);
    code.load_ptr(RDI, R8);
    code.load_ptr_disp32(RDX, R8, 8);
    code.store_ptr(R9, RDI);
    code.store_ptr_disp32(R9, 8, RDX);
    code.store_ptr(R8, R10);
    code.store_ptr_disp32(R8, 8, R11);
    code.load(RCX, -48);
    code.dec(RCX);
    code.store(-48, RCX);
    code.jmp("dyn_sort_inner");
    code.label("dyn_sort_next");
    code.load(RCX, -40);
    code.inc(RCX);
    code.store(-40, RCX);
    code.jmp("dyn_sort_outer");
    code.label("dyn_sort_done");
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_dyn_sort_cmp`: `rdi`/`rsi` the left tag and word, `rdx`/`rcx` the right
/// ones and `r8` the call's line; `rax` is -1, 0 or 1. Numbers compare as
/// doubles (a NaN pair is equal, as the value model's ordering says), two
/// texts compare by bytes, and any other pair raises `E110` with the line and
/// answers 0 so the caller's pending-error check reports it.
fn emit_sort_cmp(code: &mut Code, text: &Text) {
    code.label("rt_dyn_sort_cmp");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    for (slot, ok) in [(-8, "dsc_left_number"), (-24, "dsc_right_number")] {
        code.load(RDX, slot);
        code.cmp_imm32(RDX, TAG_INT as i32);
        code.jcc(CC_E, ok);
        code.cmp_imm32(RDX, TAG_FLOAT as i32);
        code.jcc(CC_NE, "dsc_maybe_text");
        code.label(ok);
    }
    code.jmp("dsc_numbers");
    code.label("dsc_maybe_text");
    for slot in [-8, -24] {
        code.load(RDX, slot);
        code.cmp_imm32(RDX, TAG_STR as i32);
        code.jcc(CC_NE, "dsc_type_error");
    }
    code.load(RAX, -16);
    code.load(RCX, -32);
    code.call("rt_cmp_str");
    code.leave();
    code.ret();
    code.label("dsc_numbers");
    for (slot, wordslot, xmm, bits, done) in [
        (-8, -16, XMM0, "dsc_left_bits", "dsc_left_done"),
        (-24, -32, XMM1, "dsc_right_bits", "dsc_right_done"),
    ] {
        code.load(RDX, slot);
        code.cmp_imm32(RDX, TAG_FLOAT as i32);
        code.jcc(CC_E, bits);
        code.load(RAX, wordslot);
        code.cvtsi2sd(xmm, RAX);
        code.jmp(done);
        code.label(bits);
        code.load(RAX, wordslot);
        code.movq_xmm_gpr(xmm, RAX);
        code.label(done);
    }
    code.ucomisd(XMM0, XMM1);
    code.jcc(CC_P, "dsc_equal");
    code.jcc(CC_B, "dsc_less");
    code.jcc(CC_A, "dsc_greater");
    code.label("dsc_equal");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("dsc_less");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();
    code.label("dsc_greater");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("dsc_type_error");
    code.load(RDI, -8);
    code.load(RSI, -24);
    code.load(RDX, -40);
    code.call("rt_dyn_e110_sort");
    code.mov_data_address(RCX, text.e110);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}
