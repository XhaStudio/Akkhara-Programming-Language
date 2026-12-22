//! `print` for the native slice: an int in decimal, a bool as `true`/`false`,
//! a string as its bytes, each followed by the newline the interpreter's
//! `print` statement adds.
//!
//! Values are one word: a string is the address of `{ length: u64, bytes... }`
//! in the constant pool, so printing a string is one `write` of a known length.

use crate::backend::x86_64::{Code, Data, Import, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::backend::x86_64::{CC_E, CC_NE, CC_NS};
use crate::runtime::Target;

/// Where the platform shims live: offsets in `.data` of the loader-filled
/// slots, or `None` on Linux where the shims are syscalls.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Platform {
    pub(crate) handle: Option<u32>,
    pub(crate) write: Option<u32>,
    /// `ReadFile`, the console reader `input` uses.
    pub(crate) read: Option<u32>,
    pub(crate) exit: Option<u32>,
    /// The heap's `VirtualAlloc`, which `heap.rs` calls when a chunk is full.
    pub(crate) virtual_alloc: Option<u32>,
    /// `Sleep`, which `time.rs` calls for `စောင့်`.
    pub(crate) sleep: Option<u32>,
    /// `GetSystemTimeAsFileTime`, which `time.rs` calls for `ယခု`.
    pub(crate) now: Option<u32>,
    /// `SetConsoleOutputCP`, which `rt_console_init` calls so UTF-8 bytes
    /// written to the Windows console show as text (Myanmar included).
    pub(crate) set_output_cp: Option<u32>,
    /// `SetConsoleCP`, the matching input codepage for `input`.
    pub(crate) set_input_cp: Option<u32>,
}

/// Reserve the slots the Windows shims call through. They are reserved first
/// and contiguously, because the image writer builds one import descriptor
/// whose `FirstThunk` array is exactly these slots.
pub(crate) fn declare_imports(
    data: &mut Data,
    imports: &mut Vec<Import>,
    target: Target,
) -> Platform {
    match target {
        Target::LinuxX86_64 | Target::MacX86_64 => Platform::default(),
        Target::WindowsX86_64 => {
            let handle = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "GetStdHandle",
                slot: handle,
            });
            let write = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "WriteFile",
                slot: write,
            });
            let read = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "ReadFile",
                slot: read,
            });
            let exit = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "ExitProcess",
                slot: exit,
            });
            let virtual_alloc = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "VirtualAlloc",
                slot: virtual_alloc,
            });
            let sleep = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "Sleep",
                slot: sleep,
            });
            let now = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "GetSystemTimeAsFileTime",
                slot: now,
            });
            let set_output_cp = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "SetConsoleOutputCP",
                slot: set_output_cp,
            });
            let set_input_cp = data.reserve_slot();
            imports.push(Import {
                dll: "kernel32.dll",
                name: "SetConsoleCP",
                slot: set_input_cp,
            });
            Platform {
                handle: Some(handle),
                write: Some(write),
                read: Some(read),
                exit: Some(exit),
                virtual_alloc: Some(virtual_alloc),
                sleep: Some(sleep),
                now: Some(now),
                set_output_cp: Some(set_output_cp),
                set_input_cp: Some(set_input_cp),
            }
        }
    }
}

/// `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE` for `GetStdHandle`, and the
/// matching Linux file descriptors.
const STDOUT: (u32, u32) = (1, -11i32 as u32);
const STDERR: (u32, u32) = (2, -12i32 as u32);

/// `write(ptr = rax, length = rcx)` to stdout and to stderr, then
/// `exit(code = rax)`.
pub(crate) fn emit_write_and_exit(code: &mut Code, platform: &Platform, target: Target) {
    emit_write(code, platform, target, "rt_write", STDOUT);
    emit_write(code, platform, target, "rt_write_err", STDERR);

    code.label("rt_exit");
    match platform.exit {
        None => {
            code.mov_rr(RDI, RAX);
            // Linux: exit is syscall 60. Darwin: BSD syscall 1, class bit set.
            match target {
                Target::MacX86_64 => code.mov_imm64(RAX, 0x200_0001),
                _ => code.mov_imm32_zero(RAX, 60),
            }
            code.syscall();
            code.ud2();
        }
        Some(exit) => {
            code.push(RBP);
            code.mov_rbp_rsp();
            code.mov_rr(RCX, RAX);
            call_import(code, exit);
            code.ud2();
        }
    }
}

/// `rt_console_init`: switch a Windows console to UTF-8 so text the program
/// prints shows its real characters instead of the current codepage's
/// mojibake. This is what `main` calls first; on Linux it does nothing and is
/// not emitted.
pub(crate) fn emit_console_init(code: &mut Code, platform: &Platform) {
    code.label("rt_console_init");
    code.push(RBP);
    code.mov_rbp_rsp();
    if let Some(slot) = platform.set_output_cp {
        code.mov_imm32_zero(RCX, 65001);
        call_import(code, slot);
    }
    if let Some(slot) = platform.set_input_cp {
        code.mov_imm32_zero(RCX, 65001);
        call_import(code, slot);
    }
    code.leave();
    code.ret();
}

/// One `write` routine: `write(pointer = rax, length = rcx)` to `stream`.
fn emit_write(
    code: &mut Code,
    platform: &Platform,
    target: Target,
    label: &str,
    stream: (u32, u32),
) {
    code.label(label);
    match platform.handle {
        None => {
            // Linux: write(fd, ptr, len), syscall 1. Darwin: syscall 4 with
            // the BSD class bit (0x2000000).
            code.mov_rr(RDX, RCX);
            code.mov_rr(RSI, RAX);
            code.mov_imm32_zero(RDI, stream.0);
            match target {
                Target::MacX86_64 => code.mov_imm64(RAX, 0x200_0004),
                _ => code.mov_imm32_zero(RAX, 1),
            }
            code.syscall();
            code.ret();
        }
        Some(handle) => {
            // Windows x64: the arguments go in rcx/rdx/r8/r9, the fifth on the
            // stack. The frame is 0x30 so both calls stay 16-byte aligned.
            code.push(RBP);
            code.mov_rbp_rsp();
            code.sub_rsp(0x30);
            code.mov_rr(R8, RCX);
            code.mov_rr(RDX, RAX);
            code.mov_imm32_zero(RCX, stream.1);
            call_import(code, handle);
            code.mov_rr(RCX, RAX);
            code.lea_disp8(R9, RBP, -8);
            code.store_zero_rsp(0x20);
            if let Some(write) = platform.write {
                call_import(code, write);
            }
            code.leave();
            code.ret();
        }
    }
}

/// `call` through an import slot: the loader left the routine's address in
/// the `.data` word, so the call is an indirect one through it.
pub(crate) fn call_import(code: &mut Code, slot: u32) {
    code.mov_data_address(RAX, slot);
    code.load_ptr(RAX, RAX);
    code.call_rax();
}

/// The integer writers: `rt_write_int` to stdout and `rt_write_int_err` to
/// stderr, both without a trailing newline. `rt_print_int` adds the newline
/// the `print` statement uses, and `rt_write_newline` is the shared ending.
pub(crate) fn emit_int(code: &mut Code, data: &mut Data) {
    let newline = data.intern("\n");
    emit_int_body(code, "rt_write_int", "rt_write");
    emit_int_body(code, "rt_write_int_err", "rt_write_err");

    code.label("rt_write_newline");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.mov_data_address(RAX, newline + 8);
    code.mov_imm32(RCX, 1);
    code.call("rt_write");
    code.leave();
    code.ret();

    code.label("rt_print_int");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.call("rt_write_int");
    code.call("rt_write_newline");
    code.leave();
    code.ret();
}

fn emit_int_body(code: &mut Code, label: &str, write: &str) {
    code.label(label);
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.lea_disp8(RSI, RBP, -1);
    code.mov_rr(R10, RAX);
    code.mov_imm32_zero(R11, 0);
    code.test_rr(R10, R10);
    code.jcc(CC_NS, &format!("{label}_abs"));
    code.neg(R10);
    code.mov_imm32_zero(R11, 1);
    code.label(&format!("{label}_abs"));
    code.mov_rr(RAX, R10);
    code.mov_imm32(RCX, 10);
    code.label(&format!("{label}_loop"));
    code.xor_rr(RDX, RDX);
    code.div(RCX);
    code.add_imm8(RDX, b'0' as i8);
    code.store_byte(RSI, RDX);
    code.dec(RSI);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, &format!("{label}_loop"));
    code.test_rr(R11, R11);
    code.jcc(CC_E, &format!("{label}_done"));
    code.store_byte_imm(RSI, b'-');
    code.dec(RSI);
    code.label(&format!("{label}_done"));
    code.lea_disp8(RAX, RSI, 1);
    code.mov_rr(RCX, RBP);
    code.sub_rr(RCX, RSI);
    code.sub_imm8(RCX, 1);
    code.call(write);
    code.leave();
    code.ret();
}

pub(crate) fn emit_bool(code: &mut Code, data: &mut Data) {
    // The interpreter prints booleans capitalized, so the generated program does too.
    let yes = data.intern("True");
    let no = data.intern("False");
    code.label("rt_write_bool");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "bool_false");
    code.mov_data_address(RAX, yes + 8);
    code.mov_imm32(RCX, 4);
    code.call("rt_write");
    code.jmp("bool_end");
    code.label("bool_false");
    code.mov_data_address(RAX, no + 8);
    code.mov_imm32(RCX, 5);
    code.call("rt_write");
    code.label("bool_end");
    code.pop(RBP);
    code.ret();

    code.label("rt_print_bool");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.call("rt_write_bool");
    code.call("rt_write_newline");
    code.leave();
    code.ret();
}

pub(crate) fn emit_str(code: &mut Code, data: &mut Data) {
    let quote = data.intern("\"");
    code.label("rt_write_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.load_ptr(RCX, RAX);
    code.lea_disp8(RAX, RAX, 8);
    code.call("rt_write");
    code.pop(RBP);
    code.ret();

    // The same routine on stderr, for a run-time diagnostic that quotes a
    // string (an unknown dict key).
    code.label("rt_write_str_err");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.load_ptr(RCX, RAX);
    code.lea_disp8(RAX, RAX, 8);
    code.call("rt_write_err");
    code.pop(RBP);
    code.ret();

    // A string printed inside a collection: the interpreter's `repr` quotes
    // it, while a top-level `print` writes the bytes raw.
    code.label("rt_write_str_quoted");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(16);
    code.store(-8, RAX);
    code.mov_data_address(RAX, quote + 8);
    code.mov_imm32(RCX, 1);
    code.call("rt_write");
    code.load(RAX, -8);
    code.call("rt_write_str");
    code.mov_data_address(RAX, quote + 8);
    code.mov_imm32(RCX, 1);
    code.call("rt_write");
    code.leave();
    code.ret();

    code.label("rt_print_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.call("rt_write_str");
    code.call("rt_write_newline");
    code.leave();
    code.ret();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_declares_the_console_codepage_imports() {
        let mut data = Data::default();
        let mut imports = Vec::new();
        let platform = declare_imports(&mut data, &mut imports, Target::WindowsX86_64);
        let names: Vec<&str> = imports.iter().map(|import| import.name).collect();
        assert!(names.contains(&"SetConsoleOutputCP"), "{:?}", names);
        assert!(names.contains(&"SetConsoleCP"), "{:?}", names);
        assert!(platform.set_output_cp.is_some());
        assert!(platform.set_input_cp.is_some());
        let mut linux_imports = Vec::new();
        let linux = declare_imports(&mut Data::default(), &mut linux_imports, Target::LinuxX86_64);
        assert!(linux_imports.is_empty());
        assert!(linux.set_output_cp.is_none());
        let mut mac_imports = Vec::new();
        let mac = declare_imports(&mut Data::default(), &mut mac_imports, Target::MacX86_64);
        assert!(mac_imports.is_empty());
        assert!(mac.set_output_cp.is_none());
    }
}
