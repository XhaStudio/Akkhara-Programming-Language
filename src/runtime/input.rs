//! `input(prompt)` for compiled programs: one line of console input.
//!
//! The prompt is written first, without a newline (the interpreter's `input`
//! does the same), and the answer is read from standard input one byte at a
//! time until a newline or the end of the file. `\r\n` and `\n` both end the
//! line and the terminator is not part of the answer. The bytes are copied into
//! a fresh string descriptor `{ length: u64, bytes... }`, so the answer is an
//! ordinary text value.
//!
//! Windows reaches console input through `GetStdHandle(STD_INPUT_HANDLE)` and
//! `ReadFile`; Linux uses `read(0, ...)`.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{
    Code, Data, R10, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI,
};
use crate::runtime::print::{call_import, Platform};
use crate::runtime::Target;

/// `STD_INPUT_HANDLE` for `GetStdHandle`.
const STDIN: u32 = -10i32 as u32;
/// The longest line the routine keeps. A longer answer is cut here.
const LIMIT: u32 = 4096;

/// Emit `rt_input`: `rdi` is the prompt's descriptor, the answer's descriptor
/// comes back in `rax`.
pub(crate) fn emit(code: &mut Code, data: &mut Data, target: Target, platform: &Platform) {
    let buffer = data.reserve_arena(LIMIT as usize);

    code.label("rt_input");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    // Print the prompt as its bytes, with no newline.
    code.mov_rr(RAX, RDI);
    code.call("rt_write_str");
    // -8 the answer's length so far, -16 the stdin handle (Windows),
    // -24 the byte count `ReadFile` writes, -32 the fresh descriptor, -40 the
    // flag that says the last byte was `\r` (so a `\n` after it is dropped).
    code.xor_rr(RAX, RAX);
    code.store(-8, RAX);
    code.store(-40, RAX);
    if target == Target::WindowsX86_64 {
        if let Some(handle) = platform.handle {
            code.mov_imm32_zero(RCX, STDIN);
            call_import(code, handle);
            code.store(-16, RAX);
        }
    }

    code.label("rt_input_read");
    match target {
        Target::LinuxX86_64 | Target::MacX86_64 => {
            // read(0, buffer + length, 1): syscall 0 on Linux, 3 on Darwin.
            code.mov_imm32_zero(RDI, 0);
            code.mov_data_address(RSI, buffer);
            code.load(RCX, -8);
            code.add_rr(RSI, RCX);
            code.mov_imm32_zero(RDX, 1);
            match target {
                Target::MacX86_64 => code.mov_imm64(RAX, 0x200_0003),
                _ => code.mov_imm32_zero(RAX, 0),
            }
            code.syscall();
            code.test_rr(RAX, RAX);
            code.jcc(CC_LE, "rt_input_done");
        }
        Target::WindowsX86_64 => {
            // ReadFile(handle, buffer + length, 1, &count, NULL)
            code.load(RCX, -16);
            code.mov_data_address(RDX, buffer);
            code.load(R10, -8);
            code.add_rr(RDX, R10);
            code.mov_imm32_zero(R8, 1);
            code.lea_disp8(R9, RBP, -24);
            code.xor_rr(RAX, RAX);
            code.store_zero_rsp(0x20);
            if let Some(read) = platform.read {
                call_import(code, read);
            } else {
                code.jmp("rt_input_done");
            }
            // `ReadFile` fails (`FALSE`) at the end of a pipe as well as
            // succeeding with no bytes, and its count word is then stale.
            code.test_rr(RAX, RAX);
            code.jcc(CC_E, "rt_input_done");
            code.load(RCX, -24);
            code.test_rr(RCX, RCX);
            code.jcc(CC_E, "rt_input_done");
        }
    }
    // The byte just read is the end of the line?
    code.mov_data_address(RDX, buffer);
    code.load(RCX, -8);
    code.add_rr(RDX, RCX);
    code.xor_rr(RCX, RCX);
    code.load_byte_index(RAX, RDX, RCX);
    // A `\n` right after a `\r` is part of that line ending, not a second
    // (empty) line, so it is dropped.
    code.load(RCX, -40);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "rt_input_check_end");
    code.cmp_imm8(RAX, 10);
    code.jcc(CC_E, "rt_input_done");
    // Not an LF: the byte is ordinary data, and the flag is cleared.
    code.xor_rr(RCX, RCX);
    code.store(-40, RCX);
    code.label("rt_input_check_end");
    code.cmp_imm8(RAX, 10);
    code.jcc(CC_E, "rt_input_done");
    code.cmp_imm8(RAX, 13);
    code.jcc(CC_NE, "rt_input_keep");
    // `\r`: the answer ends here, and the next byte is checked for `\n`.
    code.mov_imm32_zero(RCX, 1);
    code.store(-40, RCX);
    code.jmp("rt_input_read");
    code.label("rt_input_keep");
    // One more byte, unless the buffer is full.
    code.load(RCX, -8);
    code.inc(RCX);
    code.store(-8, RCX);
    code.cmp_imm32(RCX, LIMIT as i32);
    code.jcc(CC_E, "rt_input_done");
    code.jmp("rt_input_read");

    // `rt_alloc(length + 8)`, then the length and the bytes.
    code.label("rt_input_done");
    code.load(RDI, -8);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.mov_data_address(RSI, buffer);
    code.load(RCX, -8);
    code.rep_movsb();
    code.load(RAX, -32);
    code.leave();
    code.ret();
}
