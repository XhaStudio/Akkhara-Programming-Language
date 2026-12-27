//! The object layer for compiled programs: the values a class builds and the
//! three libraries hand back (`request`'s response, `server`'s request and
//! response, `App`'s window and widget handles).
//!
//! An object is one heap block of four words:
//!
//! ```text
//!   +0   tag (TAG_OBJECT)
//!   +8   class name descriptor pointer
//!   +16  first field
//!   +24  last field
//! ```
//!
//! A field is one heap block of four words, and the fields form a singly
//! linked list in insertion order -- the order the interpreter's `ObjectValue`
//! keeps, so `Class {a: 1, b: 2}` prints the same way on both engines:
//!
//! ```text
//!   +0   next field (0 at the end)
//!   +8   field name descriptor pointer
//!   +16  value tag
//!   +24  value word
//! ```
//!
//! The name is a string descriptor, `{ length: u64, bytes... }`, exactly the
//! shape every other string value has, so a field name written in Myanmar
//! script is compared byte for byte by `rt_cmp_str` -- no separate table and no
//! code page. `rt_obj_set` appends at the tail (or overwrites a field it finds
//! by name), so the object block itself never moves and a program's `self`
//! pointer stays valid; a field block is 32 bytes because four words is the
//! smallest size the heap's free lists hold.
//!
//! The routines here are the whole object layer:
//!
//! * `rt_obj_new` (`rdi` the class descriptor) -> `rax` a fresh object with no
//!   fields.
//! * `rt_obj_set` (`rdi` object, `rsi` name, `rdx` value tag, `rcx` value word)
//!   -> `rax` the same object.
//! * `rt_obj_get` (`rax` a value word, `rcx` name, `rdx` source line) -> `rax`
//!   a fresh `{tag, word}` pair; a value that is not an object raises `E083`
//!   and a missing field raises `E082`, both with the interpreter's sentence.
//! * `rt_obj_print` (`rdi` object) writes the `repr` form and a newline;
//!   `rt_obj_print_repr` writes the `repr` alone, for a nested value.
//! * `rt_obj_class` (`rdi` object) -> `rax` its class name descriptor.

use crate::backend::x86_64::{
    Code, Data, CC_E, CC_NE, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI,
};
use crate::runtime::value::{
    TAG_BOOL, TAG_DICT, TAG_FALSE, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_NULL, TAG_OBJECT, TAG_SET,
    TAG_STR, TAG_TRUE, TAG_TUPLE,
};

/// The byte offsets of an object's words.
const OBJ_CLASS: i32 = 8;
const OBJ_HEAD: i32 = 16;
const OBJ_TAIL: i32 = 24;

/// The byte offsets of one field block.
const FIELD_NAME: i32 = 8;
const FIELD_TAG: i32 = 16;
const FIELD_WORD: i32 = 24;

/// The size of one object block and of one field block, in bytes.
const OBJ_SIZE: u32 = 32;
const FIELD_SIZE: u32 = 32;

/// The strings the object layer writes or names: the `repr` punctuation, the
/// two error sentences, and the interpreter's Myanmar name for every kind a
/// field read can land on (`type_name_mm` in `crate::value`).
struct Words {
    open: u32,
    colon: u32,
    comma: u32,
    close: u32,
    e082_prefix: u32,
    e082_mid: u32,
    e082_suffix: u32,
    e083_prefix: u32,
    e083_mid: u32,
    e083_suffix: u32,
    identity_082: u32,
    identity_083: u32,
    /// The identity of interpolation's missing self-field, `E059`.
    identity_059: u32,
    /// Type names indexed by the tag list below.
    type_names: [u32; 11],
}

/// The tags `rt_obj_get` names in `E083`, in the order `type_names` holds them.
const TYPE_TAGS: [u64; 11] = [
    TAG_INT, TAG_FLOAT, TAG_BOOL, TAG_TRUE, TAG_FALSE, TAG_STR, TAG_LIST, TAG_TUPLE, TAG_SET,
    TAG_DICT, TAG_NULL,
];

/// Emit the object layer. `data` gains the interned strings the routines quote,
/// so every object sentence is one copy in the image.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let words = Words {
        open: data.intern(" {"),
        colon: data.intern(": "),
        comma: data.intern(", "),
        close: data.intern("}"),
        // `E082` is the interpreter's own sentence for a missing field.
        e082_prefix: data.intern("E082 လိုင်း "),
        e082_mid: data.intern(" တွင် အရာဝတ္ထု ၌ \""),
        e082_suffix: data.intern("\" ဆိုသော အကွက် မရှိပါ။"),
        // `E083` is its sentence for a field read off something that is not one.
        e083_prefix: data.intern("E083 လိုင်း "),
        e083_mid: data.intern(" တွင် "),
        e083_suffix: data.intern(" အပေါ် \"၏\" / \".\" ဖြင့် အကွက် ဖတ်၍မရပါ (Object တစ်ခု ဖြစ်ရပါမည်)။"),
        identity_082: data.intern("E082"),
        identity_083: data.intern("E083"),
        identity_059: data.intern("E059"),
        type_names: [
            data.intern(crate::shared::errors::KIND_INT_MM),
            data.intern(crate::shared::errors::KIND_FLOAT_MM),
            data.intern(crate::shared::errors::KIND_BOOL_MM),
            data.intern(crate::shared::errors::KIND_BOOL_MM),
            data.intern(crate::shared::errors::KIND_BOOL_MM),
            data.intern(crate::shared::errors::KIND_STR_MM),
            data.intern("စာရင်း"),
            data.intern("အစု"),
            data.intern("အုပ်စု"),
            data.intern("အဘိဓာန်"),
            data.intern("null"),
        ],
    };

    emit_new(code, data);
    emit_class(code);
    emit_get(code, &words);
    emit_not_object(code, &words);
    emit_set(code);
    emit_set_dyn(code);
    emit_print(code, &words);
    emit_eq(code);
}

/// `rt_obj_new`: `rdi` is the class name's descriptor, the answer in `rax` a
/// fresh object with that class and no fields.
fn emit_new(code: &mut Code, data: &mut Data) {
    let _ = data;
    code.label("rt_obj_new");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(16);
    code.store(-8, RDI);
    code.mov_imm32(RDI, OBJ_SIZE as i32);
    code.call("rt_alloc");
    code.load(RCX, -8);
    code.mov_imm32(RDX, TAG_OBJECT as i32);
    code.store_ptr(RAX, RDX);
    code.store_ptr_disp32(RAX, OBJ_CLASS, RCX);
    code.mov_imm32_zero(RCX, 0);
    code.store_ptr_disp32(RAX, OBJ_HEAD, RCX);
    code.store_ptr_disp32(RAX, OBJ_TAIL, RCX);
    code.leave();
    code.ret();
}

/// `rt_obj_class`: `rdi` an object, the answer in `rax` its class descriptor.
fn emit_class(code: &mut Code) {
    code.label("rt_obj_class");
    code.load_ptr_disp32(RAX, RDI, OBJ_CLASS);
    code.ret();
}

/// `rt_obj_get`: `rax` the value's word, `rsi` its tag, `rcx` the field name's
/// descriptor and `rdx` the source line. The answer is a fresh pair
/// `{tag, word}`.
///
/// A value whose tag is not `TAG_OBJECT` raises `E083` (the interpreter's
/// sentence, naming that value's kind), and a field the object does not hold
/// raises `E082`. Both are pending errors: the generated code's `CheckError`
/// unwinds them to a `စမ်းရန်`/`ဖမ်းပါ` exactly as it does a raise written at
/// that spot. The tag travels in a register rather than being read from the
/// word, because an int or a float word is not a pointer to dereference.
fn emit_get(code: &mut Code, words: &Words) {
    // A plain read builds its own `E082` sentence on a missing field.
    code.label("rt_obj_get");
    code.mov_imm32_zero(R8, 0);
    code.jmp("obj_get_common");
    // `{အတု <field>}`: same walk, but a missing field is interpolation's
    // `E059`, whose sentence `r8` already holds (it was built at compile
    // time with the literal's line).
    code.label("rt_obj_get_self");
    code.label("obj_get_common");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 value word, -16 value tag, -24 name, -32 line, -40 field pointer,
    // -48 saved pointer, -56 the pair, -64 the kind name, and the message
    // builder at -96 (three words: capacity, length, bytes).
    code.sub_rsp(128);
    code.store(-72, R8);
    code.store(-8, RAX);
    code.store(-16, RSI);
    code.store(-24, RCX);
    code.store(-32, RDX);
    code.load(RAX, -16);
    code.cmp_imm32(RAX, TAG_OBJECT as i32);
    code.jcc(CC_NE, "obj_get_not_object");

    code.load(RDI, -8);
    code.load_ptr_disp32(R10, RDI, OBJ_HEAD);
    code.store(-40, R10);
    code.label("obj_get_loop");
    code.load(R10, -40);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "obj_get_missing");
    code.store(-48, R10);
    code.load_ptr_disp32(RAX, R10, FIELD_NAME);
    code.load(RCX, -24);
    code.call("rt_cmp_str");
    code.load(R10, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "obj_get_next");
    // The field is here: a two-word pair carries its tag beside its word.
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.load(R10, -48);
    code.load_ptr_disp32(RCX, R10, FIELD_TAG);
    code.store_ptr(RAX, RCX);
    code.load_ptr_disp32(RCX, R10, FIELD_WORD);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RAX, -56);
    code.leave();
    code.ret();

    code.label("obj_get_next");
    code.load_ptr(R10, R10);
    code.store(-40, R10);
    code.jmp("obj_get_loop");

    // `E082 လိုင်း N တွင် အရာဝတ္ထု ၌ "<name>" ဆိုသော အကွက် မရှိပါ။`
    code.label("obj_get_missing");
    // A `{အတု <field>}` placeholder brings its own sentence.
    code.load(RAX, -72);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "obj_get_missing_self");
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_init");
    append(code, -96, words.e082_prefix);
    code.load(RAX, -32);
    code.call("rt_str_int");
    append_reg(code, -96, RAX);
    append(code, -96, words.e082_mid);
    append_slot(code, -96, -24);
    append(code, -96, words.e082_suffix);
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_finish");
    code.mov_data_address(RCX, words.identity_082);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();

    code.label("obj_get_missing_self");
    code.load(RAX, -72);
    code.mov_data_address(RCX, words.identity_059);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();

    // `E083 လိုင်း N တွင် <kind> အပေါ် "၏" / "." ဖြင့် အကွက် ဖတ်၍မရပါ ...`
    code.label("obj_get_not_object");
    code.load(RAX, -16);
    code.load(RDX, -32);
    code.call("rt_obj_not_object");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_obj_not_object`: `rax` a value's tag and `rdx` the source line. It
/// raises `E083` naming the tag's kind and returns with the error pending.
/// A field read and a field write share this sentence for a non-object.
fn emit_not_object(code: &mut Code, words: &Words) {
    code.label("rt_obj_not_object");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 tag, -16 line, -64 kind name, and the message builder at -96.
    code.sub_rsp(128);
    code.store(-8, RAX);
    code.store(-16, RDX);
    code.mov_data_address(RCX, words.type_names[0]);
    for (index, tag) in TYPE_TAGS.iter().enumerate() {
        let next = format!("obj_type_{index}_next");
        code.load(RAX, -8);
        code.cmp_imm32(RAX, *tag as i32);
        code.jcc(CC_NE, &next);
        code.mov_data_address(RCX, words.type_names[index]);
        code.jmp("obj_type_done");
        code.label(&next);
    }
    code.label("obj_type_done");
    code.store(-64, RCX);
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_init");
    append(code, -96, words.e083_prefix);
    code.load(RAX, -16);
    code.call("rt_str_int");
    append_reg(code, -96, RAX);
    append(code, -96, words.e083_mid);
    append_slot(code, -96, -64);
    append(code, -96, words.e083_suffix);
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_finish");
    code.mov_data_address(RCX, words.identity_083);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_obj_set`: `rdi` the object, `rsi` the field name's descriptor, `rdx` the
/// value's tag and `rcx` its word. A field already on the object takes the new
/// value; a new one is appended at the tail, so the printed order is the order
/// the program set them.
fn emit_set(code: &mut Code) {
    code.label("rt_obj_set");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 object, -16 name, -24 tag, -32 word, -40 walk pointer.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.load_ptr_disp32(R10, RDI, OBJ_HEAD);
    code.store(-40, R10);
    code.label("obj_set_loop");
    code.load(R10, -40);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "obj_set_append");
    code.store(-48, R10);
    code.load_ptr_disp32(RAX, R10, FIELD_NAME);
    code.load(RCX, -16);
    code.call("rt_cmp_str");
    code.load(R10, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "obj_set_next");
    code.load(RCX, -24);
    code.store_ptr_disp32(R10, FIELD_TAG, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(R10, FIELD_WORD, RCX);
    code.load(RAX, -8);
    code.leave();
    code.ret();

    code.label("obj_set_next");
    code.load_ptr(R10, R10);
    code.store(-40, R10);
    code.jmp("obj_set_loop");

    code.label("obj_set_append");
    code.mov_imm32(RDI, FIELD_SIZE as i32);
    code.call("rt_alloc");
    code.mov_imm32_zero(RCX, 0);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, FIELD_NAME, RCX);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, FIELD_TAG, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, FIELD_WORD, RCX);
    // Link it after the tail, or make it the first field of an empty object.
    code.load(RDI, -8);
    code.load_ptr_disp32(R10, RDI, OBJ_TAIL);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "obj_set_first");
    code.store_ptr_disp32(R10, 0, RAX);
    code.jmp("obj_set_linked");
    code.label("obj_set_first");
    code.store_ptr_disp32(RDI, OBJ_HEAD, RAX);
    code.label("obj_set_linked");
    code.store_ptr_disp32(RDI, OBJ_TAIL, RAX);
    code.mov_rr(RAX, RDI);
    code.leave();
    code.ret();
}

/// `rt_obj_set_dyn`: a field write on a value whose tag is known only at run
/// time. `rdi` the base tag, `rsi` the base word, `rdx` the field name's
/// descriptor, `rcx` the value's tag, `r8` the value's word and `r9` the
/// source line. A tag other than `TAG_OBJECT` raises `E083` and leaves the
/// value alone; otherwise the write goes through `rt_obj_set`.
fn emit_set_dyn(code: &mut Code) {
    code.label("rt_obj_set_dyn");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 value tag, -16 value word.
    code.sub_rsp(16);
    code.store(-8, RCX);
    code.store(-16, R8);
    code.cmp_imm32(RDI, TAG_OBJECT as i32);
    code.jcc(CC_E, "obj_set_dyn_object");
    code.mov_rr(RAX, RDI);
    code.mov_rr(RDX, R9);
    code.call("rt_obj_not_object");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("obj_set_dyn_object");
    code.mov_rr(RDI, RSI);
    code.mov_rr(RSI, RDX);
    code.load(RDX, -8);
    code.load(RCX, -16);
    code.call("rt_obj_set");
    code.leave();
    code.ret();
}

/// The object repr: `rt_obj_append_repr` (`rdi` the builder, `rsi` the
/// object) appends the interpreter's `repr` -- `Class {a: 1, "b": "x"}` --
/// and `rt_obj_to_str` (`rdi` the object) answers that text as a string
/// descriptor. `rt_obj_print_repr` writes it with no newline and
/// `rt_obj_print` adds the statement newline `print` ends with, so printing,
/// `str(object)` and `{object}` interpolation all spell an object the same
/// way.
fn emit_print(code: &mut Code, words: &Words) {
    code.label("rt_obj_append_repr");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 builder, -16 object, -24 field pointer, -32 "a field came before
    // this one", -40 a saved field pointer.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load_ptr_disp32(RAX, RSI, OBJ_CLASS);
    code.mov_rr(RSI, RAX);
    code.load(RDI, -8);
    code.call("rt_sb_append");
    append_literal(code, -8, words.open);
    code.mov_imm32_zero(RCX, 0);
    code.store(-32, RCX);
    code.load(RDI, -16);
    code.load_ptr_disp32(R10, RDI, OBJ_HEAD);
    code.store(-24, R10);
    code.label("obj_repr_loop");
    code.load(R10, -24);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "obj_repr_end");
    code.store(-40, R10);
    code.load(RAX, -32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "obj_repr_first");
    append_literal(code, -8, words.comma);
    code.label("obj_repr_first");
    code.load(R10, -40);
    code.load_ptr_disp32(RAX, R10, FIELD_NAME);
    code.mov_rr(RSI, RAX);
    code.load(RDI, -8);
    code.call("rt_sb_append");
    append_literal(code, -8, words.colon);
    code.load(R10, -40);
    code.load_ptr_disp32(R11, R10, FIELD_TAG);
    code.load_ptr_disp32(RAX, R10, FIELD_WORD);
    code.load(RDI, -8);
    code.mov_imm32(RSI, 1);
    code.call("rt_join_repr");
    code.load(R10, -40);
    code.load_ptr(R10, R10);
    code.store(-24, R10);
    code.mov_imm32(RCX, 1);
    code.store(-32, RCX);
    code.jmp("obj_repr_loop");
    code.label("obj_repr_end");
    append_literal(code, -8, words.close);
    code.leave();
    code.ret();

    code.label("rt_obj_to_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 object, and the builder at -40 (capacity), -32 (length), -24 (bytes).
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_init");
    code.lea_disp8(RDI, RBP, -40);
    code.load(RSI, -8);
    code.call("rt_obj_append_repr");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();

    code.label("rt_obj_print_repr");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.call("rt_obj_to_str");
    code.call("rt_write_str");
    code.leave();
    code.ret();

    code.label("rt_obj_print");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.call("rt_obj_print_repr");
    code.call("rt_write_newline");
    code.leave();
    code.ret();
}

/// `rt_obj_eq`: `rdi` and `rsi` are two objects; the answer in `rax` is 1
/// when their printed forms match, which is the interpreter's structural
/// equality for objects: same class name, same fields in the same order and
/// equal values. Equality across kinds is handled by the caller.
fn emit_eq(code: &mut Code) {
    code.label("rt_obj_eq");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 left object, -16 right object, -24 left text descriptor.
    code.sub_rsp(32);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load(RDI, -8);
    code.call("rt_obj_to_str");
    code.store(-24, RAX);
    code.load(RDI, -16);
    code.call("rt_obj_to_str");
    code.mov_rr(RCX, RAX);
    code.load(RAX, -24);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "obj_eq_yes");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("obj_eq_yes");
    code.mov_imm32_zero(RAX, 1);
    code.leave();
    code.ret();
}

/// Append one interned literal to the builder whose address is in `slot`.
fn append_literal(code: &mut Code, slot: i32, word: u32) {
    code.mov_data_address(RSI, word);
    code.load(RDI, slot);
    code.call("rt_sb_append");
}

/// Append one interned literal to a string builder at `builder` (an `rbp`
/// offset); `rt_sb_append` takes the builder in `rdi` and the descriptor in
/// `rsi`.
fn append(code: &mut Code, builder: i8, word: u32) {
    code.mov_data_address(RSI, word);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

/// Append the descriptor held in one stack slot to the builder.
fn append_slot(code: &mut Code, builder: i8, slot: i32) {
    code.load(RSI, slot);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

/// Append the descriptor held in a register to the builder.
fn append_reg(code: &mut Code, builder: i8, from: u8) {
    code.mov_rr(RSI, from);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}
