//! The `file` / `ဖိုင်` library in compiled programs.
//!
//! Eight calls, the same eight `crate::stdlib::file` answers for the
//! interpreter: `read`, `lines`, `write`, `append`, `exists`, `list`, `size`
//! and `delete`. Every one works on UTF-8 text and a path written in Myanmar
//! script, so a compiled program reaches the same files an interpreting run
//! does.
//!
//! * Windows goes through `kernel32.dll` (`CreateFileW`, `ReadFile`,
//!   `WriteFile`, `FindFirstFileW`, ...). A path is converted to UTF-16 with
//!   `MultiByteToWideChar`, so a Myanmar file name is a real file name rather
//!   than a byte string the ANSI code page mangles.
//! * Linux uses the `open`, `read`, `write`, `close`, `stat`, `access`,
//!   `unlink` and `getdents64` syscalls.
//!
//! A failure raises the interpreter's own sentence, byte for byte:
//! `E140`/`E141`/`E142`/`E143`/`E145`, with the source line, the quoted path
//! and the operating system's reason. On Windows the reason is the text
//! `FormatMessageW` gives, which is the text `std::io::Error` prints; on Linux
//! it is the `strerror` wording of the common errors. A file that is not valid
//! UTF-8 raises the interpreter's `"<path> is not valid UTF-8 text"` instead.
//!
//! Every routine is called from the generated `main` with the path's string
//! descriptor in `rdi` and the source line in `rsi`; `rt_file_store` also takes
//! the text to write in `rsi` and the source line in `rdx`. The answer is a
//! string descriptor (`read`), a list descriptor (`lines`, `list`), an int
//! (`size`) or 0/1 (`exists`).

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, Import, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};
use crate::runtime::print::call_import;
use crate::runtime::value::{TAG_LIST, TAG_STR};
use crate::runtime::Target;

/// The `kernel32.dll` entry points the file library calls, as loader-filled
/// `.data` slots. Every one is `None` on Linux, where the same work is a
/// syscall.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct FileApi {
    pub(crate) multi_to_wide: Option<u32>,
    pub(crate) wide_to_multi: Option<u32>,
    pub(crate) create_file: Option<u32>,
    pub(crate) read_file: Option<u32>,
    pub(crate) write_file: Option<u32>,
    pub(crate) close_handle: Option<u32>,
    pub(crate) delete_file: Option<u32>,
    pub(crate) get_attributes_ex: Option<u32>,
    pub(crate) find_first: Option<u32>,
    pub(crate) find_next: Option<u32>,
    pub(crate) find_close: Option<u32>,
    pub(crate) get_last_error: Option<u32>,
    pub(crate) format_message: Option<u32>,
}

/// `GENERIC_READ`, `GENERIC_WRITE`, `FILE_APPEND_DATA`, `FILE_SHARE_*`.
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_APPEND_DATA: u32 = 0x0000_0004;
const FILE_SHARE_ALL: u32 = 7;
/// `FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS`: a directory opens,
/// as `std::fs` opens it, and a plain file behaves as usual.
const FILE_ATTRIBUTE_NORMAL_BACKUP: u32 = 0x0200_0080;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const OPEN_ALWAYS: u32 = 4;
/// `FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS`.
const FORMAT_MESSAGE_SYSTEM: u32 = 0x1200;
const CP_UTF8: u32 = 65001;

/// The interned sentences `rt_file_fail` assembles around the path.
struct Ids {
    prefix: [u32; 5],
    head: [u32; 5],
    sep: [u32; 5],
    identity: [u32; 5],
}

/// The small strings the calls above need.
struct Words {
    not_text: u32,
    open_paren: u32,
    close_paren: u32,
    os_pre: u32,
    unknown: u32,
    star: u32,
    star_back: u32,
    unknown_error: u32,
}

/// Reserve the import slots. They are taken before any string is interned, so
/// the image's `FirstThunk` array stays contiguous.
pub(crate) fn declare_imports(
    data: &mut Data,
    imports: &mut Vec<Import>,
    target: Target,
) -> FileApi {
    match target {
        Target::LinuxX86_64 | Target::MacX86_64 => FileApi::default(),
        Target::WindowsX86_64 => FileApi {
            multi_to_wide: Some(import(data, imports, "MultiByteToWideChar")),
            wide_to_multi: Some(import(data, imports, "WideCharToMultiByte")),
            create_file: Some(import(data, imports, "CreateFileW")),
            read_file: Some(import(data, imports, "ReadFile")),
            write_file: Some(import(data, imports, "WriteFile")),
            close_handle: Some(import(data, imports, "CloseHandle")),
            delete_file: Some(import(data, imports, "DeleteFileW")),
            get_attributes_ex: Some(import(data, imports, "GetFileAttributesExW")),
            find_first: Some(import(data, imports, "FindFirstFileW")),
            find_next: Some(import(data, imports, "FindNextFileW")),
            find_close: Some(import(data, imports, "FindClose")),
            get_last_error: Some(import(data, imports, "GetLastError")),
            format_message: Some(import(data, imports, "FormatMessageW")),
        },
    }
}

fn import(data: &mut Data, imports: &mut Vec<Import>, name: &'static str) -> u32 {
    let slot = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name,
        slot,
    });
    slot
}

/// Emit the whole file library.
pub(crate) fn emit(code: &mut Code, data: &mut Data, target: Target, api: FileApi) {
    let ids = Ids {
        prefix: [
            data.intern("E140 လိုင်း "),
            data.intern("E141 လိုင်း "),
            data.intern("E142 လိုင်း "),
            data.intern("E143 လိုင်း "),
            data.intern("E145 လိုင်း "),
        ],
        head: [
            data.intern(" တွင် ဖိုင် \""),
            data.intern(" တွင် ဖိုင် \""),
            data.intern(" တွင် ဖိုင် \""),
            data.intern(" တွင် ဖိုဒါ \""),
            data.intern(" တွင် ဖိုင် \""),
        ],
        sep: [
            data.intern("\" ကို ဖတ်၍မရပါ - "),
            data.intern("\" ကို ရေး၍မရပါ - "),
            data.intern("\" ကို ဖျက်၍မရပါ - "),
            data.intern("\" ထဲက စာရင်းကို ဖတ်၍မရပါ - "),
            data.intern("\" ၏ အရွယ်ကို ဖတ်၍မရပါ - "),
        ],
        identity: [
            data.intern("E140"),
            data.intern("E141"),
            data.intern("E142"),
            data.intern("E143"),
            data.intern("E145"),
        ],
    };
    let words = Words {
        not_text: data.intern(" is not valid UTF-8 text"),
        open_paren: data.intern(" ("),
        close_paren: data.intern(")"),
        os_pre: data.intern(" (os error "),
        unknown: data.intern("<unknown>"),
        star: data.intern("*"),
        star_back: data.intern("\\*"),
        unknown_error: data.intern("Unknown error "),
    };

    emit_utf8_ok(code);
    emit_list_build(code);
    emit_fail(code, &ids);
    match target {
        Target::WindowsX86_64 => {
            emit_windows_path(code, &api);
            emit_windows_detail(code, &api, &words);
            emit_windows_read(code, &api, &words);
            emit_windows_store(code, &api, &words);
            emit_windows_exists(code, &api);
            emit_windows_size(code, &api);
            emit_windows_delete(code, &api, &words);
            emit_windows_list(code, &api, &words);
        }
        Target::LinuxX86_64 | Target::MacX86_64 => {
            emit_linux_path(code);
            emit_linux_detail(code, data, &words);
            emit_linux_read(code, &words);
            emit_linux_store(code, &words);
            emit_linux_exists(code);
            emit_linux_size(code, &words);
            emit_linux_delete(code, &words);
            emit_linux_list(code, &words);
        }
    }
    emit_lines(code);
}

/// `rt_file_fail`: `rdi` picks the sentence (0 read, 1 write, 2 delete, 3
/// list, 4 size), `rsi` the line, `rdx` the path's descriptor and `rcx` the
/// operating system's reason. Nothing is returned: the pending error is the
/// answer, exactly as a raise written at that spot is.
fn emit_fail(code: &mut Code, ids: &Ids) {
    code.label("rt_file_fail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    for kind in 0..5 {
        code.load(RAX, -8);
        code.cmp_imm32(RAX, kind);
        code.jcc(CC_E, &format!("file_fail_k{kind}"));
    }
    code.jmp("file_fail_k0");
    for kind in 0..5u32 {
        code.label(&format!("file_fail_k{kind}"));
        code.mov_data_address(RAX, ids.prefix[kind as usize]);
        code.store(-40, RAX);
        code.mov_data_address(RAX, ids.head[kind as usize]);
        code.store(-48, RAX);
        code.mov_data_address(RAX, ids.sep[kind as usize]);
        code.store(-56, RAX);
        code.mov_data_address(RAX, ids.identity[kind as usize]);
        code.store(-64, RAX);
        code.jmp("file_fail_build");
    }
    code.label("file_fail_build");
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_init");
    append_slot(code, -96, -40);
    code.load(RAX, -16);
    code.call("rt_str_int");
    append_reg(code, -96, RAX);
    append_slot(code, -96, -48);
    append_slot(code, -96, -24);
    append_slot(code, -96, -56);
    append_slot(code, -96, -32);
    code.lea_disp8(RDI, RBP, -96);
    code.call("rt_sb_finish");
    code.load(RCX, -64);
    code.call("rt_raise_panic");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_file_path`: the path's string descriptor in `rdi`, a NUL-terminated
/// copy in `rax` -- UTF-16 on Windows, UTF-8 bytes on Linux.
fn emit_windows_path(code: &mut Code, api: &FileApi) {
    let convert = api.multi_to_wide.unwrap();
    code.label("rt_file_path");
    code.push(RBP);
    code.mov_rbp_rsp();
    // 128 bytes: the two stack arguments of `MultiByteToWideChar` live at
    // `rsp + 0x20` and `rsp + 0x28`, clear of the locals above them.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.load_ptr(RCX, RDI);
    code.store(-16, RCX);
    code.mov_rr(RDI, RCX);
    code.add_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.mov_imm32_zero(RDX, 0);
    code.load(R8, -8);
    code.lea_disp8(R8, R8, 8);
    code.load(R9, -16);
    code.load(RAX, -24);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -16);
    code.add_imm8(RAX, 1);
    code.store_rsp(0x28, RAX);
    call_import(code, convert);
    // The terminating zero, just past the units the conversion wrote.
    code.mov_rr(RCX, RAX);
    code.shl_imm(RCX, 1);
    code.load(RDX, -24);
    code.mov_rr(R11, RCX);
    code.xor_rr(R8, R8);
    code.store_byte_index(RDX, R11, R8);
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

fn emit_linux_path(code: &mut Code) {
    code.label("rt_file_path");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.load_ptr(RCX, RDI);
    code.store(-16, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 1);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_rr(RDI, RAX);
    code.load(RSI, -8);
    code.add_imm8(RSI, 8);
    code.load(RCX, -16);
    code.rep_movsb();
    code.xor_rr(R11, R11);
    code.store_byte(RDI, R11);
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_file_os_detail`: the operating system's reason for `rdi`'s error code,
/// as a string descriptor, spelled the way `std::io::Error`'s `Display` does:
/// the system text and then `(os error N)`.
fn emit_windows_detail(code: &mut Code, api: &FileApi, words: &Words) {
    let format = api.format_message.unwrap();
    let convert = api.wide_to_multi.unwrap();
    code.label("rt_file_os_detail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x1A00);
    code.store(-8, RDI);
    // FormatMessageW(FROM_SYSTEM|IGNORE_INSERTS, NULL, code, 0, buf, 1024, NULL)
    code.mov_imm32_zero(RCX, FORMAT_MESSAGE_SYSTEM);
    code.mov_imm32_zero(RDX, 0);
    code.load(R8, -8);
    code.mov_imm32_zero(R9, 0);
    code.lea_disp32(RAX, RBP, -2400);
    code.store_rsp(0x20, RAX);
    code.mov_imm32_zero(RAX, 1024);
    code.store_rsp(0x28, RAX);
    code.store_zero_rsp(0x30);
    call_import(code, format);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_detail_unknown");
    code.store(-16, RAX);
    // The system text ends with a CR/LF pair; the interpreter's copy has it
    // trimmed, so trim it here too.
    code.label("file_detail_trim");
    code.load(RCX, -16);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "file_detail_trimmed");
    // `r8` carries the byte offset; `rcx` stays the candidate count, so the
    // shorter count is what is stored when a unit is trimmed.
    code.dec(RCX);
    code.mov_rr(R8, RCX);
    code.shl_imm(R8, 1);
    code.lea_disp32(RDX, RBP, -2400);
    code.add_rr(RDX, R8);
    code.load_u16(RAX, RDX);
    code.cmp_imm32(RAX, 10);
    code.jcc(CC_E, "file_detail_trim_one");
    code.cmp_imm32(RAX, 13);
    code.jcc(CC_NE, "file_detail_trimmed");
    code.label("file_detail_trim_one");
    code.store(-16, RCX);
    code.jmp("file_detail_trim");
    code.label("file_detail_trimmed");
    // The UTF-8 text: at most three bytes per UTF-16 unit.
    code.load(RCX, -16);
    code.mov_imm32_zero(R8, 3);
    code.mov_rr(RDI, RCX);
    code.imul_rr(RDI, R8);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.mov_imm32_zero(RDX, 0);
    code.load(R9, -16);
    code.load(RAX, -16);
    code.mov_imm32_zero(R8, 3);
    code.imul_rr(RAX, R8);
    code.store_rsp(0x28, RAX);
    code.lea_disp32(R8, RBP, -2400);
    code.load(RAX, -56);
    code.add_imm8(RAX, 8);
    code.store_rsp(0x20, RAX);
    code.store_zero_rsp(0x30);
    code.store_zero_rsp(0x38);
    call_import(code, convert);
    code.load(RCX, -56);
    code.store_ptr(RCX, RAX);
    code.jmp("file_detail_have");
    code.label("file_detail_unknown");
    code.mov_data_address(RAX, words.unknown);
    code.store(-56, RAX);
    code.label("file_detail_have");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_init");
    append_slot(code, -40, -56);
    code.mov_data_address(RSI, words.os_pre);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_append");
    code.load(RAX, -8);
    code.call("rt_str_int");
    append_reg(code, -40, RAX);
    code.mov_data_address(RSI, words.close_paren);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_append");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
}

/// Linux: the `strerror` wording of the errors a file call can meet, and
/// `Unknown error N` (glibc's own text) for anything else.
fn emit_linux_detail(code: &mut Code, data: &mut Data, words: &Words) {
    let table: [(i32, &str); 11] = [
        (1, "Operation not permitted"),
        (2, "No such file or directory"),
        (13, "Permission denied"),
        (17, "File exists"),
        (20, "Not a directory"),
        (21, "Is a directory"),
        (24, "Too many open files"),
        (28, "No space left on device"),
        (30, "Read-only file system"),
        (36, "File name too long"),
        (40, "Too many levels of symbolic links"),
    ];
    let offsets: Vec<(i32, u32)> = table
        .iter()
        .map(|(number, text)| (*number, data.intern(text)))
        .collect();
    code.label("rt_file_os_detail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    for (number, _) in offsets.iter() {
        let probe = format!("file_detail_err_{number}");
        code.load(RAX, -8);
        code.cmp_imm32(RAX, *number);
        code.jcc(CC_E, &probe);
    }
    code.jmp("file_detail_unknown");
    for (number, offset) in offsets.iter() {
        code.label(&format!("file_detail_err_{number}"));
        code.mov_data_address(RAX, *offset);
        code.store(-16, RAX);
        code.jmp("file_detail_have");
    }
    code.label("file_detail_unknown");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_init");
    code.mov_data_address(RSI, words.unknown_error);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_append");
    code.load(RAX, -8);
    code.call("rt_str_int");
    append_reg(code, -40, RAX);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_finish");
    code.store(-16, RAX);
    code.label("file_detail_have");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_init");
    append_slot(code, -40, -16);
    code.mov_data_address(RSI, words.os_pre);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_append");
    code.load(RAX, -8);
    code.call("rt_str_int");
    append_reg(code, -40, RAX);
    code.mov_data_address(RSI, words.close_paren);
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_append");
    code.lea_disp8(RDI, RBP, -40);
    code.call("rt_sb_finish");
    code.leave();
    code.ret();
    let _ = words.not_text;
}

/// `rt_file_utf8_ok`: `rdi` a byte pointer and `rsi` its length; `rax` is 1
/// for valid UTF-8 and 0 otherwise, the test `String::from_utf8` makes.
///
/// One pass, one state: how many continuation bytes the current sequence still
/// needs and the range the next one may fall in. `C2..DF` opens a two-byte
/// sequence, `E0..EF` a three-byte one and `F0..F4` a four-byte one, with the
/// tighter first-continuation ranges that refuse an overlong form, a surrogate
/// and a code point past `U+10FFFF`.
fn emit_utf8_ok(code: &mut Code) {
    code.label("rt_file_utf8_ok");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_imm32_zero(RAX, 0);
    code.store(-24, RAX);
    code.store(-32, RAX);
    code.mov_imm32_zero(RAX, 0x80);
    code.store(-40, RAX);
    code.mov_imm32_zero(RAX, 0xBF);
    code.store(-48, RAX);

    code.label("utf8_next");
    code.load(RAX, -24);
    code.load(RCX, -16);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "utf8_end");
    code.load(RDI, -8);
    code.mov_rr(R11, RAX);
    code.load_byte_index(R8, RDI, R11);
    code.load(RCX, -32);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "utf8_continuation");

    code.cmp_imm32(R8, 0x80);
    code.jcc(CC_B, "utf8_ascii");
    code.cmp_imm32(R8, 0xC2);
    code.jcc(CC_B, "utf8_bad");
    code.cmp_imm32(R8, 0xDF);
    code.jcc(CC_BE, "utf8_open2");
    code.cmp_imm32(R8, 0xE0);
    code.jcc(CC_E, "utf8_open_e0");
    code.cmp_imm32(R8, 0xEC);
    code.jcc(CC_BE, "utf8_open3");
    code.cmp_imm32(R8, 0xED);
    code.jcc(CC_E, "utf8_open_ed");
    code.cmp_imm32(R8, 0xEF);
    code.jcc(CC_BE, "utf8_open3");
    code.cmp_imm32(R8, 0xF0);
    code.jcc(CC_E, "utf8_open_f0");
    code.cmp_imm32(R8, 0xF3);
    code.jcc(CC_BE, "utf8_open4");
    code.cmp_imm32(R8, 0xF4);
    code.jcc(CC_E, "utf8_open_f4");
    code.jmp("utf8_bad");

    code.label("utf8_ascii");
    code.load(RAX, -24);
    code.add_imm8(RAX, 1);
    code.store(-24, RAX);
    code.jmp("utf8_next");

    for (label, need, low) in [
        ("utf8_open2", 1, 0x80),
        ("utf8_open3", 2, 0x80),
        ("utf8_open_e0", 2, 0xA0),
        ("utf8_open_ed", 2, 0x80),
        ("utf8_open_f0", 3, 0x90),
        ("utf8_open4", 3, 0x80),
        ("utf8_open_f4", 3, 0x80),
    ] {
        code.label(label);
        code.mov_imm32_zero(RAX, need);
        code.store(-32, RAX);
        code.mov_imm32_zero(RAX, low);
        code.store(-40, RAX);
        code.mov_imm32_zero(RAX, 0xBF);
        code.store(-48, RAX);
        code.load(RAX, -24);
        code.add_imm8(RAX, 1);
        code.store(-24, RAX);
        code.jmp("utf8_next");
    }

    code.label("utf8_continuation");
    code.load(RCX, -40);
    code.cmp_rr(R8, RCX);
    code.jcc(CC_B, "utf8_bad");
    code.load(RCX, -48);
    code.cmp_rr(R8, RCX);
    code.jcc(CC_A, "utf8_bad");
    code.load(RAX, -32);
    code.dec(RAX);
    code.store(-32, RAX);
    code.mov_imm32_zero(RAX, 0x80);
    code.store(-40, RAX);
    code.mov_imm32_zero(RAX, 0xBF);
    code.store(-48, RAX);
    code.load(RAX, -24);
    code.add_imm8(RAX, 1);
    code.store(-24, RAX);
    code.jmp("utf8_next");

    code.label("utf8_end");
    code.load(RAX, -32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "utf8_bad");
    code.mov_imm32_zero(RAX, 1);
    code.leave();
    code.ret();
    code.label("utf8_bad");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_file_read` on Windows.
fn emit_windows_read(code: &mut Code, api: &FileApi, words: &Words) {
    let create = api.create_file.unwrap();
    let read = api.read_file.unwrap();
    let close = api.close_handle.unwrap();
    let last_error = api.get_last_error.unwrap();
    code.label("rt_file_read");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.store(-24, RAX);
    // CreateFileW(path, GENERIC_READ, share all, NULL, OPEN_EXISTING,
    //              FILE_ATTRIBUTE_NORMAL|BACKUP_SEMANTICS, NULL)
    code.load(RCX, -24);
    code.mov_imm32_zero(RDX, GENERIC_READ);
    code.mov_imm32_zero(R8, FILE_SHARE_ALL);
    code.mov_imm32_zero(R9, 0);
    stack_arg(code, 0x20, OPEN_EXISTING);
    stack_arg(code, 0x28, FILE_ATTRIBUTE_NORMAL_BACKUP);
    code.store_zero_rsp(0x30);
    call_import(code, create);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "file_read_open_failed");
    code.store(-32, RAX);
    code.mov_imm32_zero(RDI, 8200);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.mov_imm32_zero(RAX, 8192);
    code.store(-40, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-56, RAX);
    code.label("file_read_loop");
    code.load(RAX, -56);
    code.load(RCX, -40);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_B, "file_read_room");
    // The buffer is full: a block twice the size, with the bytes so far.
    code.mov_rr(RDX, RCX);
    code.add_rr(RCX, RDX);
    code.store(-72, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-80, RAX);
    code.lea_disp8(RDI, RAX, 8);
    code.load(RSI, -48);
    code.add_imm8(RSI, 8);
    code.load(RCX, -56);
    code.rep_movsb();
    code.load(RAX, -80);
    code.store(-48, RAX);
    code.load(RAX, -72);
    code.store(-40, RAX);
    code.label("file_read_room");
    // ReadFile(handle, buffer + 8 + total, capacity - total, &got, NULL)
    code.load(RCX, -32);
    code.load(RDX, -48);
    code.add_imm8(RDX, 8);
    code.load(R8, -56);
    code.add_rr(RDX, R8);
    code.load(R8, -40);
    code.load(R9, -56);
    code.sub_rr(R8, R9);
    code.lea_disp8(R9, RBP, -64);
    code.store_zero_rsp(0x20);
    call_import(code, read);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_read_failed");
    code.load(RAX, -64);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_read_eof");
    code.load(RCX, -56);
    code.add_rr(RCX, RAX);
    code.store(-56, RCX);
    code.jmp("file_read_loop");
    code.label("file_read_eof");
    code.load(RCX, -32);
    call_import(code, close);
    code.load(RCX, -56);
    code.load(RAX, -48);
    code.store_ptr(RAX, RCX);
    code.load(RDX, -48);
    code.lea_disp8(RDI, RDX, 8);
    code.load(RSI, -56);
    code.call("rt_file_utf8_ok");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_read_ok");
    // The interpreter's `"<path> is not valid UTF-8 text"`.
    code.load(RAX, -8);
    code.mov_data_address(RCX, words.not_text);
    code.call("rt_concat_str");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_read_ok");
    code.load(RAX, -48);
    code.leave();
    code.ret();
    code.label("file_read_open_failed");
    call_import(code, last_error);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_read_failed");
    call_import(code, last_error);
    code.store(-88, RAX);
    code.load(RCX, -32);
    call_import(code, close);
    code.load(RDI, -88);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_file_store` on Windows: `rdi` the path, `rsi` the text, `rdx` the line,
/// `rcx` 1 to append and 0 to truncate first.
fn emit_windows_store(code: &mut Code, api: &FileApi, words: &Words) {
    let create = api.create_file.unwrap();
    let write = api.write_file.unwrap();
    let close = api.close_handle.unwrap();
    let last_error = api.get_last_error.unwrap();
    let _ = words;
    code.label("rt_file_store");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.call("rt_file_path");
    code.store(-40, RAX);
    code.load(RAX, -32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_store_truncate");
    code.mov_imm32_zero(RAX, FILE_APPEND_DATA);
    code.store(-48, RAX);
    stack_arg(code, 0x20, OPEN_ALWAYS);
    code.jmp("file_store_open");
    code.label("file_store_truncate");
    code.mov_imm32_zero(RAX, GENERIC_WRITE);
    code.store(-48, RAX);
    stack_arg(code, 0x20, CREATE_ALWAYS);
    code.label("file_store_open");
    code.load(RCX, -40);
    code.load(RDX, -48);
    code.mov_imm32_zero(R8, FILE_SHARE_ALL);
    code.mov_imm32_zero(R9, 0);
    stack_arg(code, 0x28, 0x80);
    code.store_zero_rsp(0x30);
    call_import(code, create);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "file_store_open_failed");
    code.store(-56, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-96, RAX);
    code.label("file_store_loop");
    code.load(RAX, -96);
    code.load(RCX, -16);
    code.load_ptr(RCX, RCX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_store_done");
    code.load(RCX, -56);
    code.load(RDX, -16);
    code.add_imm8(RDX, 8);
    code.load(R8, -96);
    code.add_rr(RDX, R8);
    code.load(R8, -16);
    code.load_ptr(R8, R8);
    code.load(R9, -96);
    code.sub_rr(R8, R9);
    code.lea_disp8(R9, RBP, -72);
    code.store_zero_rsp(0x20);
    call_import(code, write);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_store_failed");
    code.load(RAX, -72);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_store_done");
    code.load(RCX, -96);
    code.add_rr(RCX, RAX);
    code.store(-96, RCX);
    code.jmp("file_store_loop");
    code.label("file_store_done");
    code.load(RCX, -56);
    call_import(code, close);
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_store_open_failed");
    call_import(code, last_error);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 1);
    code.load(RSI, -24);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_store_failed");
    call_import(code, last_error);
    code.store(-104, RAX);
    code.load(RCX, -56);
    call_import(code, close);
    code.load(RDI, -104);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 1);
    code.load(RSI, -24);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_windows_exists(code: &mut Code, api: &FileApi) {
    let attributes = api.get_attributes_ex.unwrap();
    code.label("rt_file_exists");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.call("rt_file_path");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDX, 0);
    code.lea_disp32(R8, RBP, -96);
    call_import(code, attributes);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_exists_no");
    code.mov_imm32_zero(RAX, 1);
    code.leave();
    code.ret();
    code.label("file_exists_no");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_windows_size(code: &mut Code, api: &FileApi) {
    let attributes = api.get_attributes_ex.unwrap();
    let last_error = api.get_last_error.unwrap();
    code.label("rt_file_size");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDX, 0);
    code.lea_disp32(R8, RBP, -96);
    call_import(code, attributes);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_size_failed");
    code.lea_disp32(RCX, RBP, -96 + 28);
    code.load_u32(RAX, RCX);
    code.lea_disp32(RCX, RBP, -96 + 32);
    code.load_u32(RDX, RCX);
    code.mov_rr(RCX, RDX);
    code.shl_imm(RAX, 32);
    code.or_rr(RAX, RCX);
    code.mov_imm64(RCX, i64::MAX as u64);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_BE, "file_size_ok");
    code.mov_rr(RAX, RCX);
    code.label("file_size_ok");
    code.leave();
    code.ret();
    code.label("file_size_failed");
    call_import(code, last_error);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 4);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_windows_delete(code: &mut Code, api: &FileApi, words: &Words) {
    let delete = api.delete_file.unwrap();
    let last_error = api.get_last_error.unwrap();
    code.label("rt_file_delete");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RCX, RAX);
    call_import(code, delete);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_delete_ok");
    call_import(code, last_error);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    // The interpreter's detail is the system reason and then ` (<path>)`.
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, words.open_paren);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -8);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, words.close_paren);
    code.call("rt_concat_str");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 2);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_delete_ok");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// The list building and sorting both platforms share: `rdi` the count, `rsi`
/// the head of a `{ next, string }` chain; the answer is a sorted list.
fn emit_list_build(code: &mut Code) {
    code.label("rt_file_list_build");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_rr(RDI, RDI);
    code.shl_imm(RDI, 4);
    code.add_imm8(RDI, 16);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32_zero(RCX, TAG_LIST as u32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-32, RAX);
    code.load(RAX, -16);
    code.store(-40, RAX);
    code.label("file_list_fill");
    code.load(RAX, -32);
    code.load(RCX, -8);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_list_filled");
    code.load(RDX, -24);
    code.load(RAX, -32);
    code.shl_imm(RAX, 4);
    code.add_rr(RDX, RAX);
    code.mov_imm32_zero(RAX, TAG_STR as u32);
    code.store_ptr_disp32(RDX, 16, RAX);
    code.load(RAX, -40);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store_ptr_disp32(RDX, 24, RAX);
    code.load(RAX, -40);
    code.load_ptr(RAX, RAX);
    code.store(-40, RAX);
    code.load(RAX, -32);
    code.inc(RAX);
    code.store(-32, RAX);
    code.jmp("file_list_fill");
    code.label("file_list_filled");
    // Insertion sort by the strings' bytes, which is the order of Rust's
    // `String` comparison and so the interpreter's `sort`.
    code.mov_imm32_zero(RAX, 1);
    code.store(-48, RAX);
    code.label("file_list_sort_outer");
    code.load(RAX, -48);
    code.load(RCX, -8);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_list_sorted");
    code.mov_rr(RCX, RAX);
    code.store(-56, RCX);
    code.label("file_list_sort_inner");
    code.load(RAX, -56);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_list_sort_next");
    code.load(RDX, -24);
    code.load(RCX, -56);
    code.shl_imm(RCX, 4);
    code.add_rr(RDX, RCX);
    code.store(-72, RDX);
    code.load(RCX, -56);
    code.dec(RCX);
    code.shl_imm(RCX, 4);
    code.load(R8, -24);
    code.add_rr(R8, RCX);
    code.store(-64, R8);
    code.load_ptr_disp32(RAX, R8, 24);
    code.load(RDX, -72);
    code.load_ptr_disp32(RCX, RDX, 24);
    code.call("rt_cmp_str");
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "file_list_sort_next");
    code.load(R8, -64);
    code.load(R10, -72);
    code.load_ptr_disp32(RAX, R8, 16);
    code.load_ptr_disp32(RCX, R10, 16);
    code.store_ptr_disp32(R8, 16, RCX);
    code.store_ptr_disp32(R10, 16, RAX);
    code.load_ptr_disp32(RAX, R8, 24);
    code.load_ptr_disp32(RCX, R10, 24);
    code.store_ptr_disp32(R8, 24, RCX);
    code.store_ptr_disp32(R10, 24, RAX);
    code.load(RCX, -56);
    code.dec(RCX);
    code.store(-56, RCX);
    code.jmp("file_list_sort_inner");
    code.label("file_list_sort_next");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("file_list_sort_outer");
    code.label("file_list_sorted");
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_file_list` on Windows: `FindFirstFileW` over `<path>\*`, the names as
/// UTF-8 strings, sorted. `find_data` is 592 bytes at `rbp - 736`.
fn emit_windows_list(code: &mut Code, api: &FileApi, words: &Words) {
    let find_first = api.find_first.unwrap();
    let find_next = api.find_next.unwrap();
    let find_close = api.find_close.unwrap();
    let convert = api.wide_to_multi.unwrap();
    let last_error = api.get_last_error.unwrap();
    let _ = words;
    code.label("rt_file_list");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x400);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.store(-24, RAX);
    // `<path>\*`, or `<path>*` when the path already ends with a separator.
    code.load(RCX, -8);
    code.load_ptr(RDX, RCX);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "file_list_no_sep");
    code.dec(RDX);
    code.lea_disp8(R8, RCX, 8);
    code.mov_rr(R11, RDX);
    code.load_byte_index(RAX, R8, R11);
    code.cmp_imm32(RAX, 0x5C);
    code.jcc(CC_E, "file_list_has_sep");
    code.cmp_imm32(RAX, 0x2F);
    code.jcc(CC_E, "file_list_has_sep");
    code.label("file_list_no_sep");
    code.load(RAX, -8);
    code.mov_data_address(RCX, words.star_back);
    code.call("rt_concat_str");
    code.jmp("file_list_pattern");
    code.label("file_list_has_sep");
    code.load(RAX, -8);
    code.mov_data_address(RCX, words.star);
    code.call("rt_concat_str");
    code.label("file_list_pattern");
    code.mov_rr(RDI, RAX);
    code.call("rt_file_path");
    code.store(-40, RAX);
    code.load(RCX, -40);
    code.lea_disp32(RDX, RBP, -736);
    call_import(code, find_first);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "file_list_open_failed");
    code.store(-48, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-56, RAX);
    code.store(-64, RAX);
    code.label("file_list_entries");
    // `.` and `..` are not entries of the folder.
    code.lea_disp32(RDX, RBP, -692);
    code.load_u16(RAX, RDX);
    code.cmp_imm32(RAX, 0x2E);
    code.jcc(CC_NE, "file_list_add");
    code.mov_rr(RCX, RDX);
    code.add_imm8(RCX, 2);
    code.load_u16(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_list_next_entry");
    code.cmp_imm32(RAX, 0x2E);
    code.jcc(CC_NE, "file_list_add");
    code.mov_rr(RCX, RDX);
    code.add_imm8(RCX, 4);
    code.load_u16(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_list_next_entry");
    code.label("file_list_add");
    // The name as UTF-8: ask for the needed size, then fill it.
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.mov_imm32_zero(RDX, 0);
    code.lea_disp32(R8, RBP, -692);
    code.mov_imm32(R9, -1);
    code.store_zero_rsp(0x20);
    code.store_zero_rsp(0x28);
    code.store_zero_rsp(0x30);
    code.store_zero_rsp(0x38);
    call_import(code, convert);
    code.store(-80, RAX);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 7);
    code.call("rt_alloc");
    code.store(-72, RAX);
    code.mov_imm32_zero(RCX, CP_UTF8);
    code.mov_imm32_zero(RDX, 0);
    code.lea_disp32(R8, RBP, -692);
    code.mov_imm32(R9, -1);
    code.load(RAX, -72);
    code.add_imm8(RAX, 8);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -80);
    code.store_rsp(0x28, RAX);
    code.store_zero_rsp(0x30);
    code.store_zero_rsp(0x38);
    call_import(code, convert);
    code.load(RCX, -72);
    code.dec(RAX);
    code.store_ptr(RCX, RAX);
    // One node of the `{ next, string }` chain.
    code.mov_imm32_zero(RDI, 16);
    code.call("rt_alloc");
    code.load(RCX, -64);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -72);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.store(-64, RAX);
    code.load(RAX, -56);
    code.inc(RAX);
    code.store(-56, RAX);
    code.label("file_list_next_entry");
    code.load(RCX, -48);
    code.lea_disp32(RDX, RBP, -736);
    call_import(code, find_next);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_list_entries");
    code.load(RCX, -48);
    call_import(code, find_close);
    code.load(RDI, -56);
    code.load(RSI, -64);
    code.call("rt_file_list_build");
    code.leave();
    code.ret();
    code.label("file_list_open_failed");
    call_import(code, last_error);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 3);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_read(code: &mut Code, words: &Words) {
    code.label("rt_file_read");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.mov_imm32_zero(RSI, 0);
    code.mov_imm32_zero(RAX, 2);
    code.syscall();
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_L, "file_read_open_failed");
    code.store(-24, RAX);
    code.mov_imm32_zero(RDI, 8200);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.mov_imm32_zero(RAX, 8192);
    code.store(-40, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-48, RAX);
    code.label("file_read_loop");
    code.load(RAX, -48);
    code.load(RCX, -40);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_B, "file_read_room");
    code.mov_rr(RDX, RCX);
    code.add_rr(RCX, RDX);
    code.store(-64, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-72, RAX);
    code.lea_disp8(RDI, RAX, 8);
    code.load(RSI, -32);
    code.add_imm8(RSI, 8);
    code.load(RCX, -48);
    code.rep_movsb();
    code.load(RAX, -72);
    code.store(-32, RAX);
    code.load(RAX, -64);
    code.store(-40, RAX);
    code.label("file_read_room");
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.add_imm8(RSI, 8);
    code.load(RCX, -48);
    code.add_rr(RSI, RCX);
    code.load(RDX, -40);
    code.sub_rr(RDX, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "file_read_failed");
    code.jcc(CC_E, "file_read_eof");
    code.load(RCX, -48);
    code.add_rr(RCX, RAX);
    code.store(-48, RCX);
    code.jmp("file_read_loop");
    code.label("file_read_eof");
    code.load(RDI, -24);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.load(RCX, -48);
    code.load(RAX, -32);
    code.store_ptr(RAX, RCX);
    code.load(RDX, -32);
    code.lea_disp8(RDI, RDX, 8);
    code.load(RSI, -48);
    code.call("rt_file_utf8_ok");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_read_ok");
    code.load(RAX, -8);
    code.mov_data_address(RCX, words.not_text);
    code.call("rt_concat_str");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_read_ok");
    code.load(RAX, -32);
    code.leave();
    code.ret();
    code.label("file_read_open_failed");
    code.neg(RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_read_failed");
    code.neg(RAX);
    code.store(-80, RAX);
    code.load(RDI, -24);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.load(RDI, -80);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 0);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_store(code: &mut Code, words: &Words) {
    let _ = words;
    code.label("rt_file_store");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.load(RAX, -32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_store_truncate");
    code.mov_imm32_zero(RSI, 1089);
    code.jmp("file_store_open");
    code.label("file_store_truncate");
    code.mov_imm32_zero(RSI, 577);
    code.label("file_store_open");
    code.mov_imm32_zero(RDX, 420);
    code.mov_imm32_zero(RAX, 2);
    code.syscall();
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_L, "file_store_open_failed");
    code.store(-40, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-48, RAX);
    code.label("file_store_loop");
    code.load(RAX, -48);
    code.load(RCX, -16);
    code.load_ptr(RCX, RCX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_store_done");
    code.load(RDI, -40);
    code.load(RSI, -16);
    code.add_imm8(RSI, 8);
    code.load(RCX, -48);
    code.add_rr(RSI, RCX);
    code.load(RDX, -16);
    code.load_ptr(RDX, RDX);
    code.sub_rr(RDX, RCX);
    code.mov_imm32_zero(RAX, 1);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "file_store_failed");
    code.load(RCX, -48);
    code.add_rr(RCX, RAX);
    code.store(-48, RCX);
    code.jmp("file_store_loop");
    code.label("file_store_done");
    code.load(RDI, -40);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_store_open_failed");
    code.neg(RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 1);
    code.load(RSI, -24);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_store_failed");
    code.neg(RAX);
    code.store(-56, RAX);
    code.load(RDI, -40);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.load(RDI, -56);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 1);
    code.load(RSI, -24);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_exists(code: &mut Code) {
    code.label("rt_file_exists");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.mov_imm32_zero(RSI, 0);
    code.mov_imm32_zero(RAX, 21);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_exists_no");
    code.mov_imm32_zero(RAX, 1);
    code.leave();
    code.ret();
    code.label("file_exists_no");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_size(code: &mut Code, words: &Words) {
    let _ = words;
    code.label("rt_file_size");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(288);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.lea_disp32(RSI, RBP, -208);
    code.mov_imm32_zero(RAX, 4);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "file_size_failed");
    // `struct stat` puts `st_size` at 48 on x86-64.
    code.lea_disp32(RCX, RBP, -208 + 48);
    code.load_ptr(RAX, RCX);
    code.mov_imm64(RCX, i64::MAX as u64);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_BE, "file_size_ok");
    code.mov_rr(RAX, RCX);
    code.label("file_size_ok");
    code.leave();
    code.ret();
    code.label("file_size_failed");
    code.neg(RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 4);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_delete(code: &mut Code, words: &Words) {
    code.label("rt_file_delete");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.mov_imm32_zero(RAX, 87);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_delete_ok");
    code.neg(RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, words.open_paren);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.load(RCX, -8);
    code.call("rt_concat_str");
    code.store(-24, RAX);
    code.load(RAX, -24);
    code.mov_data_address(RCX, words.close_paren);
    code.call("rt_concat_str");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 2);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
    code.label("file_delete_ok");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux_list(code: &mut Code, words: &Words) {
    let _ = words;
    code.label("rt_file_list");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x300);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_path");
    code.mov_rr(RDI, RAX);
    code.mov_imm32_zero(RSI, 0x10000);
    code.mov_imm32_zero(RAX, 2);
    code.syscall();
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_L, "file_list_open_failed");
    code.store(-24, RAX);
    code.mov_imm32_zero(RDI, 32768);
    code.call("rt_alloc");
    code.store(-32, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-48, RAX);
    code.store(-56, RAX);
    code.label("file_list_read");
    code.load(RDI, -24);
    code.load(RSI, -32);
    code.mov_imm32_zero(RDX, 32768);
    code.mov_imm32_zero(RAX, 217);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "file_list_close");
    code.store(-64, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-72, RAX);
    code.label("file_list_entry");
    code.load(RAX, -72);
    code.load(RCX, -64);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_list_read");
    code.load(RDX, -32);
    code.add_rr(RDX, RAX);
    code.store(-80, RDX);
    code.mov_rr(RCX, RDX);
    code.add_imm8(RCX, 16);
    code.load_u16(R9, RCX);
    code.store(-88, R9);
    code.add_imm8(RDX, 19);
    code.store(-96, RDX);
    // `.` and `..` are not entries.
    code.xor_rr(R11, R11);
    code.load_byte_index(RAX, RDX, R11);
    code.cmp_imm32(RAX, 0x2E);
    code.jcc(CC_NE, "file_list_add");
    code.mov_imm32_zero(RAX, 1);
    code.load_byte_index(R8, RDX, RAX);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "file_list_next");
    code.cmp_imm32(R8, 0x2E);
    code.jcc(CC_NE, "file_list_add");
    code.mov_imm32_zero(RAX, 2);
    code.load_byte_index(R8, RDX, RAX);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "file_list_next");
    code.label("file_list_add");
    // The name's length, then a string descriptor holding it.
    code.mov_imm32_zero(RAX, 0);
    code.store(-104, RAX);
    code.label("file_list_name_len");
    code.load(RAX, -104);
    code.load(RDX, -96);
    code.mov_rr(R11, RAX);
    code.load_byte_index(RCX, RDX, R11);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "file_list_name_ready");
    code.inc(RAX);
    code.store(-104, RAX);
    code.jmp("file_list_name_len");
    code.label("file_list_name_ready");
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-112, RAX);
    code.load(RCX, -104);
    code.store_ptr(RAX, RCX);
    code.lea_disp8(RDI, RAX, 8);
    code.load(RSI, -96);
    code.rep_movsb();
    code.mov_imm32_zero(RDI, 16);
    code.call("rt_alloc");
    code.load(RCX, -56);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -112);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.store(-56, RAX);
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.label("file_list_next");
    code.load(RAX, -72);
    code.load(RCX, -88);
    code.add_rr(RAX, RCX);
    code.store(-72, RAX);
    code.jmp("file_list_entry");
    code.label("file_list_close");
    code.load(RDI, -24);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.load(RDI, -48);
    code.load(RSI, -56);
    code.call("rt_file_list_build");
    code.leave();
    code.ret();
    code.label("file_list_open_failed");
    code.neg(RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_file_os_detail");
    code.mov_rr(RCX, RAX);
    code.mov_imm32_zero(RDI, 3);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_file_fail");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

/// `rt_file_lines`: `rdi` the path, `rsi` the line; the answer is the list of
/// lines without their endings, exactly `str::lines`.
fn emit_lines(code: &mut Code) {
    code.label("rt_file_lines");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_file_read");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "file_lines_abort");
    code.store(-24, RAX);
    code.load_ptr(RDX, RAX);
    code.store(-32, RDX);
    // Newlines, plus a last line when the text does not end with one.
    code.mov_imm32_zero(RAX, 0);
    code.store(-40, RAX);
    code.store(-48, RAX);
    code.label("file_lines_count");
    code.load(RAX, -48);
    code.load(RCX, -32);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_lines_count_done");
    code.load(RDX, -24);
    code.add_imm8(RDX, 8);
    code.mov_rr(R11, RAX);
    code.load_byte_index(R8, RDX, R11);
    code.cmp_imm32(R8, 10);
    code.jcc(CC_NE, "file_lines_count_next");
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.label("file_lines_count_next");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("file_lines_count");
    code.label("file_lines_count_done");
    code.load(RCX, -32);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "file_lines_ready");
    code.dec(RCX);
    code.load(RDX, -24);
    code.add_imm8(RDX, 8);
    code.mov_rr(R11, RCX);
    code.load_byte_index(R8, RDX, R11);
    code.cmp_imm32(R8, 10);
    code.jcc(CC_E, "file_lines_ready");
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.label("file_lines_ready");
    code.load(RDI, -40);
    code.shl_imm(RDI, 4);
    code.add_imm8(RDI, 16);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.mov_imm32_zero(RCX, TAG_LIST as u32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.load(RCX, -40);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32_zero(RAX, 0);
    code.store(-48, RAX);
    code.store(-64, RAX);
    code.label("file_lines_fill");
    code.load(RAX, -48);
    code.load(RCX, -40);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_AE, "file_lines_done");
    // The line's end: the next newline or the end of the text.
    code.load(RDX, -64);
    code.label("file_lines_scan");
    code.load(RAX, -32);
    code.cmp_rr(RDX, RAX);
    code.jcc(CC_AE, "file_lines_scan_done");
    code.load(R8, -24);
    code.add_imm8(R8, 8);
    code.mov_rr(R11, RDX);
    code.load_byte_index(R9, R8, R11);
    code.cmp_imm32(R9, 10);
    code.jcc(CC_E, "file_lines_scan_done");
    code.inc(RDX);
    code.jmp("file_lines_scan");
    code.label("file_lines_scan_done");
    code.store(-72, RDX);
    // A `\r` just before the newline belongs to the ending, not the line.
    code.load(RAX, -64);
    code.cmp_rr(RDX, RAX);
    code.jcc(CC_BE, "file_lines_no_cr");
    code.mov_rr(RCX, RDX);
    code.dec(RCX);
    code.load(R8, -24);
    code.add_imm8(R8, 8);
    code.mov_rr(R11, RCX);
    code.load_byte_index(R9, R8, R11);
    code.cmp_imm32(R9, 13);
    code.jcc(CC_NE, "file_lines_no_cr");
    code.dec(RDX);
    code.store(-72, RDX);
    code.label("file_lines_no_cr");
    code.load(RAX, -64);
    code.mov_rr(RCX, RDX);
    code.sub_rr(RCX, RAX);
    code.store(-80, RCX);
    code.mov_rr(RDI, RCX);
    code.add_imm8(RDI, 8);
    code.call("rt_alloc");
    code.store(-88, RAX);
    code.load(RCX, -80);
    code.store_ptr(RAX, RCX);
    code.lea_disp8(RDI, RAX, 8);
    code.load(RSI, -24);
    code.add_imm8(RSI, 8);
    code.load(RCX, -64);
    code.add_rr(RSI, RCX);
    code.load(RCX, -80);
    code.rep_movsb();
    code.load(RDX, -56);
    code.load(RAX, -48);
    code.shl_imm(RAX, 4);
    code.add_rr(RDX, RAX);
    code.mov_imm32_zero(RAX, TAG_STR as u32);
    code.store_ptr_disp32(RDX, 16, RAX);
    code.load(RAX, -88);
    code.store_ptr_disp32(RDX, 24, RAX);
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.load(RAX, -72);
    code.inc(RAX);
    code.store(-64, RAX);
    code.jmp("file_lines_fill");
    code.label("file_lines_done");
    code.load(RAX, -56);
    code.leave();
    code.ret();
    code.label("file_lines_abort");
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn append_slot(code: &mut Code, builder: i8, slot: i32) {
    code.load(RSI, slot);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

fn append_reg(code: &mut Code, builder: i8, from: u8) {
    code.mov_rr(RSI, from);
    code.lea_disp8(RDI, RBP, builder);
    code.call("rt_sb_append");
}

fn stack_arg(code: &mut Code, disp: u8, value: u32) {
    code.mov_imm32_zero(RAX, value);
    code.store_rsp(disp, RAX);
}
