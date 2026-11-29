//! `rt_upper_str` and `rt_lower_str`: the interpreter's `str::to_uppercase`
//! and `str::to_lowercase`.
//!
//! `str::to_uppercase` maps every UTF-8 scalar through `char::to_uppercase`,
//! which is the host's Unicode case table. Rather than carry that table by
//! hand, it is generated here, at build time, from the same
//! `char::to_uppercase` the interpreter calls. The mapping is written into the
//! constant pool as sorted 16-byte records -- the code point, the mapped byte
//! length, then the mapped bytes (every Unicode uppercase mapping fits in the
//! eight bytes a record leaves) -- so a run-time binary search over them
//! answers exactly what the interpreter answers, for every script, including a
//! mapping that is longer than its input (`ß` is `SS`).
//!
//! `str::to_lowercase` is the same table with one contextual rule: a Greek
//! capital sigma (U+03A3) lowercases to a final sigma (`ς`, U+03C2) when it
//! ends a word, and to `σ` everywhere else. Rust's `str::to_lowercase` decides
//! that with Unicode's `Final_Sigma` condition -- the sigma is preceded by a
//! `Cased` scalar that may be followed by `Case_Ignorable` scalars, and is not
//! followed by `Case_Ignorable` scalars and then a `Cased` one -- so the
//! runtime tracks "the text so far ends with cased, ignorable*" while it walks
//! the string and looks ahead over ignorables only when it meets a sigma. The
//! two properties are carried as sorted code-point ranges generated from the
//! host's own rule by the `probes` test below, so `ΑΣ` is `ας`, `ΑΣΑ` is
//! `ασα` and `1Σ` is `1σ`, exactly as the interpreter answers.
//!
//! Every scalar's mapping stays in the table's 16-byte records; only the
//! sigma's two-byte answer is chosen at run time.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};

/// The size of one mapping record, and the room its mapped bytes get.
const RECORD: usize = 16;
const MAPPED: usize = 8;

/// `ς` -- the final sigma a word-ending capital sigma lowercases to.
const FINAL_SIGMA_BYTES: [u8; 2] = [0xCF, 0x82];

/// The capital sigma whose lowercase depends on the word, and its two
/// lowercase answers' length (both `σ` and `ς` are two UTF-8 bytes).
const CAPITAL_SIGMA: i32 = 0x3A3;

include!("case_table.rs");

pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let upper = table();
    let upper_offset = data.blob(&packed(&upper));
    emit_upper(code, upper_offset, upper.len() as u32);

    let lower = lower_table();
    let lower_offset = data.blob(&packed(&lower));
    let cased = data.blob(&pairs(&CASED_RANGES));
    let ignorable = data.blob(&pairs(&IGNORABLE_RANGES));
    let final_sigma = data.blob(&FINAL_SIGMA_BYTES);
    emit_lower(
        code,
        lower_offset,
        lower.len() as u32,
        cased,
        CASED_RANGES.len() as u32,
        ignorable,
        IGNORABLE_RANGES.len() as u32,
        final_sigma,
    );
}

/// Every scalar whose uppercase mapping differs from itself, in code-point
/// order -- the order the binary search needs.
fn table() -> Vec<(u32, Vec<u8>)> {
    (0..=0x10FFFFu32)
        .filter_map(char::from_u32)
        .filter_map(|ch| {
            let mapped: String = ch.to_uppercase().collect();
            (mapped != ch.to_string()).then(|| (ch as u32, mapped.into_bytes()))
        })
        .collect()
}

/// Every scalar whose lowercase mapping differs from itself, in code-point
/// order. The capital sigma is in here with its plain answer (`σ`); the final
/// sigma is chosen at run time, from the words around it.
fn lower_table() -> Vec<(u32, Vec<u8>)> {
    (0..=0x10FFFFu32)
        .filter_map(char::from_u32)
        .filter_map(|ch| {
            let mapped: String = ch.to_lowercase().collect();
            (mapped != ch.to_string()).then(|| (ch as u32, mapped.into_bytes()))
        })
        .collect()
}

fn packed(table: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(table.len() * RECORD);
    for (cp, mapped) in table {
        assert!(
            mapped.len() <= MAPPED,
            "a case mapping wider than a table record"
        );
        bytes.extend_from_slice(&cp.to_le_bytes());
        bytes.extend_from_slice(&(mapped.len() as u32).to_le_bytes());
        bytes.extend_from_slice(mapped);
        bytes.resize(bytes.len() + (MAPPED - mapped.len()), 0);
    }
    bytes
}

/// A property table: eight bytes per range, its first and last code point.
fn pairs(ranges: &[(u32, u32)]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(ranges.len() * 8);
    for (start, end) in ranges {
        bytes.extend_from_slice(&start.to_le_bytes());
        bytes.extend_from_slice(&end.to_le_bytes());
    }
    bytes
}

/// `rt_upper_str`: `rax` holds a string's address; the answer in `rax` is a
/// fresh arena string with every scalar's uppercase mapping.
///
/// The text is walked twice. The first walk adds up the exact byte length (a
/// mapping may be longer or shorter than its input), the second copies the
/// mapped bytes -- or the original bytes when the scalar maps to itself -- so
/// the header is right and nothing is copied twice.
fn emit_upper(code: &mut Code, table: u32, count: u32) {
    code.label("rt_upper_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(80);
    // -8 table base, -16 record count, -24 input pointer, -32 input end,
    // -40 output length, -48 the original descriptor, -56 output pointer,
    // -64 the output descriptor.
    code.mov_data_address(R10, table);
    code.store(-8, R10);
    code.mov_imm32_zero(R11, count);
    code.store(-16, R11);
    code.store(-48, RAX);
    code.load_ptr(RCX, RAX);
    code.lea_disp8(RSI, RAX, 8);
    code.store(-24, RSI);
    code.add_rr(RCX, RSI);
    code.store(-32, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-40, RAX);

    // First walk: the exact output length.
    code.label("upper_len_loop");
    code.load(RSI, -24);
    code.load(RDX, -32);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_AE, "upper_alloc");
    code.load(R10, -8);
    code.load(R11, -16);
    code.call("rt_upper_char");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "upper_len_plain");
    code.load(RCX, -40);
    code.add_rr(RCX, RAX);
    code.store(-40, RCX);
    code.jmp("upper_len_step");
    code.label("upper_len_plain");
    code.load(RCX, -40);
    code.add_rr(RCX, RDX);
    code.store(-40, RCX);
    code.label("upper_len_step");
    code.load(RCX, -24);
    code.add_rr(RCX, RDX);
    code.store(-24, RCX);
    code.jmp("upper_len_loop");

    // Second walk: copy into a buffer of exactly that length.
    code.label("upper_alloc");
    code.load(RDI, -40);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-64, RAX);
    code.load(RDX, -40);
    code.store_ptr_disp32(RAX, 0, RDX);
    code.lea_disp8(RDI, RAX, 8);
    code.store(-56, RDI);
    code.load(RSI, -48);
    code.lea_disp8(RSI, RSI, 8);
    code.store(-24, RSI);

    code.label("upper_copy_loop");
    code.load(RSI, -24);
    code.load(RDX, -32);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_AE, "upper_done");
    code.load(R10, -8);
    code.load(R11, -16);
    code.call("rt_upper_char");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "upper_copy_plain");
    code.mov_rr(RSI, R9);
    code.mov_rr(RCX, RAX);
    code.load(RDI, -56);
    code.rep_movsb();
    code.store(-56, RDI);
    code.jmp("upper_copy_step");
    code.label("upper_copy_plain");
    code.mov_rr(RCX, RDX);
    code.load(RDI, -56);
    code.rep_movsb();
    code.store(-56, RDI);
    code.label("upper_copy_step");
    code.load(RCX, -24);
    code.add_rr(RCX, RDX);
    code.store(-24, RCX);
    code.jmp("upper_copy_loop");

    code.label("upper_done");
    code.load(RAX, -64);
    code.leave();
    code.ret();

    emit_char(code);
}

/// `rt_lower_str`: `rax` holds a string's address; the answer in `rax` is a
/// fresh arena string with every scalar's lowercase mapping, applying the
/// `Final_Sigma` rule to a capital sigma.
///
/// The first walk is the exact output length. Both lowercase sigmas are two
/// bytes, the same as the capital one, so that walk needs no context: it only
/// looks up each scalar's mapping record. The second walk decides the sigma
/// from the text -- one state word says whether the text before it ends with a
/// `Cased` scalar followed only by `Case_Ignorable` ones, and a short forward
/// walk over ignorables says whether a cased scalar follows -- and copies the
/// chosen bytes.
fn emit_lower(
    code: &mut Code,
    table: u32,
    count: u32,
    cased: u32,
    cased_count: u32,
    ignorable: u32,
    ignorable_count: u32,
    final_sigma: u32,
) {
    code.label("rt_lower_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(160);
    // -8 lower table base, -16 record count, -24 cased ranges,
    // -32 their count, -40 ignorable ranges, -48 their count,
    // -56 walk pointer, -64 input end, -72 output length,
    // -80 the original descriptor, -88 output pointer,
    // -96 the output descriptor, -104 word-start state,
    // -112 the scalar's code point, -120 its byte length,
    // -136 the lookahead pointer, -144 its code point, -152 its byte length.
    code.mov_data_address(R10, table);
    code.store(-8, R10);
    code.mov_imm32_zero(R11, count);
    code.store(-16, R11);
    code.mov_data_address(R10, cased);
    code.store(-24, R10);
    code.mov_imm32_zero(R11, cased_count);
    code.store(-32, R11);
    code.mov_data_address(R10, ignorable);
    code.store(-40, R10);
    code.mov_imm32_zero(R11, ignorable_count);
    code.store(-48, R11);
    code.store(-80, RAX);
    code.load_ptr(RCX, RAX);
    code.lea_disp8(RSI, RAX, 8);
    code.store(-56, RSI);
    code.add_rr(RCX, RSI);
    code.store(-64, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-72, RAX);

    // First walk: the exact output length. Every scalar contributes its
    // mapping's length, or its own when it maps to itself.
    code.label("lower_len_loop");
    code.load(RSI, -56);
    code.load(RDX, -64);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_AE, "lower_alloc");
    code.call("rt_utf8");
    code.store(-112, RAX);
    code.store(-120, RDX);
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.call("rt_case_map");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "lower_len_plain");
    code.load(RCX, -72);
    code.add_rr(RCX, RAX);
    code.store(-72, RCX);
    code.jmp("lower_len_step");
    code.label("lower_len_plain");
    code.load(RCX, -72);
    code.load(RDX, -120);
    code.add_rr(RCX, RDX);
    code.store(-72, RCX);
    code.label("lower_len_step");
    code.load(RCX, -56);
    code.load(RDX, -120);
    code.add_rr(RCX, RDX);
    code.store(-56, RCX);
    code.jmp("lower_len_loop");

    // Second walk: copy into a buffer of exactly that length, deciding each
    // capital sigma from the words around it.
    code.label("lower_alloc");
    code.load(RDI, -72);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-96, RAX);
    code.load(RDX, -72);
    code.store_ptr_disp32(RAX, 0, RDX);
    code.lea_disp8(RDI, RAX, 8);
    code.store(-88, RDI);
    code.load(RSI, -80);
    code.lea_disp8(RSI, RSI, 8);
    code.store(-56, RSI);
    code.mov_imm32_zero(RCX, 0);
    code.store(-104, RCX);

    code.label("lower_copy_loop");
    code.load(RSI, -56);
    code.load(RDX, -64);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_AE, "lower_done");
    code.call("rt_utf8");
    code.store(-112, RAX);
    code.store(-120, RDX);
    code.cmp_imm32(RAX, CAPITAL_SIGMA);
    code.jcc(CC_NE, "lower_plain_char");
    // The sigma is word-final only if a cased scalar precedes it (our state)
    // and the next non-ignorable scalar is not cased.
    code.load(RCX, -104);
    code.cmp_imm8(RCX, 1);
    code.jcc(CC_NE, "lower_plain_char");
    code.load(RSI, -56);
    code.load(RCX, -120);
    code.add_rr(RSI, RCX);
    code.store(-136, RSI);

    code.label("lower_look");
    code.load(RSI, -136);
    code.load(RDX, -64);
    code.cmp_rr(RSI, RDX);
    code.jcc(CC_AE, "lower_final");
    code.call("rt_utf8");
    code.store(-144, RAX);
    code.store(-152, RDX);
    code.load(RAX, -144);
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.call("rt_range_has");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "lower_sigma");
    code.load(RAX, -144);
    code.load(RDI, -40);
    code.load(RSI, -48);
    code.call("rt_range_has");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "lower_final");
    code.load(RCX, -136);
    code.load(RDX, -152);
    code.add_rr(RCX, RDX);
    code.store(-136, RCX);
    code.jmp("lower_look");

    // A word-final sigma: the two bytes of `ς`, held in the constant pool.
    code.label("lower_final");
    code.mov_data_address(R9, final_sigma);
    code.mov_imm32_zero(RCX, 2);
    code.jmp("lower_emit");

    // A sigma inside a word: its table record holds `σ`.
    code.label("lower_sigma");
    code.load(RAX, -112);
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.call("rt_case_map");
    code.mov_rr(RCX, RAX);
    code.jmp("lower_emit");

    code.label("lower_plain_char");
    code.load(RAX, -112);
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.call("rt_case_map");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "lower_copy_plain");
    code.mov_rr(RCX, RAX);
    code.jmp("lower_emit");

    code.label("lower_copy_plain");
    code.load(RSI, -56);
    code.load(RCX, -120);
    code.load(RDI, -88);
    code.rep_movsb();
    code.store(-88, RDI);
    code.jmp("lower_after");

    code.label("lower_emit");
    code.mov_rr(RSI, R9);
    code.load(RDI, -88);
    code.rep_movsb();
    code.store(-88, RDI);

    // The state for the next scalar: a cased scalar starts a word, a
    // case-ignorable one leaves the state alone, and anything else ends it.
    code.label("lower_after");
    code.load(RAX, -112);
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.call("rt_range_has");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "lower_state_set");
    code.load(RAX, -112);
    code.load(RDI, -40);
    code.load(RSI, -48);
    code.call("rt_range_has");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "lower_step");
    code.mov_imm32_zero(RCX, 0);
    code.store(-104, RCX);
    code.jmp("lower_step");
    code.label("lower_state_set");
    code.mov_imm32_zero(RCX, 1);
    code.store(-104, RCX);

    code.label("lower_step");
    code.load(RCX, -56);
    code.load(RDX, -120);
    code.add_rr(RCX, RDX);
    code.store(-56, RCX);
    code.jmp("lower_copy_loop");

    code.label("lower_done");
    code.load(RAX, -96);
    code.leave();
    code.ret();

    emit_case_map(code);
    emit_range_has(code);
}

/// `rt_case_map`: `rdi` points at a sorted record table, `rsi` holds its
/// record count and `rax` a code point. `rax` is the mapped byte length -- `0`
/// when the scalar maps to itself -- and `r9` the mapped bytes, which live
/// inside the record. The records are searched by halving the range.
fn emit_case_map(code: &mut Code) {
    code.label("rt_case_map");
    code.mov_rr(R11, RAX);
    code.mov_imm32_zero(RCX, 0);
    code.mov_rr(RDX, RSI);
    code.label("case_map_loop");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "case_map_miss");
    code.mov_rr(R8, RCX);
    code.add_rr(R8, RDX);
    code.shr_imm(R8, 1);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 4);
    code.add_rr(R9, RDI);
    code.load_u32(R10, R9);
    code.mov_rr(RAX, R11);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_E, "case_map_hit");
    code.jcc(CC_B, "case_map_left");
    code.mov_rr(RCX, R8);
    code.add_imm8(RCX, 1);
    code.jmp("case_map_loop");
    code.label("case_map_left");
    code.mov_rr(RDX, R8);
    code.jmp("case_map_loop");

    // The record's length word, then its bytes.
    code.label("case_map_hit");
    code.add_imm8(R9, 4);
    code.load_u32(RAX, R9);
    code.add_imm8(R9, 4);
    code.ret();

    code.label("case_map_miss");
    code.mov_imm32_zero(RAX, 0);
    code.ret();
}

/// `rt_range_has`: `rdi` points at sorted code-point ranges (a first and a
/// last code point per eight-byte record), `rsi` holds their count and `rax` a
/// code point. `rax` answers `1` when the code point falls in one of them.
///
/// The ranges do not overlap, so halving finds the last range that starts at
/// or before the code point; it is the only candidate.
fn emit_range_has(code: &mut Code) {
    code.label("rt_range_has");
    code.mov_imm32_zero(RCX, 0);
    code.mov_rr(RDX, RSI);
    code.label("case_range_loop");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "case_range_after");
    code.mov_rr(R8, RCX);
    code.add_rr(R8, RDX);
    code.shr_imm(R8, 1);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 3);
    code.add_rr(R9, RDI);
    code.load_u32(R10, R9);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_B, "case_range_left");
    code.mov_rr(RCX, R8);
    code.add_imm8(RCX, 1);
    code.jmp("case_range_loop");
    code.label("case_range_left");
    code.mov_rr(RDX, R8);
    code.jmp("case_range_loop");

    code.label("case_range_after");
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "case_range_no");
    code.mov_rr(R9, RCX);
    code.sub_imm8(R9, 1);
    code.shl_imm(R9, 3);
    code.add_rr(R9, RDI);
    code.add_imm8(R9, 4);
    code.load_u32(R10, R9);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_A, "case_range_no");
    code.mov_imm32_zero(RAX, 1);
    code.ret();

    code.label("case_range_no");
    code.mov_imm32_zero(RAX, 0);
    code.ret();
}

/// `rt_upper_char`: `rsi` points at one UTF-8 scalar, `r10` at the table and
/// `r11` its record count. `rax` is the mapped byte length (`0` when the scalar
/// maps to itself), `rdx` the scalar's own byte length and `r9` the mapped
/// bytes, which live inside the record.
///
/// It is the same record search as `rt_case_map`, kept separate because it
/// takes its table and count in registers and decodes the scalar itself, the
/// shape the uppercase walk already uses.
fn emit_char(code: &mut Code) {
    code.label("rt_upper_char");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    // -8 the code point, -16 the scalar's byte length.
    code.mov_imm32_zero(RCX, 0);
    code.load_byte_index(RAX, RSI, RCX);
    code.mov_rr(R8, RAX);
    code.mov_imm32(R9, 1);
    code.cmp_imm32(RAX, 0x80);
    code.jcc(CC_B, "upper_search");
    code.cmp_imm32(RAX, 0xE0);
    code.jcc(CC_B, "upper_two");
    code.cmp_imm32(RAX, 0xF0);
    code.jcc(CC_B, "upper_three");

    // Four bytes: 11110xxx 10xxxxxx 10xxxxxx 10xxxxxx.
    code.and_imm32(R8, 0x07);
    code.shl_imm(R8, 18);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.shl_imm(RAX, 12);
    code.or_rr(R8, RAX);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.shl_imm(RAX, 6);
    code.or_rr(R8, RAX);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.or_rr(R8, RAX);
    code.mov_imm32(R9, 4);
    code.jmp("upper_search");

    // Three bytes: 1110xxxx 10xxxxxx 10xxxxxx.
    code.label("upper_three");
    code.and_imm32(R8, 0x0F);
    code.shl_imm(R8, 12);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.shl_imm(RAX, 6);
    code.or_rr(R8, RAX);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.or_rr(R8, RAX);
    code.mov_imm32(R9, 3);
    code.jmp("upper_search");

    // Two bytes: 110xxxxx 10xxxxxx.
    code.label("upper_two");
    code.and_imm32(R8, 0x1F);
    code.shl_imm(R8, 6);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.or_rr(R8, RAX);
    code.mov_imm32(R9, 2);

    code.label("upper_search");
    code.store(-8, R8);
    code.store(-16, R9);
    code.mov_imm32_zero(RCX, 0);
    code.mov_rr(RDX, R11);
    code.label("upper_bs");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "upper_miss");
    code.mov_rr(RAX, RCX);
    code.add_rr(RAX, RDX);
    code.shr_imm(RAX, 1);
    code.mov_rr(RDI, RAX);
    code.shl_imm(RDI, 4);
    code.add_rr(RDI, R10);
    code.load_u32(R9, RDI);
    code.load(R8, -8);
    code.cmp_rr(R8, R9);
    code.jcc(CC_E, "upper_hit");
    code.jcc(CC_B, "upper_left");
    code.mov_rr(RCX, RAX);
    code.add_imm8(RCX, 1);
    code.jmp("upper_bs");
    code.label("upper_left");
    code.mov_rr(RDX, RAX);
    code.jmp("upper_bs");

    // The record's length word, then its bytes.
    code.label("upper_hit");
    code.add_imm8(RDI, 4);
    code.load_u32(RAX, RDI);
    code.add_imm8(RDI, 4);
    code.mov_rr(R9, RDI);
    code.load(RDX, -16);
    code.leave();
    code.ret();

    code.label("upper_miss");
    code.mov_imm32_zero(RAX, 0);
    code.load(RDX, -16);
    code.leave();
    code.ret();
}

#[cfg(test)]
mod probes {
    use super::*;

    const SIGMA: char = '\u{3A3}';
    const FINAL_SIGMA: char = '\u{3C2}';

    /// Whether `str::to_lowercase` treats `c` as a `Cased` scalar that ends a
    /// word: a capital sigma right after it lowercases to a final sigma.
    fn cased(c: char) -> bool {
        let mut s = String::new();
        s.push(c);
        s.push(SIGMA);
        s.to_lowercase().ends_with(FINAL_SIGMA)
    }

    /// Whether `str::to_lowercase` skips `c` when it looks for the cased
    /// scalar before a sigma. A cased scalar is never asked (the host skips
    /// ignorables first, and `cased` above already answered `false` for one).
    fn case_ignorable(c: char) -> bool {
        if cased(c) {
            return false;
        }
        let mut s = String::from("A");
        s.push(c);
        s.push(SIGMA);
        s.to_lowercase().ends_with(FINAL_SIGMA)
    }

    fn ranges_of(pred: fn(char) -> bool) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for cp in 0..=0x10FFFFu32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            if !pred(c) {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.1 + 1 == cp => last.1 = cp,
                _ => out.push((cp, cp)),
            }
        }
        out
    }

    /// The two property tables are the host's own rule, so the runtime's
    /// word-state and lookahead decide `Final_Sigma` exactly as Rust does.
    #[test]
    fn the_property_tables_match_the_host() {
        let cased = ranges_of(cased);
        let ignorable = ranges_of(case_ignorable);
        if std::env::var("AKKHARA_DUMP_CASE_TABLE").is_ok() {
            let mut text = String::new();
            text.push_str(
                "// Generated from the host's own `str::to_lowercase` Final_Sigma rule by the\n\
                 // `probes` test in `src/runtime/case.rs`; regenerate with\n\
                 // `AKKHARA_DUMP_CASE_TABLE=1 cargo test the_property_tables_match_the_host`.\n\
                 //\n\
                 // `CASED_RANGES` is every scalar that is `Cased` and not `Case_Ignorable`\n\
                 // (Rust skips ignorables before it checks `Cased`), so the native runtime's\n\
                 // two predicates are exactly the host's.\n\n\
                 pub(crate) const CASED_RANGES: &[(u32, u32)] = &[\n",
            );
            for (start, end) in &cased {
                text.push_str(&format!("    (0x{start:X}, 0x{end:X}),\n"));
            }
            text.push_str("];\n\n");
            text.push_str("pub(crate) const IGNORABLE_RANGES: &[(u32, u32)] = &[\n");
            for (start, end) in &ignorable {
                text.push_str(&format!("    (0x{start:X}, 0x{end:X}),\n"));
            }
            text.push_str("];\n");
            std::fs::write("src/runtime/case_table.rs", text).expect("the table");
        }
        assert_eq!(cased, CASED_RANGES, "the cased table is stale");
        assert_eq!(ignorable, IGNORABLE_RANGES, "the ignorable table is stale");
    }

    /// The lowercase table is the host's per-scalar mapping, and the final
    /// sigma is the only answer the table cannot hold: `σ` and `ς` are both
    /// two bytes, so the length walk never needs the rule.
    #[test]
    fn the_lower_table_is_the_hosts_per_scalar_mapping() {
        let table = lower_table();
        assert_eq!(
            table
                .iter()
                .find(|(cp, _)| *cp == 0x3A3)
                .map(|(_, m)| m.clone()),
            Some("\u{3C3}".as_bytes().to_vec()),
            "the table holds the plain sigma"
        );
        for (cp, mapped) in &table {
            let ch = char::from_u32(*cp).expect("a scalar");
            assert_eq!(mapped, &ch.to_lowercase().collect::<String>().into_bytes());
            assert!(mapped.len() <= MAPPED, "a mapping wider than a record");
        }
    }
}
