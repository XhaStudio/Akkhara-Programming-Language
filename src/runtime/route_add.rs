//! Run-time route registration: step 8J-1 of the native plan (`Step.md`).
//!
//! A path computed while the program runs cannot go into a table built before
//! the program runs, so the table is filled by the program itself: the arena
//! is reserved in `.data` (one word of count, then five words per route:
//! method, path, shape, handler, line) and every registration statement calls
//! `rt_route_add`.
//!
//! `rt_route_add(rdi = method, rsi = handler, rdx = line, rcx = path tag,
//! r8 = path word)` checks the path with the interpreter's own `E130`
//! sentences before it appends the entry:
//!
//! * the path must be text (a dynamic value's tag can be anything);
//! * it must begin with `/`;
//! * a `:name` placeholder must name something and not repeat a name;
//! * no two routes may share a method and a shape (the path with every
//!   placeholder written as `:`);
//! * the table holds at most `MAX_ROUTES` routes.
//!
//! A literal path is checked before the program runs by `routes::collect` with
//! the same sentences; the runtime routine repeats that check only when the
//! registration runs, exactly as the interpreter's `add_server_route` does.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::backend::routes::MAX_ROUTES;
use crate::runtime::value::TAG_STR;

const S_METHOD: i32 = -8;
const S_HANDLER: i32 = -16;
const S_LINE: i32 = -24;
const S_PATH: i32 = -32;
const S_PTR: i32 = -40;
const S_LEN: i32 = -48;
const S_SHAPE: i32 = -56;
const S_COUNT: i32 = -64;
const S_IDX: i32 = -72;
const S_ENTRY: i32 = -80;
const S_I: i32 = -88;
const S_START: i32 = -96;
const S_NAME: i32 = -104;
const S_NAME_END: i32 = -112;
const S_NAME_LEN: i32 = -120;
const S_K: i32 = -128;
const S_K_END: i32 = -136;
const S_TMP: i32 = -144;
const S_J: i32 = -152;
const BUILDER: i32 = -200;
const FRAME: u32 = 0x100;

struct Ids {
    e130: u32,
    e130_line: u32,
    at: u32,
    space: u32,
    bad_open: u32,
    bad_close: u32,
    param_close: u32,
    param_dup_pre: u32,
    param_dup_close: u32,
    dup_mid: u32,
    close_paren: u32,
    not_text: u32,
    capacity: u32,
    root: u32,
}

fn make_ids(data: &mut Data) -> Ids {
    Ids {
        e130: data.intern("E130"),
        e130_line: data.intern("E130 လိုင်း "),
        at: data.intern(" တွင် "),
        space: data.intern(" "),
        bad_open: data.intern(" တွင် လမ်းကြောင်း လမ်းကြောင်း \""),
        bad_close: data.intern("\" သည် \"/\" ဖြင့် စရပါမည်။"),
        param_close: data.intern("\" တွင် \":\" နောက်၌ အချက် အမည် လိုအပ်ပါသည်။"),
        param_dup_pre: data.intern("\" တွင် \":"),
        param_dup_close: data.intern("\" ကို နှစ်ခါ ရေးထားပါသည်။"),
        dup_mid: data.intern(" လမ်းကြောင်းကို နှစ်ခါ မှတ်ထားပါသည် ("),
        close_paren: data.intern(")။"),
        not_text: data.intern(" တွင် လမ်းကြောင်း သည် စာသား မဟုတ်ပါ။"),
        capacity: data.intern(&format!(
            " တွင် လမ်းကြောင်း {} ခုထက် ပို မမှတ်နိုင်ပါ။",
            MAX_ROUTES
        )),
        root: data.intern("/"),
    }
}

/// The address of the message builder, three words in the frame.
fn b_rdi(code: &mut Code) {
    code.lea_disp32(RDI, RBP, BUILDER);
}

fn add_const(code: &mut Code, text: u32) {
    b_rdi(code);
    code.mov_data_address(RSI, text);
    code.call("rt_sb_append");
}

fn add_slot(code: &mut Code, slot: i32) {
    b_rdi(code);
    code.load(RSI, slot);
    code.call("rt_sb_append");
}

/// Start an `E130` sentence: the line prefix and its number.
fn message_start(code: &mut Code, ids: &Ids) {
    b_rdi(code);
    code.call("rt_sb_init");
    add_const(code, ids.e130_line);
    code.load(RAX, S_LINE);
    code.call("rt_str_int");
    code.store(S_TMP, RAX);
    add_slot(code, S_TMP);
}

/// Finish the sentence in the builder and raise it as `E130`.
fn message_raise(code: &mut Code, ids: &Ids) {
    b_rdi(code);
    code.call("rt_sb_finish");
    code.mov_data_address(RCX, ids.e130);
    code.call("rt_raise_panic");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `into` = `table` + 8 + `source` * 40: one entry's address.
fn entry(code: &mut Code, table: u32, source: i32, into: i32) {
    code.load(RCX, source);
    code.mov_imm32_zero(R8, 40);
    code.imul_rr(RCX, R8);
    code.mov_data_address(RAX, table);
    code.add_imm32(RAX, 8);
    code.add_rr(RAX, RCX);
    code.store(into, RAX);
}

pub(crate) fn emit(code: &mut Code, data: &mut Data, table: u32) {
    let ids = make_ids(data);
    code.label("rt_route_add");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(FRAME);
    code.store(S_METHOD, RDI);
    code.store(S_HANDLER, RSI);
    code.store(S_LINE, RDX);
    code.cmp_imm32(RCX, TAG_STR as i32);
    code.jcc(CC_NE, "ra_not_text");
    code.store(S_PATH, R8);
    code.load(RAX, S_PATH);
    code.load_ptr(RAX, RAX);
    code.store(S_LEN, RAX);
    code.load(R10, S_PATH);
    code.add_imm32(R10, 8);
    code.store(S_PTR, R10);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "ra_bad_path");
    code.mov_imm32_zero(R9, 0);
    code.load_byte_index(RAX, R10, R9);
    code.cmp_imm32(RAX, b'/' as i32);
    code.jcc(CC_NE, "ra_bad_path");

    // Shape: "/" then each literal segment, and the "/" before a next segment.
    b_rdi(code);
    code.call("rt_sb_init");
    add_const(code, ids.root);
    code.mov_imm32_zero(R10, 1);
    code.store(S_I, R10);
    code.store(S_START, R10);
    code.label("ra_loop");
    code.load(R10, S_I);
    code.load(R11, S_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_E, "ra_seg_end");
    code.jcc(CC_G, "ra_shape_done");
    code.load(R11, S_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, b'/' as i32);
    code.jcc(CC_NE, "ra_advance");
    code.label("ra_seg_end");
    code.load(R10, S_START);
    code.load(R11, S_I);
    code.cmp_rr(R11, R10);
    code.jcc(CC_LE, "ra_after_seg");
    code.load(R11, S_PTR);
    code.load_byte_index(RAX, R11, R10);
    code.cmp_imm32(RAX, b':' as i32);
    code.jcc(CC_E, "ra_param");
    // A literal segment: its text goes into the shape as it is.
    code.load(RDI, S_PTR);
    code.add_rr(RDI, R10);
    code.load(RSI, S_I);
    code.sub_rr(RSI, R10);
    code.call("rt_http_slice");
    code.store(S_TMP, RAX);
    add_slot(code, S_TMP);
    code.jmp("ra_after_seg");
    // A placeholder: `:name` contributes only its `/`, and its name is checked.
    code.label("ra_param");
    code.load(R10, S_START);
    code.inc(R10);
    code.store(S_NAME, R10);
    code.load(R11, S_I);
    code.store(S_NAME_END, R11);
    code.mov_rr(RAX, R11);
    code.sub_rr(RAX, R10);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "ra_empty_name");
    code.store(S_NAME_LEN, RAX);
    // Scan the earlier segments for one placeholder with the same name.
    code.mov_imm32_zero(R10, 1);
    code.store(S_K, R10);
    code.label("ra_k_loop");
    code.load(R10, S_K);
    code.load(R11, S_START);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "ra_after_seg");
    code.mov_rr(R8, R10);
    code.label("ra_kend_loop");
    code.cmp_rr(R8, R11);
    code.jcc(CC_GE, "ra_kend_done");
    code.load(R9, S_PTR);
    code.load_byte_index(RAX, R9, R8);
    code.cmp_imm32(RAX, b'/' as i32);
    code.jcc(CC_E, "ra_kend_done");
    code.inc(R8);
    code.jmp("ra_kend_loop");
    code.label("ra_kend_done");
    code.store(S_K_END, R8);
    code.load(R10, S_K);
    code.cmp_rr(R8, R10);
    code.jcc(CC_LE, "ra_k_next");
    code.load(R9, S_PTR);
    code.load_byte_index(RAX, R9, R10);
    code.cmp_imm32(RAX, b':' as i32);
    code.jcc(CC_NE, "ra_k_next");
    code.load(RAX, S_K_END);
    code.load(RCX, S_K);
    code.inc(RCX);
    code.sub_rr(RAX, RCX);
    code.load(RDX, S_NAME_LEN);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_NE, "ra_k_next");
    code.mov_imm32_zero(R8, 0);
    code.store(S_J, R8);
    code.label("ra_cmp_loop");
    code.load(R8, S_J);
    code.load(R9, S_NAME_LEN);
    code.cmp_rr(R8, R9);
    code.jcc(CC_GE, "ra_dup_param");
    code.load(R10, S_PTR);
    code.load(R11, S_K);
    code.inc(R11);
    code.add_rr(R10, R11);
    code.load_byte_index(RAX, R10, R8);
    code.load(R10, S_PTR);
    code.load(R11, S_NAME);
    code.add_rr(R10, R11);
    code.load_byte_index(RDX, R10, R8);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_NE, "ra_k_next");
    code.load(R8, S_J);
    code.inc(R8);
    code.store(S_J, R8);
    code.jmp("ra_cmp_loop");
    code.label("ra_k_next");
    code.load(R10, S_K_END);
    code.inc(R10);
    code.store(S_K, R10);
    code.jmp("ra_k_loop");
    code.label("ra_after_seg");
    code.load(R10, S_I);
    code.load(R11, S_LEN);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "ra_shape_done");
    add_const(code, ids.root);
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.store(S_START, R10);
    code.jmp("ra_loop");
    code.label("ra_advance");
    code.load(R10, S_I);
    code.inc(R10);
    code.store(S_I, R10);
    code.jmp("ra_loop");
    code.label("ra_shape_done");
    b_rdi(code);
    code.call("rt_sb_finish");
    code.store(S_SHAPE, RAX);

    // One route per method and shape.
    code.mov_data_address(RCX, table);
    code.load_ptr(RAX, RCX);
    code.store(S_COUNT, RAX);
    code.mov_imm32_zero(R10, 0);
    code.store(S_IDX, R10);
    code.label("ra_dup_loop");
    code.load(R10, S_IDX);
    code.load(R11, S_COUNT);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "ra_capacity");
    entry(code, table, S_IDX, S_ENTRY);
    code.load(RAX, S_ENTRY);
    code.load_ptr(RAX, RAX);
    code.load(RCX, S_METHOD);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "ra_dup_next");
    code.load(RAX, S_ENTRY);
    code.load_ptr_disp32(RAX, RAX, 16);
    code.load(RCX, S_SHAPE);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "ra_dup_next");
    code.jmp("ra_dup_route");
    code.label("ra_dup_next");
    code.load(R10, S_IDX);
    code.inc(R10);
    code.store(S_IDX, R10);
    code.jmp("ra_dup_loop");

    code.label("ra_capacity");
    code.load(R10, S_COUNT);
    code.mov_imm32_zero(R11, MAX_ROUTES as u32);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "ra_full");
    entry(code, table, S_COUNT, S_ENTRY);
    code.load(R10, S_ENTRY);
    code.load(RCX, S_METHOD);
    code.store_ptr_disp32(R10, 0, RCX);
    code.load(RCX, S_PATH);
    code.store_ptr_disp32(R10, 8, RCX);
    code.load(RCX, S_SHAPE);
    code.store_ptr_disp32(R10, 16, RCX);
    code.load(RCX, S_HANDLER);
    code.store_ptr_disp32(R10, 24, RCX);
    code.load(RCX, S_LINE);
    code.store_ptr_disp32(R10, 32, RCX);
    code.load(RCX, S_COUNT);
    code.inc(RCX);
    code.mov_data_address(R10, table);
    code.store_ptr(R10, RCX);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // The refusals, each in the interpreter's sentence with this line.
    code.label("ra_full");
    message_start(code, &ids);
    add_const(code, ids.capacity);
    message_raise(code, &ids);
    code.label("ra_not_text");
    message_start(code, &ids);
    add_const(code, ids.not_text);
    message_raise(code, &ids);
    code.label("ra_bad_path");
    message_start(code, &ids);
    add_const(code, ids.bad_open);
    add_slot(code, S_PATH);
    add_const(code, ids.bad_close);
    message_raise(code, &ids);
    code.label("ra_empty_name");
    message_start(code, &ids);
    add_const(code, ids.bad_open);
    add_slot(code, S_PATH);
    add_const(code, ids.param_close);
    message_raise(code, &ids);
    code.label("ra_dup_param");
    code.load(RDI, S_PTR);
    code.load(R10, S_NAME);
    code.add_rr(RDI, R10);
    code.load(RSI, S_NAME_LEN);
    code.call("rt_http_slice");
    code.store(S_TMP, RAX);
    message_start(code, &ids);
    add_const(code, ids.bad_open);
    add_slot(code, S_PATH);
    add_const(code, ids.param_dup_pre);
    add_slot(code, S_TMP);
    add_const(code, ids.param_dup_close);
    message_raise(code, &ids);
    code.label("ra_dup_route");
    message_start(code, &ids);
    add_const(code, ids.at);
    add_slot(code, S_METHOD);
    add_const(code, ids.space);
    add_slot(code, S_PATH);
    add_const(code, ids.dup_mid);
    add_slot(code, S_SHAPE);
    add_const(code, ids.close_paren);
    message_raise(code, &ids);
}
