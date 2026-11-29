//! The native runtime's grapheme-cluster engine: the interpreter's
//! `src/text` rules, as data plus one scanning routine.
//!
//! A program measures and cuts text in **grapheme clusters**, and a Myanmar
//! syllable is one cluster: `မ` + `ာ` is written with two scalar values but a
//! reader sees one character, so counting scalars would report `မြန်မာ` as six
//! characters and `slice` would cut a syllable in half.
//!
//! The interpreter computes clusters with `unicode_segmentation`'s UAX #29
//! rules and then merges any cluster that starts with one of Myanmar's
//! attaching marks (or follows the virama `္`). The native runtime has no
//! Unicode tables of its own, so this module derives the scalar properties the
//! rules need from the very crate the interpreter calls -- at *compiler* build
//! time the table below was produced by probing `unicode_segmentation`, and
//! the `probes` test re-derives it and compares, so the two engines cannot
//! drift apart quietly.
//!
//! Every scalar carries one class byte: a grapheme-cluster-break class in the
//! low four bits and the Indic conjunct-break (InCB) kind above it. The
//! scanning routine then keeps four small pieces of state -- the previous
//! class, whether an emoji ZWJ sequence is open, the parity of a run of
//! regional indicators, and whether a conjunct chain is open -- and decides for
//! each scalar whether a cluster starts there, exactly as the rules do.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};

#[cfg(test)]
pub(crate) const GCB_OTHER: u8 = 0;
pub(crate) const GCB_CR: u8 = 1;
pub(crate) const GCB_LF: u8 = 2;
pub(crate) const GCB_CONTROL: u8 = 3;
pub(crate) const GCB_EXTEND: u8 = 4;
pub(crate) const GCB_ZWJ: u8 = 5;
pub(crate) const GCB_SPACING: u8 = 6;
pub(crate) const GCB_PREPEND: u8 = 7;
pub(crate) const GCB_L: u8 = 8;
pub(crate) const GCB_V: u8 = 9;
pub(crate) const GCB_T: u8 = 10;
pub(crate) const GCB_LV: u8 = 11;
pub(crate) const GCB_LVT: u8 = 12;
pub(crate) const GCB_RI: u8 = 13;
pub(crate) const GCB_EXTPICT: u8 = 14;
pub(crate) const GCB_COUNT: u8 = 15;

pub(crate) const INCB_NONE: u8 = 0;
pub(crate) const INCB_CONSONANT: u8 = 1;
pub(crate) const INCB_LINKER: u8 = 2;
pub(crate) const INCB_EXTEND: u8 = 3;

/// The class byte of a scalar: the grapheme-cluster-break class, plus
/// `GCB_COUNT` times the Indic conjunct-break kind.
pub(crate) fn class_id(gcb: u8, incb: u8) -> u8 {
    gcb + GCB_COUNT * incb
}

/// The virama, after which the next consonant stacks onto the same syllable.
#[cfg(test)]
pub(crate) const VIRAMA: char = '\u{1039}';

include!("text_table.rs");

/// The class byte of a scalar, from the generated table.
#[cfg(test)]
pub(crate) fn class_of(cp: u32) -> u8 {
    let mut lo = 0usize;
    let mut hi = CLASS_RANGES.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (start, end, class) = CLASS_RANGES[mid];
        if cp < start {
            hi = mid;
        } else if cp > end {
            lo = mid + 1;
        } else {
            return class;
        }
    }
    class_id(GCB_OTHER, INCB_NONE)
}

/// One step of the rules: the state after a scalar of class `class`, and
/// whether a cluster starts at it. `state` is `(prev class, emoji, ri, incb)`,
/// where `emoji` counts ZWJ progress (0 none, 1 `ExtPict Extend*`, 2 `… ZWJ`),
/// `ri` is the parity of the run of regional indicators so far and `incb`
/// counts conjunct-chain progress (0 none, 1 consonant, 2 consonant + linker).
pub(crate) fn step(state: (u8, u8, u8, u8), class: u8) -> ((u8, u8, u8, u8), bool) {
    let (prev, emoji, ri, incb_chain) = state;
    let gcb = class % GCB_COUNT;
    let incb = class / GCB_COUNT;
    let prev_gcb = prev % GCB_COUNT;

    let mut boundary = if prev_gcb == GCB_CR && gcb == GCB_LF {
        false // GB3
    } else if matches!(prev_gcb, GCB_CONTROL | GCB_CR | GCB_LF) {
        true // GB4
    } else if matches!(gcb, GCB_CONTROL | GCB_CR | GCB_LF) {
        true // GB5
    } else {
        let hangul_joins = match prev_gcb {
            GCB_L => matches!(gcb, GCB_L | GCB_V | GCB_LV | GCB_LVT),
            GCB_LV | GCB_V => matches!(gcb, GCB_V | GCB_T),
            GCB_LVT | GCB_T => gcb == GCB_T,
            _ => false,
        };
        if hangul_joins {
            false // GB6, GB7, GB8
        } else if matches!(gcb, GCB_EXTEND | GCB_ZWJ) {
            false // GB9
        } else if gcb == GCB_SPACING {
            false // GB9a
        } else if prev_gcb == GCB_PREPEND {
            false // GB9b
        } else if emoji == 2 && gcb == GCB_EXTPICT {
            false // GB11
        } else if gcb == GCB_RI && prev_gcb == GCB_RI && ri == 1 {
            false // GB12, GB13
        } else if incb_chain == 2 && incb == INCB_CONSONANT {
            false // GB9c
        } else {
            true // GB999
        }
    };
    // `prev` starts at `GCB_CONTROL` so the very first scalar starts a
    // cluster, whatever its class.
    if prev == GCB_CONTROL && incb_chain == 0 && emoji == 0 && ri == 0 {
        boundary = true;
    }

    let next_emoji = if gcb == GCB_EXTPICT {
        1
    } else if emoji == 1 && gcb == GCB_EXTEND {
        1
    } else if emoji == 1 && gcb == GCB_ZWJ {
        2
    } else {
        0
    };
    let next_ri = if gcb == GCB_RI { (ri + 1) % 2 } else { 0 };
    let next_incb = match incb {
        INCB_CONSONANT => 1,
        INCB_LINKER if incb_chain >= 1 => 2,
        INCB_LINKER => 0,
        INCB_EXTEND => incb_chain,
        _ => 0,
    };
    ((class, next_emoji, next_ri, next_incb), boundary)
}

/// The byte offset each cluster starts at, in order -- the interpreter's
/// `build_starts`, computed from the class table and the rules above. Used by
/// the tests to check the table against `unicode_segmentation`; the emitted
/// routine walks the same table.
#[cfg(test)]
pub(crate) fn starts(text: &str) -> Vec<usize> {
    // The interpreter has an ASCII fast path: one character per byte, before
    // the rules run. `\r\n` is two characters there, so it is two here too.
    if text.is_ascii() {
        return (0..text.len()).collect();
    }
    let mut starts = Vec::new();
    let mut state = (GCB_CONTROL, 0u8, 0u8, 0u8);
    let mut prev: Option<char> = None;
    for (offset, ch) in text.char_indices() {
        let (next, mut boundary) = step(state, class_of(ch as u32));
        state = next;
        // The interpreter's overlay: a Myanmar attaching mark never starts a
        // cluster, and neither does the consonant after a virama. The first
        // scalar always starts one, whatever its class.
        if boundary && prev.is_some() && (attaches_to_previous(ch) || prev == Some(VIRAMA)) {
            boundary = false;
        }
        if boundary {
            starts.push(offset);
        }
        prev = Some(ch);
    }
    starts
}

/// The dense state id of one `(prev class, emoji, ri, incb)` combination, in
/// the numbering `step` reads back.
fn state_index(prev: u8, emoji: u8, ri: u8, incb: u8) -> usize {
    prev as usize + 60 * (emoji as usize + 3 * (ri as usize + 2 * incb as usize))
}

fn state_of(index: usize) -> (u8, u8, u8, u8) {
    (
        (index % 60) as u8,
        ((index / 60) % 3) as u8,
        ((index / 180) % 2) as u8,
        (index / 360) as u8,
    )
}

/// Every state reachable from the start, renumbered densely, and the packed
/// transition rows: for each state and class, `next_state << 1 | boundary`.
/// Only reachable states are kept, so the table stays small (a few hundred
/// rows rather than every theoretical combination).
fn transitions() -> (Vec<u16>, usize) {
    let initial = state_index(class_id(GCB_CONTROL, INCB_NONE), 0, 0, 0);
    let mut order = vec![initial];
    let mut ids = std::collections::HashMap::new();
    ids.insert(initial, 0usize);
    let mut next = 0usize;
    while next < order.len() {
        let (prev, emoji, ri, incb) = state_of(order[next]);
        for class in 0..(GCB_COUNT * 4) {
            let ((p, e, r, i), _) = step((prev, emoji, ri, incb), class);
            let target = state_index(p, e, r, i);
            if !ids.contains_key(&target) {
                ids.insert(target, order.len());
                order.push(target);
            }
        }
        next += 1;
    }
    let mut rows = vec![0u16; order.len() * 60];
    for (dense, state) in order.iter().enumerate() {
        let (prev, emoji, ri, incb) = state_of(*state);
        for class in 0..(GCB_COUNT * 4) {
            let ((p, e, r, i), boundary) = step((prev, emoji, ri, incb), class);
            let target = ids[&state_index(p, e, r, i)] as u16;
            rows[dense * 60 + class as usize] = (target << 1) | u16::from(boundary);
        }
    }
    (rows, order.len())
}

/// Whether `c` is one of the Myanmar marks that attach to the character
/// before it. Kept identical to the interpreter's `src/text` rule by
/// `probes`.
pub(crate) fn attaches_to_previous(c: char) -> bool {
    matches!(
        c as u32,
        0x102B..=0x103E
        | 0x1056..=0x1059
        | 0x105E..=0x1060
        | 0x1062..=0x1064
        | 0x1067..=0x106D
        | 0x1071..=0x1074
        | 0x1082..=0x108D
        | 0x108F
        | 0x109A..=0x109D
        | 0xAA7B..=0xAA7D
        | 0xA9E5
    )
}

/// Emit the class table, the transition rows and the scanning routines.
///
/// `rt_cluster_walk` is the whole rule engine: for each scalar it looks up the
/// class, reads one packed transition row and records whether a cluster starts
/// there, with the interpreter's Myanmar overlay applied. Every text operation
/// in the slice is built on `rt_cluster_scan` (walk once) and the cluster list.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let mut class_bytes = Vec::with_capacity(CLASS_RANGES.len() * 16);
    for (start, end, class) in CLASS_RANGES {
        class_bytes.extend_from_slice(&start.to_le_bytes());
        class_bytes.extend_from_slice(&end.to_le_bytes());
        class_bytes.extend_from_slice(&(*class as u32).to_le_bytes());
        class_bytes.extend_from_slice(&0u32.to_le_bytes());
    }
    let class_table = data.blob(&class_bytes);
    let class_count = CLASS_RANGES.len() as u32;

    let (rows, states) = transitions();
    let mut trans_bytes = Vec::with_capacity(rows.len() * 2);
    for row in &rows {
        trans_bytes.extend_from_slice(&row.to_le_bytes());
    }
    let trans_table = data.blob(&trans_bytes);
    let _ = states;

    let mut attach_ranges: Vec<(u32, u32)> = Vec::new();
    for cp in 0..=0x10FFFFu32 {
        let Some(c) = char::from_u32(cp) else {
            continue;
        };
        if !attaches_to_previous(c) {
            continue;
        }
        match attach_ranges.last_mut() {
            Some(last) if last.1 + 1 == cp => last.1 = cp,
            _ => attach_ranges.push((cp, cp)),
        }
    }
    let mut attach_bytes = Vec::with_capacity(attach_ranges.len() * 8);
    for (start, end) in &attach_ranges {
        attach_bytes.extend_from_slice(&start.to_le_bytes());
        attach_bytes.extend_from_slice(&end.to_le_bytes());
    }
    let attach_table = data.blob(&attach_bytes);
    let attach_count = attach_ranges.len() as u32;

    emit_utf8(code);
    emit_class(code, class_table, class_count);
    emit_attach(code, attach_table, attach_count);
    emit_walk(code, class_table, trans_table);
    emit_scan(code);
    emit_clusters_list(code);
    emit_find(code);
}

/// `rt_utf8`: `rsi` points at a UTF-8 scalar; `rax` is its code point and `rdx`
/// its byte length. The text is always valid UTF-8 (it came from a literal or
/// from joining valid pieces), so the lead byte decides the length.
fn emit_utf8(code: &mut Code) {
    code.label("rt_utf8");
    code.mov_imm32_zero(RCX, 0);
    code.load_byte_index(RAX, RSI, RCX);
    code.mov_rr(R8, RAX);
    code.mov_imm32(RDX, 1);
    code.cmp_imm32(RAX, 0x80);
    code.jcc(CC_B, "utf8_done");
    code.cmp_imm32(RAX, 0xE0);
    code.jcc(CC_B, "utf8_two");
    code.cmp_imm32(RAX, 0xF0);
    code.jcc(CC_B, "utf8_three");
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
    code.mov_imm32(RDX, 4);
    code.jmp("utf8_done");

    code.label("utf8_three");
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
    code.mov_imm32(RDX, 3);
    code.jmp("utf8_done");

    code.label("utf8_two");
    code.and_imm32(R8, 0x1F);
    code.shl_imm(R8, 6);
    code.add_imm8(RCX, 1);
    code.load_byte_index(RAX, RSI, RCX);
    code.and_imm32(RAX, 0x3F);
    code.or_rr(R8, RAX);
    code.mov_imm32(RDX, 2);

    code.label("utf8_done");
    code.mov_rr(RAX, R8);
    code.ret();
}

/// `rt_text_class`: `edi` is a code point; `rax` is its class byte, found by
/// halving the sorted range table.
fn emit_class(code: &mut Code, table: u32, count: u32) {
    code.label("rt_text_class");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.mov_data_address(R10, table);
    code.mov_imm32_zero(RCX, 0);
    code.mov_imm32(RDX, count as i32);
    code.label("class_loop");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "class_miss");
    code.mov_rr(R8, RCX);
    code.add_rr(R8, RDX);
    code.shr_imm(R8, 1);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 4);
    code.add_rr(R9, R10);
    code.load_u32(RAX, R9);
    code.cmp_rr(RDI, RAX);
    // Below this record's start: the answer, if any, is earlier.
    code.jcc(CC_B, "class_hi");
    code.add_imm8(R9, 4);
    code.load_u32(RAX, R9);
    code.cmp_rr(RDI, RAX);
    code.jcc(CC_BE, "class_hit");
    // Above this record's end: the answer, if any, is later.
    code.mov_rr(RCX, R8);
    code.add_imm8(RCX, 1);
    code.jmp("class_loop");
    code.label("class_hi");
    code.mov_rr(RDX, R8);
    code.jmp("class_loop");
    code.label("class_miss");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("class_hit");
    code.add_imm8(R9, 4);
    code.load_u32(RAX, R9);
    code.leave();
    code.ret();
}

/// `rt_text_attach`: `edi` is a code point; `rax` is 1 when it is one of
/// Myanmar's attaching marks, 0 otherwise.
fn emit_attach(code: &mut Code, table: u32, count: u32) {
    code.label("rt_text_attach");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.mov_data_address(R10, table);
    code.mov_imm32_zero(RCX, 0);
    code.mov_imm32(RDX, count as i32);
    code.label("attach_loop");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "attach_no");
    code.mov_rr(R8, RCX);
    code.add_rr(R8, RDX);
    code.shr_imm(R8, 1);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 3);
    code.add_rr(R9, R10);
    code.load_u32(RAX, R9);
    code.cmp_rr(RDI, RAX);
    // Below this range's start: the answer, if any, is earlier.
    code.jcc(CC_B, "attach_hi");
    code.add_imm8(R9, 4);
    code.load_u32(RAX, R9);
    code.cmp_rr(RDI, RAX);
    code.jcc(CC_BE, "attach_yes");
    // Above this range's end: the answer, if any, is later.
    code.mov_rr(RCX, R8);
    code.add_imm8(RCX, 1);
    code.jmp("attach_loop");
    code.label("attach_hi");
    code.mov_rr(RDX, R8);
    code.jmp("attach_loop");
    code.label("attach_yes");
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
    code.label("attach_no");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_cluster_walk`: `rdi` the first byte, `rsi` one past the last, `rdx` a
/// start array to fill (or 0 to only count); `rax` is the cluster count and,
/// when filling, `starts[count]` is the byte length. The state machine is the
/// packed transition table: one class lookup, one row, one shift.
fn emit_walk(code: &mut Code, class_table: u32, trans_table: u32) {
    code.label("rt_cluster_walk");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-32, RAX);
    code.store(-40, RAX);
    code.mov_imm32(RCX, 0x7FFFFFFF);
    code.store(-48, RCX);
    code.mov_data_address(R10, class_table);
    code.store(-64, R10);
    code.mov_data_address(R10, trans_table);
    code.store(-72, R10);
    code.store(-56, RDI);

    code.label("walk_loop");
    code.load(RAX, -56);
    code.load(RCX, -16);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "walk_done");
    code.mov_rr(RSI, RAX);
    code.call("rt_utf8");
    code.store(-80, RAX);
    code.store(-88, RDX);
    code.mov_rr(RDI, RAX);
    code.call("rt_text_class");
    code.load(RCX, -40);
    code.mov_rr(R8, RCX);
    code.mov_imm32(R9, 60);
    code.imul_rr(R8, R9);
    code.add_rr(R8, RAX);
    code.shl_imm(R8, 1);
    code.load(R10, -72);
    code.add_rr(R10, R8);
    code.load_u16(RAX, R10);
    code.mov_rr(R8, RAX);
    code.and_imm32(R8, 1);
    code.shr_imm(RAX, 1);
    code.store(-40, RAX);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "walk_no_start");
    code.load(RCX, -48);
    code.cmp_imm32(RCX, 0x7FFFFFFF);
    code.jcc(CC_E, "walk_start");
    code.load(RDI, -80);
    code.call("rt_text_attach");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "walk_no_start");
    code.load(RCX, -48);
    code.cmp_imm32(RCX, 0x1039);
    code.jcc(CC_E, "walk_no_start");

    code.label("walk_start");
    code.load(RDX, -24);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "walk_bump");
    code.load(RCX, -32);
    code.shl_imm(RCX, 3);
    code.add_rr(RCX, RDX);
    code.load(RAX, -56);
    code.load(R9, -8);
    code.sub_rr(RAX, R9);
    code.store_ptr(RCX, RAX);
    code.label("walk_bump");
    code.load(RAX, -32);
    code.inc(RAX);
    code.store(-32, RAX);

    code.label("walk_no_start");
    code.load(RAX, -56);
    code.load(RDX, -88);
    code.add_rr(RAX, RDX);
    code.store(-56, RAX);
    code.load(RAX, -80);
    code.store(-48, RAX);
    code.jmp("walk_loop");

    code.label("walk_done");
    code.load(RDX, -24);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "walk_return");
    code.load(RCX, -32);
    code.shl_imm(RCX, 3);
    code.add_rr(RCX, RDX);
    code.load(RAX, -16);
    code.load(R9, -8);
    code.sub_rr(RAX, R9);
    code.store_ptr(RCX, RAX);
    code.label("walk_return");
    code.load(RAX, -32);
    code.leave();
    code.ret();
}

/// `rt_cluster_scan`: `rax` is a string; `rax` is its cluster count and `rdx`
/// the byte offset each cluster starts at, with one more entry holding the
/// length. An ASCII text is one character per byte, the interpreter's own fast
/// path (so `\r\n` is two characters there and here).
fn emit_scan(code: &mut Code) {
    code.label("rt_cluster_scan");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RAX);
    code.load_ptr(RCX, RAX);
    code.store(-16, RCX);
    code.lea_disp8(R8, RAX, 8);
    code.store(-24, R8);
    code.mov_rr(R9, R8);
    code.add_rr(R9, RCX);
    code.store(-32, R9);
    code.mov_imm32_zero(R10, 0);
    code.label("scan_ascii_check");
    code.cmp_rr(R10, RCX);
    code.jcc(CC_AE, "scan_ascii");
    code.load_byte_index(RAX, R8, R10);
    code.cmp_imm32(RAX, 0x80);
    code.jcc(CC_AE, "scan_general");
    code.inc(R10);
    code.jmp("scan_ascii_check");

    code.label("scan_ascii");
    code.mov_rr(RDI, RCX);
    code.shl_imm(RDI, 3);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-64, RAX);
    code.load(RCX, -16);
    code.mov_imm32_zero(R10, 0);
    code.label("scan_fill");
    code.cmp_rr(R10, RCX);
    code.jcc(CC_A, "scan_fill_done");
    code.mov_rr(R8, R10);
    code.shl_imm(R8, 3);
    code.add_rr(R8, RAX);
    code.store_ptr(R8, R10);
    code.inc(R10);
    code.jmp("scan_fill");
    code.label("scan_fill_done");
    code.mov_rr(R8, RCX);
    code.shl_imm(R8, 3);
    code.add_rr(R8, RAX);
    code.store_ptr(R8, RCX);
    code.mov_rr(RDX, RAX);
    code.mov_rr(RAX, RCX);
    code.leave();
    code.ret();

    code.label("scan_general");
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.mov_imm32_zero(RDX, 0);
    code.call("rt_cluster_walk");
    code.store(-48, RAX);
    code.mov_rr(RDI, RAX);
    code.shl_imm(RDI, 3);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.load(RDX, -56);
    code.call("rt_cluster_walk");
    code.load(RAX, -48);
    code.load(RDX, -56);
    code.leave();
    code.ret();
}

/// `rt_clusters_list`: `rax` is a string; the answer is a fresh list of its
/// clusters, each a fresh arena string, in order. This is `split(text, "")`,
/// the sequence `for ch in text` walks, and the base every other text
/// operation in the slice is built on.
fn emit_clusters_list(code: &mut Code) {
    use crate::runtime::value::{TAG_LIST, TAG_STR};

    code.label("rt_clusters_list");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RAX);
    code.call("rt_cluster_scan");
    code.store(-16, RAX);
    code.store(-24, RDX);
    code.mov_rr(RDI, RAX);
    code.shl_imm(RDI, 4);
    code.add_imm8(RDI, 16);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-40, RAX);

    code.label("cl_loop");
    code.load(RCX, -40);
    code.load(RDX, -16);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "cl_done");
    code.load(R8, -24);
    code.mov_rr(R9, RCX);
    code.shl_imm(R9, 3);
    code.add_rr(R9, R8);
    code.load_ptr(R10, R9);
    code.add_imm8(R9, 8);
    code.load_ptr(R11, R9);
    code.mov_rr(RDI, R11);
    code.sub_rr(RDI, R10);
    code.store(-48, RDI);
    code.store(-56, R10);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-64, RAX);
    code.load(RDX, -48);
    code.store_ptr_disp32(RAX, 0, RDX);
    code.load(RSI, -8);
    code.lea_disp8(RSI, RSI, 8);
    code.load(R10, -56);
    code.add_rr(RSI, R10);
    code.lea_disp8(RDI, RAX, 8);
    code.load(RCX, -48);
    code.rep_movsb();
    code.load(RCX, -32);
    code.load(RDX, -40);
    code.shl_imm(RDX, 4);
    code.add_rr(RCX, RDX);
    code.mov_imm32(R8, TAG_STR as i32);
    code.store_ptr_disp32(RCX, 16, R8);
    code.load(RAX, -64);
    code.store_ptr_disp32(RCX, 24, RAX);
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.jmp("cl_loop");

    code.label("cl_done");
    code.load(RAX, -32);
    code.leave();
    code.ret();
}

/// `rt_find_str`: `rax` the text, `rdx` the needle; the answer is the cluster
/// index of the first occurrence, or -1. The byte search is the interpreter's
/// `str::find`; the prefix before the hit is counted in clusters, which is what
/// its `find` answers.
fn emit_find(code: &mut Code) {
    code.label("rt_find_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RAX);
    code.store(-16, RDX);
    code.load_ptr(RCX, RAX);
    code.store(-24, RCX);
    code.load_ptr(RCX, RDX);
    code.store(-32, RCX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "find_zero");
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_B, "find_none");
    code.load(RAX, -8);
    code.lea_disp8(R8, RAX, 8);
    code.store(-40, R8);
    code.load(RAX, -16);
    code.lea_disp8(R8, RAX, 8);
    code.store(-48, R8);
    code.mov_imm32_zero(RAX, 0);
    code.store(-56, RAX);

    code.label("find_loop");
    code.load(RAX, -56);
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.sub_rr(RCX, RDX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_A, "find_none");
    code.mov_imm32_zero(RCX, 0);
    code.store(-64, RCX);
    code.label("find_cmp");
    code.load(RCX, -64);
    code.load(RDX, -32);
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "find_hit");
    code.load(RAX, -40);
    code.load(R8, -56);
    code.add_rr(RAX, R8);
    code.load_byte_index(R9, RAX, RCX);
    code.load(RAX, -48);
    code.load_byte_index(R10, RAX, RCX);
    code.cmp_rr(R9, R10);
    code.jcc(CC_NE, "find_next");
    code.load(RAX, -64);
    code.inc(RAX);
    code.store(-64, RAX);
    code.jmp("find_cmp");
    code.label("find_next");
    code.load(RAX, -56);
    code.inc(RAX);
    code.store(-56, RAX);
    code.jmp("find_loop");

    code.label("find_hit");
    code.load(RDI, -40);
    code.load(RSI, -56);
    code.add_rr(RSI, RDI);
    code.mov_imm32_zero(RDX, 0);
    code.call("rt_cluster_walk");
    code.leave();
    code.ret();
    code.label("find_zero");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("find_none");
    code.mov_imm32(RCX, -1);
    code.mov_rr(RAX, RCX);
    code.leave();
    code.ret();
}

#[cfg(test)]
mod probes {
    use super::*;
    use unicode_segmentation::UnicodeSegmentation;

    const A: &str = "a";
    const ZWJ: &str = "\u{200d}";
    const EMOJI: &str = "\u{1f600}";
    const PREPEND: &str = "\u{0600}";
    const L: &str = "\u{1100}";
    const V: &str = "\u{1161}";
    const T: &str = "\u{11a8}";
    const LV: &str = "\u{ac00}";
    const KA: &str = "\u{0915}";
    const DEV_VIRAMA: &str = "\u{094d}";

    /// Whether the parts form exactly one grapheme cluster.
    fn one(parts: &[&str]) -> bool {
        let joined = parts.concat();
        let mut graphemes = joined.graphemes(true);
        graphemes.next().is_some() && graphemes.next().is_none()
    }

    /// The class the crate gives `c`, by probing the rules' own behaviour.
    fn probe(c: char) -> u8 {
        let s = c.to_string();
        let text = s.as_str();
        if c == '\r' {
            return class_id(GCB_CR, INCB_NONE);
        }
        if c == '\n' {
            return class_id(GCB_LF, INCB_NONE);
        }
        let gcb = if one(&[A, text]) {
            if c == '\u{200d}' {
                GCB_ZWJ
            } else if one(&[EMOJI, text, ZWJ, EMOJI]) {
                GCB_EXTEND
            } else {
                GCB_SPACING
            }
        } else if one(&[text, A]) {
            GCB_PREPEND
        } else if (0x1F1E6..=0x1F1FF).contains(&(c as u32)) {
            GCB_RI
        } else if one(&[EMOJI, ZWJ, text]) {
            GCB_EXTPICT
        } else {
            let e = one(&[text, V]);
            let f = one(&[text, T]);
            let b = one(&[LV, text]);
            if e && !f {
                GCB_L
            } else if e && f && !b {
                GCB_LV
            } else if e && f && b {
                GCB_V
            } else if !e && f && b {
                GCB_T
            } else if !e && f && !b {
                GCB_LVT
            } else if !one(&[PREPEND, text]) {
                GCB_CONTROL
            } else {
                GCB_OTHER
            }
        };
        // The Indic conjunct kinds: a linker joins two consonants, a
        // consonant is only a consonant when nothing else claims it, and an
        // InCB extend keeps a conjunct chain open without being a consonant.
        let incb = if one(&[KA, text, KA]) {
            INCB_LINKER
        } else if gcb == GCB_OTHER && one(&[KA, DEV_VIRAMA, text]) {
            INCB_CONSONANT
        } else if one(&[KA, DEV_VIRAMA, text, DEV_VIRAMA, KA]) {
            INCB_EXTEND
        } else {
            INCB_NONE
        };
        class_id(gcb, incb)
    }

    /// Every scalar's class, packed into ranges -- exactly what the generated
    /// table holds.
    fn ranges() -> Vec<(u32, u32, u8)> {
        let mut out: Vec<(u32, u32, u8)> = Vec::new();
        let mut previous: Option<u8> = None;
        for cp in 0..=0x10FFFFu32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            let class = probe(c);
            match out.last_mut() {
                Some(last) if previous == Some(class) && last.1 + 1 == cp => last.1 = cp,
                _ => out.push((cp, cp, class)),
            }
            previous = Some(class);
        }
        out
    }

    /// The interpreter's own answers: its ASCII fast path counts bytes, and
    /// anything else goes through `src/text`'s boundaries.
    fn interpreter_starts(text: &str) -> Vec<usize> {
        if text.is_ascii() {
            return (0..text.len()).collect();
        }
        let mut out = Vec::new();
        let mut offset = 0usize;
        while let Some(cluster) = crate::text::at(text, out.len()) {
            out.push(offset);
            offset += cluster.len();
        }
        out
    }

    /// The table the runtime carries is the crate's own classification.
    #[test]
    fn the_class_table_matches_the_crate() {
        let derived = ranges();
        if std::env::var("AKKHARA_DUMP_TABLE").is_ok() {
            let mut text = String::new();
            text.push_str(
                "/// Generated from `unicode_segmentation`'s own classification by the\n\
                 /// `probes` test in `src/runtime/text.rs`; regenerate with\n\
                 /// `AKKHARA_DUMP_TABLE=1 cargo test the_class_table_matches_the_crate`.\n\
                 pub(crate) const CLASS_RANGES: &[(u32, u32, u8)] = &[\n",
            );
            for (start, end, class) in &derived {
                text.push_str(&format!("    (0x{start:X}, 0x{end:X}, {class}),\n"));
            }
            text.push_str("];\n");
            std::fs::write("src/runtime/text_table.rs", text).expect("the table");
        }
        assert_eq!(derived, CLASS_RANGES, "the class table is stale");
    }

    /// The rules, run over the table, agree with `src/text` -- the engine
    /// every interpreter measurement already goes through.
    #[test]
    fn the_rules_match_the_interpreter() {
        let cases = [
            "မြန်မာ",
            "မင်္ဂလာပါ",
            "ကျန်ရှိ",
            "क्ष",
            "क्षत्रिय",
            "नमस्ते",
            "각",
            "가",
            "각",
            "🇲🇲🇬🇧",
            "🇲🇲🇬🇧🇺🇸",
            "👨‍👩‍👧",
            "👍🏽",
            "🏳️‍🌈",
            "a\u{301}",
            "e\u{301}x",
            "กำ",
            "ກຳ",
            "",
            "hello",
            "a b\tc\n",
            "\r\n",
            "\u{0600}1",
            "क्\u{200d}ष",
        ];
        for text in cases {
            assert_eq!(
                starts(text),
                interpreter_starts(text),
                "clusters of {text:?}"
            );
        }
    }

    /// Scalars on their own, and each one next to a base: this covers every
    /// class boundary the table can produce, not only the curated corpus.
    #[test]
    fn every_scalar_clusters_like_the_interpreter() {
        for cp in 0..=0x10FFFFu32 {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            for text in [c.to_string(), format!("a{c}"), format!("{c}a")] {
                assert_eq!(
                    starts(&text).len(),
                    interpreter_starts(&text).len(),
                    "clusters of {text:?}"
                );
            }
        }
    }
}
