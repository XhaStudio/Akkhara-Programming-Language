//! The `App` GUI library on Linux: N4-2, a raw X11 window with labels and
//! buttons.
//!
//! The Windows runtime (`runtime::app`) opens a window through `user32.dll`.
//! A Linux executable links no library and no libc, so this module speaks the
//! X11 protocol over the local Unix socket `/tmp/.X11-unix/X<display>` using
//! the syscalls `open`/`read`/`write`/`close`/`socket`/`connect` only.
//!
//! N4-1 showed a window and closed it. N4-2 adds the first real widgets:
//!
//! * `rt_app_widget` records every label and button (kind, caption, x, y, w,
//!   h, a button's callback id and its handle) in a fixed table of
//!   `MAX_WIDGETS` records;
//! * `App.run` creates one graphics context per brush and opens the core font
//!   `fixed`, then draws on each `Expose`: a label is its caption on the
//!   window background, a button is a grey rectangle with a black border and
//!   its caption;
//! * a `ButtonRelease` inside a button's rectangle calls `native_app_click`
//!   with that button's id, which runs the compiled callback;
//! * `App.set` changes a label's caption and redraws it at once, and
//!   `App.title` on a running window sends `WM_NAME` again.
//!
//! The event mask is `ExposureMask | ButtonReleaseMask`, so the server sends
//! those two kinds of event. A `ClientMessage` (type 33, the driver's
//! `WM_DELETE_WINDOW`) ends the loop, closes the socket and returns.
//!
//! Limits: the core X font is 8-bit, so only Latin text is drawn (Myanmar
//! glyphs need a different font path, which is N4-5). One window only: a
//! second `App.screen` overwrites the first window's state. `DISPLAY` must be
//! the `:N` form (local socket); a host name or TCP display is not read.
//! `x86_64::gen` still refuses every other `App` call on Linux with `E177`.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};
use crate::runtime::serve::TAG_RAISED;
use crate::runtime::value::{TAG_INT, TAG_STR};

/// The path prefix of a local X11 socket, followed by the display number.
const SOCKET_PREFIX: &[u8] = b"/tmp/.X11-unix/X";
/// The title `App.screen` gives a window, as the interpreter does.
const DEFAULT_TITLE: &str = "Akkhara App";
/// What it writes when the X server cannot be reached.
const WINDOW_FAILED: &str = "App ၏ ဝင်းဒိုးကို ဖွင့်၍ မရပါ။\n";

/// Offsets in the window state block (one 8-byte word each).
const ST_FD: i32 = 0;
const ST_WINDOW: i32 = 8;
const ST_ROOT: i32 = 16;
const ST_WHITE: i32 = 24;
const ST_VISUAL: i32 = 32;
const ST_DEPTH: i32 = 40;
const ST_NEXT_ID: i32 = 48;
const ST_WIDTH: i32 = 56;
const ST_HEIGHT: i32 = 64;
const ST_CLOSED: i32 = 72;
const ST_TITLE: i32 = 80;
const ST_GC_TEXT: i32 = 88;
const ST_GC_FILL: i32 = 96;
const ST_GC_BACK: i32 = 104;
const ST_FONT: i32 = 112;
const ST_COUNT: i32 = 120;
const ST_BASE: i32 = 128;
const STATE_SIZE: usize = 256;

/// One widget record. `W_SIZE` is its stride; a record holds the kind, the
/// caption's text descriptor, the rectangle in the window, a button's
/// build-time callback id and the `App-widget` handle the program holds.
const W_KIND: i32 = 0;
const W_TEXT: i32 = 8;
const W_X: i32 = 16;
const W_Y: i32 = 24;
const W_W: i32 = 32;
const W_H: i32 = 40;
const W_ID: i32 = 48;
const W_HANDLE: i32 = 56;
const W_SIZE: i32 = 64;
/// The most widgets one window records.
const MAX_WIDGETS: i32 = 64;

/// The colours the brushes use on a 24-bit TrueColor screen.
const COLOR_TEXT: i32 = 0x00_00_00;
const COLOR_FILL: i32 = 0x00_c8_c8_c8;

/// X11 request opcodes and fixed atoms used here.
const OP_CREATE_WINDOW: u8 = 1;
const OP_MAP_WINDOW: u8 = 8;
const OP_CHANGE_PROPERTY: u8 = 18;
const OP_POLY_RECTANGLE: u8 = 58;
const OP_POLY_FILL_RECTANGLE: u8 = 70;
const OP_IMAGE_TEXT8: u8 = 76;
const OP_OPEN_FONT: u8 = 45;
const OP_CREATE_GC: u8 = 55;
const ATOM_WM_NAME: u32 = 39;
const ATOM_STRING: u32 = 31;

/// Every event the window asks for: `ExposureMask | ButtonReleaseMask`.
const EVENT_MASK: i32 = 0x8000 | 0x8;
/// `CWBackPixel | CWEventMask`.
const WINDOW_VALUE_MASK: i32 = 0x002 | 0x800;

/// Linux syscall numbers.
const SYS_READ: u32 = 0;
const SYS_WRITE: u32 = 1;
const SYS_OPEN: u32 = 2;
const SYS_CLOSE: u32 = 3;
const SYS_SOCKET: u32 = 41;
const SYS_CONNECT: u32 = 42;

/// The longest title `ChangeProperty` accepts here (the request buffer holds
/// this plus its 24-byte header).
const TITLE_MAX: i32 = 200;

/// Buffers and strings the routines name.
struct Ids {
    state: u32,
    widgets: u32,
    envbuf: u32,
    replybuf: u32,
    reqbuf: u32,
    sockaddr: u32,
    eventbuf: u32,
    environ_path: u32,
    default_title: u32,
    font_name: u32,
    window_failed: u32,
    window_class: u32,
    widget_class: u32,
    id_field: u32,
    class_field: u32,
    kind_field: u32,
    window_value: u32,
    widget_value: u32,
    label_value: u32,
    button_value: u32,
}

pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let ids = Ids {
        state: data.reserve_arena(STATE_SIZE),
        widgets: data.reserve_arena((MAX_WIDGETS as usize) * (W_SIZE as usize)),
        envbuf: data.reserve_arena(4096),
        replybuf: data.reserve_arena(16384),
        reqbuf: data.reserve_arena(1024),
        sockaddr: data.reserve_arena(128),
        eventbuf: data.reserve_arena(32),
        environ_path: data.blob(b"/proc/self/environ\0"),
        default_title: data.intern(DEFAULT_TITLE),
        font_name: data.blob(b"fixed"),
        window_failed: data.intern(WINDOW_FAILED),
        window_class: data.intern("App-window"),
        widget_class: data.intern("App-widget"),
        id_field: data.intern("id"),
        class_field: data.intern("class"),
        kind_field: data.intern("kind"),
        window_value: data.intern("window"),
        widget_value: data.intern("widget"),
        label_value: data.intern("label"),
        button_value: data.intern("button"),
    };
    emit_helpers(code, &ids);
    emit_screen(code, &ids);
    emit_title(code, &ids);
    emit_widget(code, &ids);
    emit_set(code, &ids);
    emit_init_draw(code, &ids);
    emit_draw(code, &ids);
    emit_hit(code, &ids);
    emit_noops(code, &ids);
    emit_run(code, &ids);
    emit_fail(code);
}

// -- small emitters ---------------------------------------------------------

/// `state[off] = reg`.
fn state_store(code: &mut Code, ids: &Ids, off: i32, reg: u8) {
    code.mov_data_address(R10, ids.state);
    code.store_ptr_disp32(R10, off, reg);
}

/// `reg = state[off]` (clobbers `r10`).
fn state_load(code: &mut Code, ids: &Ids, off: i32, reg: u8) {
    code.mov_data_address(R10, ids.state);
    code.load_ptr_disp32(reg, R10, off);
}

/// `mov byte [reqbuf + off], value`.
fn req_byte(code: &mut Code, ids: &Ids, off: i32, value: u8) {
    code.mov_data_address(R10, ids.reqbuf);
    code.lea_disp32(R11, R10, off);
    code.store_byte_imm(R11, value);
}

/// `rt_x11_put32(ptr = reqbuf + off, value = reg)`.
fn req_put32(code: &mut Code, ids: &Ids, off: i32, value: u8) {
    code.mov_rr(RSI, value);
    code.mov_data_address(R10, ids.reqbuf);
    code.lea_disp32(RDI, R10, off);
    code.call("rt_x11_put32");
}

/// `rt_x11_put16(ptr = reqbuf + off, value = reg)`.
fn req_put16(code: &mut Code, ids: &Ids, off: i32, value: u8) {
    code.mov_rr(RSI, value);
    code.mov_data_address(R10, ids.reqbuf);
    code.lea_disp32(RDI, R10, off);
    code.call("rt_x11_put16");
}

/// `rt_x11_put16(ptr = reqbuf + off, value = immediate)`.
fn req_imm16(code: &mut Code, ids: &Ids, off: i32, value: i32) {
    code.mov_imm32(RSI, value);
    req_put16(code, ids, off, RSI);
}

/// `rt_x11_put32(ptr = reqbuf + off, value = immediate)`.
fn req_imm32(code: &mut Code, ids: &Ids, off: i32, value: i32) {
    code.mov_imm32(RSI, value);
    req_put32(code, ids, off, RSI);
}

/// Send the first `len` bytes of `reqbuf` on the window's socket.
fn send_request(code: &mut Code, ids: &Ids, len: u32) {
    state_load(code, ids, ST_FD, RDI);
    code.mov_data_address(RSI, ids.reqbuf);
    code.mov_imm32_zero(RDX, len);
    code.call("rt_x11_send");
}

// -- the syscall and X11 helpers ---------------------------------------------

fn emit_helpers(code: &mut Code, ids: &Ids) {
    // `rt_x11_send(fd = rdi, ptr = rsi, length = rdx)`: write every byte,
    // answering 0 or -1.
    code.label("rt_x11_send");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.label("x11_send_loop");
    code.load(R10, -24);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_send_done");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_imm32_zero(RAX, SYS_WRITE);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "x11_send_fail");
    code.load(R10, -16);
    code.add_rr(R10, RAX);
    code.store(-16, R10);
    code.load(R10, -24);
    code.sub_rr(R10, RAX);
    code.store(-24, R10);
    code.jmp("x11_send_loop");
    code.label("x11_send_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("x11_send_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `rt_x11_read_full(fd = rdi, ptr = rsi, length = rdx)`: read exactly
    // `length` bytes, answering 0 or -1 (end of stream or error).
    code.label("rt_x11_read_full");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.label("x11_read_loop");
    code.load(R10, -24);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_read_done");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(RDX, -24);
    code.mov_imm32_zero(RAX, SYS_READ);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "x11_read_fail");
    code.load(R10, -16);
    code.add_rr(R10, RAX);
    code.store(-16, R10);
    code.load(R10, -24);
    code.sub_rr(R10, RAX);
    code.store(-24, R10);
    code.jmp("x11_read_loop");
    code.label("x11_read_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("x11_read_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `rt_x11_put32(ptr = rdi, value = rsi)`: four little-endian bytes.
    for (name, count) in [("rt_x11_put32", 4), ("rt_x11_put16", 2)] {
        code.label(name);
        code.push(RBP);
        code.mov_rbp_rsp();
        code.sub_rsp(48);
        code.store(-8, RDI);
        code.store(-16, RSI);
        code.xor_rr(RCX, RCX);
        let loop_label = format!("{name}_loop");
        let done_label = format!("{name}_done");
        code.label(&loop_label);
        code.cmp_imm32(RCX, count - 1);
        code.jcc(CC_G, &done_label);
        code.load(R8, -8);
        code.load(R9, -16);
        code.store_byte_index(R8, RCX, R9);
        code.load(R9, -16);
        code.shr_imm(R9, 8);
        code.store(-16, R9);
        code.inc(RCX);
        code.jmp(&loop_label);
        code.label(&done_label);
        code.xor_rr(RAX, RAX);
        code.leave();
        code.ret();
    }

    // `rt_x11_new_id`: the next resource id for a graphics context or a font.
    // It must fall inside this client's range, `base .. base + mask`, or the
    // server answers `BadIDChoice`; the window took `base | 1`, so the rest of
    // the range starts at `base + 4`, four apart.
    code.label("rt_x11_new_id");
    code.mov_data_address(R10, ids.state);
    code.load_ptr_disp32(RAX, R10, ST_NEXT_ID);
    code.inc(RAX);
    code.store_ptr_disp32(R10, ST_NEXT_ID, RAX);
    code.shl_imm(RAX, 2);
    code.mov_data_address(R10, ids.state);
    code.load_ptr_disp32(R9, R10, ST_BASE);
    code.add_rr(RAX, R9);
    code.ret();

    // `rt_x11_set_title(text = rdi)`: ChangeProperty on WM_NAME/STRING/8.
    code.label("rt_x11_set_title");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(96);
    // -8 length, -16 text bytes, -24 padded length, -32 request length in
    // bytes, -40 pad count, -48 scratch.
    code.test_rr(RDI, RDI);
    code.jcc(CC_E, "x11_title_done");
    code.load_ptr(RAX, RDI);
    code.cmp_imm32(RAX, TITLE_MAX);
    code.jcc(CC_LE, "x11_title_len_ok");
    code.mov_imm32(RAX, TITLE_MAX);
    code.label("x11_title_len_ok");
    code.store(-8, RAX);
    code.mov_rr(R10, RDI);
    code.add_imm32(R10, 8);
    code.store(-16, R10);
    // Padded length = (length + 3) & ~3.
    code.load(R10, -8);
    code.add_imm32(R10, 3);
    code.and_imm32(R10, -4);
    code.store(-24, R10);
    // Request body = 24-byte header + padded text.
    code.add_imm32(R10, 24);
    code.store(-32, R10);
    // Word length at +2 = 6 + padded / 4.
    code.load(R10, -24);
    code.shr_imm(R10, 2);
    code.add_imm32(R10, 6);
    code.store(-48, R10);
    req_byte(code, ids, 0, OP_CHANGE_PROPERTY);
    req_byte(code, ids, 1, 0);
    code.load(R8, -48);
    req_put16(code, ids, 2, R8);
    req_byte(code, ids, 16, 8);
    req_byte(code, ids, 17, 0);
    req_byte(code, ids, 18, 0);
    req_byte(code, ids, 19, 0);
    state_load(code, ids, ST_WINDOW, R8);
    req_put32(code, ids, 4, R8);
    req_imm32(code, ids, 8, ATOM_WM_NAME as i32);
    req_imm32(code, ids, 12, ATOM_STRING as i32);
    code.load(R8, -8);
    req_put32(code, ids, 20, R8);
    // Copy the text bytes to reqbuf + 24.
    code.mov_data_address(RDI, ids.reqbuf);
    code.add_imm32(RDI, 24);
    code.load(RSI, -16);
    code.load(RCX, -8);
    code.rep_movsb();
    // Zero the padding (0..3 bytes).
    code.load(R10, -24);
    code.load(R11, -8);
    code.sub_rr(R10, R11);
    code.store(-40, R10);
    code.load(R10, -40);
    code.mov_data_address(R8, ids.reqbuf);
    code.add_imm32(R8, 24);
    code.add_rr(R8, R11);
    code.label("x11_title_pad");
    code.load(R10, -40);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_title_send");
    code.store_byte_imm(R8, 0);
    code.inc(R8);
    code.dec(R10);
    code.store(-40, R10);
    code.jmp("x11_title_pad");
    code.label("x11_title_send");
    state_load(code, ids, ST_FD, RDI);
    code.mov_data_address(RSI, ids.reqbuf);
    code.load(RDX, -32);
    code.call("rt_x11_send");
    code.label("x11_title_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    emit_connect(code, ids);
}

/// `rt_x11_connect`: open `/tmp/.X11-unix/X<n>` from `DISPLAY`, do the X11
/// setup handshake, and store the fd, window id, root, white pixel, visual
/// and depth in the state block. Answers 0 or -1.
fn emit_connect(code: &mut Code, ids: &Ids) {
    code.label("rt_x11_connect");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(256);
    // -8 environ fd, -16 bytes read, -24 display number, -32 socket fd,
    // -40 address length, -48 vendor length, -56 formats count, -64 screen
    // offset, -72 reply body bytes, -80 roots count, -88 digit count,
    // -96 scratch, digit buffer at rbp-160 (8 bytes).
    code.mov_data_address(RDI, ids.environ_path);
    code.xor_rr(RSI, RSI);
    code.xor_rr(RDX, RDX);
    code.mov_imm32_zero(RAX, SYS_OPEN);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "x11_connect_fail");
    code.store(-8, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.envbuf);
    code.mov_imm32_zero(RDX, 4096);
    code.mov_imm32_zero(RAX, SYS_READ);
    code.syscall();
    code.store(-16, RAX);
    code.load(RDI, -8);
    code.mov_imm32_zero(RAX, SYS_CLOSE);
    code.syscall();
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "x11_connect_fail");

    // Find `DISPLAY=` at the start or after a NUL byte, then the `:` and the
    // display number. The environment is `KEY=VALUE\0...`.
    code.xor_rr(R10, R10); // index
    code.label("x11_env_scan");
    code.load(RAX, -16);
    code.sub_imm32(RAX, 8);
    code.cmp_rr(R10, RAX);
    code.jcc(CC_GE, "x11_connect_fail");
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_env_boundary");
    code.mov_rr(R11, R10);
    code.dec(R11);
    code.mov_data_address(R8, ids.envbuf);
    code.load_byte_index(R9, R8, R11);
    code.test_rr(R9, R9);
    code.jcc(CC_NE, "x11_env_next");
    code.label("x11_env_boundary");
    for (k, ch) in b"DISPLAY=".iter().enumerate() {
        code.mov_rr(R11, R10);
        code.add_imm32(R11, k as i32);
        code.mov_data_address(R8, ids.envbuf);
        code.load_byte_index(R9, R8, R11);
        code.cmp_imm32(R9, *ch as i32);
        code.jcc(CC_NE, "x11_env_next");
    }
    code.jmp("x11_env_found");
    code.label("x11_env_next");
    code.inc(R10);
    code.jmp("x11_env_scan");
    code.label("x11_env_found");
    code.add_imm32(R10, 8);
    code.label("x11_env_colon");
    code.load(RAX, -16);
    code.cmp_rr(R10, RAX);
    code.jcc(CC_GE, "x11_connect_fail");
    code.mov_data_address(R8, ids.envbuf);
    code.load_byte_index(R9, R8, R10);
    code.test_rr(R9, R9);
    code.jcc(CC_E, "x11_connect_fail");
    code.cmp_imm32(R9, b':' as i32);
    code.jcc(CC_E, "x11_env_digits");
    code.inc(R10);
    code.jmp("x11_env_colon");
    code.label("x11_env_digits");
    code.inc(R10);
    code.xor_rr(R11, R11); // number
    code.label("x11_env_digit_loop");
    code.load(RAX, -16);
    code.cmp_rr(R10, RAX);
    code.jcc(CC_GE, "x11_env_digits_done");
    code.mov_data_address(R8, ids.envbuf);
    code.load_byte_index(R9, R8, R10);
    code.cmp_imm32(R9, b'0' as i32);
    code.jcc(CC_L, "x11_env_digits_done");
    code.cmp_imm32(R9, b'9' as i32);
    code.jcc(CC_G, "x11_env_digits_done");
    code.sub_imm32(R9, b'0' as i32);
    code.mov_imm32(R8, 10);
    code.imul_rr(R11, R8);
    code.add_rr(R11, R9);
    code.inc(R10);
    code.jmp("x11_env_digit_loop");
    code.label("x11_env_digits_done");
    code.store(-24, R11);

    // sockaddr_un: family 1, then the socket path.
    code.mov_data_address(R10, ids.sockaddr);
    code.store_byte_imm(R10, 1);
    code.lea_disp32(R11, R10, 1);
    code.store_byte_imm(R11, 0);
    for (k, ch) in SOCKET_PREFIX.iter().enumerate() {
        code.lea_disp32(R11, R10, 2 + k as i32);
        code.store_byte_imm(R11, *ch);
    }
    // Digits of the display number, least significant first in a buffer.
    code.load(RAX, -24);
    code.xor_rr(RCX, RCX);
    code.label("x11_digit_convert");
    code.mov_imm32(R8, 10);
    code.xor_rr(RDX, RDX);
    code.div(R8);
    code.add_imm32(RDX, b'0' as i32);
    code.lea_disp32(R9, RBP, -160);
    code.store_byte_index(R9, RCX, RDX);
    code.inc(RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_digit_convert");
    code.store(-88, RCX);
    // Copy the digits in reverse order to sockaddr + 2 + prefix length.
    code.xor_rr(R10, R10);
    code.label("x11_digit_write");
    code.load(RCX, -88);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "x11_digit_done");
    code.dec(RCX);
    code.sub_rr(RCX, R10);
    code.lea_disp32(R9, RBP, -160);
    code.load_byte_index(R8, R9, RCX);
    code.mov_data_address(R11, ids.sockaddr);
    code.add_imm32(R11, 2 + SOCKET_PREFIX.len() as i32);
    code.add_rr(R11, R10);
    code.store_byte(R11, R8);
    code.inc(R10);
    code.jmp("x11_digit_write");
    code.label("x11_digit_done");
    // NUL terminator and the address length (family + path + NUL).
    code.mov_data_address(R11, ids.sockaddr);
    code.add_imm32(R11, 2 + SOCKET_PREFIX.len() as i32);
    code.add_rr(R11, RCX);
    code.store_byte_imm(R11, 0);
    code.load(RAX, -88);
    code.add_imm32(RAX, 2 + SOCKET_PREFIX.len() as i32 + 1);
    code.store(-40, RAX);
    code.lea_disp32(R9, RBP, -160);

    // socket(AF_UNIX = 1, SOCK_STREAM = 1, 0), then connect.
    code.mov_imm32_zero(RDI, 1);
    code.mov_imm32_zero(RSI, 1);
    code.xor_rr(RDX, RDX);
    code.mov_imm32_zero(RAX, SYS_SOCKET);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "x11_connect_fail");
    code.store(-32, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.sockaddr);
    code.load(RDX, -40);
    code.mov_imm32_zero(RAX, SYS_CONNECT);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_connect_close_fail");

    // The setup request: little-endian, protocol 11.0, no auth.
    code.mov_data_address(R10, ids.reqbuf);
    code.store_byte_imm(R10, 0x6c);
    code.lea_disp32(R11, R10, 1);
    code.store_byte_imm(R11, 0);
    code.lea_disp32(R11, R10, 2);
    code.store_byte_imm(R11, 11);
    for k in 3..12 {
        code.lea_disp32(R11, R10, k);
        code.store_byte_imm(R11, 0);
    }
    code.load(RDI, -32);
    code.mov_data_address(RSI, ids.reqbuf);
    code.mov_imm32_zero(RDX, 12);
    code.call("rt_x11_send");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_connect_close_fail");

    // The 8-byte reply prefix, then the body it announces (length in
    // 4-byte units at byte 6).
    code.load(RDI, -32);
    code.mov_data_address(RSI, ids.replybuf);
    code.mov_imm32_zero(RDX, 8);
    code.call("rt_x11_read_full");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_connect_close_fail");
    code.mov_data_address(R10, ids.replybuf);
    code.xor_rr(RCX, RCX);
    code.load_byte_index(RAX, R10, RCX);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_NE, "x11_connect_close_fail");
    code.lea_disp32(R11, R10, 6);
    code.load_u16(RAX, R11);
    code.shl_imm(RAX, 2);
    code.store(-72, RAX);
    code.load(RDI, -32);
    code.mov_data_address(RSI, ids.replybuf);
    code.add_imm32(RSI, 8);
    code.load(RDX, -72);
    code.call("rt_x11_read_full");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_connect_close_fail");

    // Parse the setup body at replybuf + 8:
    //   +4  resource-id-base, +16 vendor length, +20 roots / +21 formats,
    //   then vendor (padded to 4), 8 bytes per pixmap format, then screens.
    code.mov_data_address(R10, ids.replybuf);
    code.add_imm32(R10, 8);
    code.lea_disp32(R11, R10, 4);
    code.load_u32(RAX, R11);
    state_store(code, ids, ST_BASE, RAX);
    code.mov_imm32(R8, 1);
    code.or_rr(RAX, R8);
    state_store(code, ids, ST_WINDOW, RAX);
    // `state_store` uses `r10`; point it at the body again.
    code.mov_data_address(R10, ids.replybuf);
    code.add_imm32(R10, 8);
    code.lea_disp32(R11, R10, 16);
    code.load_u16(RAX, R11);
    code.store(-48, RAX); // vendor length
    code.lea_disp32(R11, R10, 20);
    code.load_u16(RAX, R11);
    code.store(-80, RAX); // low byte roots, high byte formats
    // screen offset = 32 + ((vendor + 3) & ~3) + formats * 8, from the body.
    code.load(RAX, -48);
    code.add_imm32(RAX, 3);
    code.and_imm32(RAX, -4);
    code.load(R8, -80);
    code.shr_imm(R8, 8);
    code.and_imm32(R8, 0xff);
    code.shl_imm(R8, 3);
    code.add_rr(RAX, R8);
    code.add_imm32(RAX, 32);
    code.store(-64, RAX);
    // The first screen: root +0, white +8, width +20, height +22, visual
    // +32, depth +38.
    // `r9` holds the screen pointer (`state_store` uses `r10` only).
    code.mov_data_address(R9, ids.replybuf);
    code.add_imm32(R9, 8);
    code.load(R8, -64);
    code.add_rr(R9, R8);
    code.load_u32(RAX, R9);
    state_store(code, ids, ST_ROOT, RAX);
    code.lea_disp32(R11, R9, 8);
    code.load_u32(RAX, R11);
    state_store(code, ids, ST_WHITE, RAX);
    code.lea_disp32(R11, R9, 32);
    code.load_u32(RAX, R11);
    state_store(code, ids, ST_VISUAL, RAX);
    code.mov_imm32(R8, 38);
    code.load_byte_index(RAX, R9, R8);
    state_store(code, ids, ST_DEPTH, RAX);

    code.load(RAX, -32);
    state_store(code, ids, ST_FD, RAX);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    code.label("x11_connect_close_fail");
    code.load(RDI, -32);
    code.mov_imm32_zero(RAX, SYS_CLOSE);
    code.syscall();
    code.label("x11_connect_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();
}

// -- the App routines -------------------------------------------------------

/// `rt_app_screen(width = rdi bits, height = rsi bits)`: create the X11
/// window state, set the default title and answer the handle.
fn emit_screen(code: &mut Code, ids: &Ids) {
    code.label("rt_app_screen");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    // -8 width, -16 height, -24 id, -32 handle object.
    code.movq_xmm_gpr(XMM0, RDI);
    code.cvttsd2si(RAX, XMM0);
    code.store(-8, RAX);
    code.movq_xmm_gpr(XMM0, RSI);
    code.cvttsd2si(RAX, XMM0);
    code.store(-16, RAX);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 120);
    code.jcc(CC_GE, "x11_screen_w_ok");
    code.mov_imm32(RAX, 120);
    code.store(-8, RAX);
    code.label("x11_screen_w_ok");
    code.load(RAX, -16);
    code.cmp_imm32(RAX, 80);
    code.jcc(CC_GE, "x11_screen_h_ok");
    code.mov_imm32(RAX, 80);
    code.store(-16, RAX);
    code.label("x11_screen_h_ok");
    code.load(R8, -8);
    state_store(code, ids, ST_WIDTH, R8);
    code.load(R8, -16);
    state_store(code, ids, ST_HEIGHT, R8);
    code.mov_imm32_zero(RAX, 0);
    state_store(code, ids, ST_CLOSED, RAX);
    state_store(code, ids, ST_TITLE, RAX);
    state_store(code, ids, ST_COUNT, RAX);

    // The id, shared with widget handles, then the handle object.
    code.mov_data_address(R10, ids.state);
    code.load_ptr_disp32(RAX, R10, ST_NEXT_ID);
    code.inc(RAX);
    code.store_ptr_disp32(R10, ST_NEXT_ID, RAX);
    code.store(-24, RAX);
    code.mov_data_address(RDI, ids.window_class);
    code.call("rt_obj_new");
    code.store(-32, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -24);
    code.call("rt_obj_set");
    code.load(RDI, -32);
    code.mov_data_address(RSI, ids.class_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, ids.window_value);
    code.call("rt_obj_set");
    code.load(RAX, -32);
    code.leave();
    code.ret();
}

/// `rt_app_title(window = rdi, text = rsi)`: store the title, and send it to
/// a window that is already running.
fn emit_title(code: &mut Code, ids: &Ids) {
    code.label("rt_app_title");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.store(-8, RSI);
    state_store(code, ids, ST_TITLE, RSI);
    state_load(code, ids, ST_FD, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "x11_title_store_done");
    code.load(RDI, -8);
    code.call("rt_x11_set_title");
    code.label("x11_title_store_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_widget(window, kind, caption, x, y, w, h, callback id)`: record a
/// label or a button in the widget table and make its `App-widget` handle.
/// A width or height of zero takes the kind's own size.
fn emit_widget(code: &mut Code, ids: &Ids) {
    code.label("rt_app_widget");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    // -8 kind, -16 caption, -24 x, -32 y, -40 w, -48 h, -56 callback id,
    // -64 record index, -72 handle object, -80 record base.
    code.store(-8, RSI);
    code.store(-16, RDX);
    code.store(-56, R11);
    code.movq_xmm_gpr(XMM0, RCX);
    code.cvttsd2si(RAX, XMM0);
    code.store(-24, RAX);
    code.movq_xmm_gpr(XMM0, R8);
    code.cvttsd2si(RAX, XMM0);
    code.store(-32, RAX);
    code.movq_xmm_gpr(XMM0, R9);
    code.cvttsd2si(RAX, XMM0);
    code.store(-40, RAX);
    code.movq_xmm_gpr(XMM0, R10);
    code.cvttsd2si(RAX, XMM0);
    code.store(-48, RAX);

    // A width of zero is the caption's own: eight pixels a character.
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_widget_w_done");
    code.load(R10, -16);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_widget_w_zero");
    code.load_ptr(RAX, R10);
    code.shl_imm(RAX, 3);
    code.add_imm32(RAX, 4);
    code.store(-40, RAX);
    code.jmp("x11_widget_w_done");
    code.label("x11_widget_w_zero");
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);
    code.label("x11_widget_w_done");

    // A height of zero is the kind's own: 28 for a button, 20 otherwise.
    code.load(RAX, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_widget_h_done");
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_NE, "x11_widget_h_label");
    code.mov_imm32(RAX, 28);
    code.jmp("x11_widget_h_store");
    code.label("x11_widget_h_label");
    code.mov_imm32(RAX, 20);
    code.label("x11_widget_h_store");
    code.store(-48, RAX);
    code.label("x11_widget_h_done");

    // Take the next record, unless the table is full.
    state_load(code, ids, ST_COUNT, RAX);
    code.store(-64, RAX);
    code.cmp_imm32(RAX, MAX_WIDGETS);
    code.jcc(CC_L, "x11_widget_slot");
    code.mov_imm32(RAX, -1);
    code.store(-64, RAX);
    code.jmp("x11_widget_handle");
    code.label("x11_widget_slot");
    code.load(RAX, -64);
    code.add_imm32(RAX, 1);
    state_store(code, ids, ST_COUNT, RAX);
    code.label("x11_widget_handle");

    // The handle object.
    code.mov_data_address(RDI, ids.widget_class);
    code.call("rt_obj_new");
    code.store(-72, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -64);
    code.call("rt_obj_set");
    code.load(RDI, -72);
    code.mov_data_address(RSI, ids.class_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, ids.widget_value);
    code.call("rt_obj_set");
    code.load(RDI, -72);
    code.mov_data_address(RSI, ids.kind_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_NE, "x11_widget_kind_button");
    code.mov_data_address(RCX, ids.label_value);
    code.jmp("x11_widget_kind_set");
    code.label("x11_widget_kind_button");
    code.mov_data_address(RCX, ids.button_value);
    code.label("x11_widget_kind_set");
    code.call("rt_obj_set");

    // Write the record, when there was room for one.
    code.load(RAX, -64);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "x11_widget_done");
    code.mov_data_address(R8, ids.widgets);
    code.mov_imm32(R10, W_SIZE);
    code.imul_rr(R10, RAX);
    code.add_rr(R8, R10);
    code.load(RAX, -8);
    code.store_ptr_disp32(R8, W_KIND, RAX);
    code.load(RAX, -16);
    code.store_ptr_disp32(R8, W_TEXT, RAX);
    code.load(RAX, -24);
    code.store_ptr_disp32(R8, W_X, RAX);
    code.load(RAX, -32);
    code.store_ptr_disp32(R8, W_Y, RAX);
    code.load(RAX, -40);
    code.store_ptr_disp32(R8, W_W, RAX);
    code.load(RAX, -48);
    code.store_ptr_disp32(R8, W_H, RAX);
    code.load(RAX, -56);
    code.store_ptr_disp32(R8, W_ID, RAX);
    code.load(RAX, -72);
    code.store_ptr_disp32(R8, W_HANDLE, RAX);
    code.label("x11_widget_done");
    code.load(RAX, -72);
    code.leave();
    code.ret();
}

/// `rt_app_set(widget = rdi, value = rsi, tag = rdx)`: give a label a new
/// caption and redraw it at once when the window is running.
fn emit_set(code: &mut Code, ids: &Ids) {
    code.label("rt_app_set");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    // -8 handle, -16 value, -24 tag, -32 index, -40 record base.
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.xor_rr(RAX, RAX);
    code.store(-32, RAX);
    code.label("x11_set_loop");
    code.load(RAX, -32);
    state_load(code, ids, ST_COUNT, RCX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "x11_set_done");
    code.mov_data_address(R8, ids.widgets);
    code.mov_imm32(R10, W_SIZE);
    code.imul_rr(R10, RAX);
    code.add_rr(R8, R10);
    code.store(-40, R8);
    code.load_ptr_disp32(RCX, R8, W_HANDLE);
    code.load(R11, -8);
    code.cmp_rr(RCX, R11);
    code.jcc(CC_NE, "x11_set_next");
    // A label keeps text only; another value is left for a later step.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_STR as i32);
    code.jcc(CC_NE, "x11_set_done");
    code.load(R10, -16);
    code.store_ptr_disp32(R8, W_TEXT, R10);
    state_load(code, ids, ST_FD, RCX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "x11_set_done");
    code.load(RDI, -32);
    code.call("rt_x11_draw_widget");
    code.jmp("x11_set_done");
    code.label("x11_set_next");
    code.load(RAX, -32);
    code.inc(RAX);
    code.store(-32, RAX);
    code.jmp("x11_set_loop");
    code.label("x11_set_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_x11_init_draw`: one graphics context for each brush and the core font
/// `fixed`, on the window's socket. Answers 0.
fn emit_init_draw(code: &mut Code, ids: &Ids) {
    code.label("rt_x11_init_draw");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);

    // OpenFont(fid, "fixed"): the core font the captions use.
    code.call("rt_x11_new_id");
    state_store(code, ids, ST_FONT, RAX);
    req_byte(code, ids, 0, OP_OPEN_FONT);
    req_byte(code, ids, 1, 0);
    req_imm16(code, ids, 2, 5);
    state_load(code, ids, ST_FONT, R8);
    req_put32(code, ids, 4, R8);
    req_imm16(code, ids, 8, 5);
    req_imm16(code, ids, 10, 0);
    for (k, ch) in b"fixed".iter().enumerate() {
        req_byte(code, ids, 12 + k as i32, *ch);
    }
    for k in 5..8 {
        req_byte(code, ids, 12 + k, 0);
    }
    send_request(code, ids, 20);

    // A brush: CreateGC(cid, window, mask, values...). The text brush also
    // takes the font (`GCFont`), because `ImageText8` reads it from the GC.
    for (slot, mask, white, color) in [
        (ST_GC_TEXT, 0x4004, false, COLOR_TEXT),
        (ST_GC_FILL, 0x4, false, COLOR_FILL),
        (ST_GC_BACK, 0x4, true, 0),
    ] {
        let length = if mask == 0x4004 { 24 } else { 20 };
        code.call("rt_x11_new_id");
        state_store(code, ids, slot, RAX);
        req_byte(code, ids, 0, OP_CREATE_GC);
        req_byte(code, ids, 1, 0);
        req_imm16(code, ids, 2, length / 4);
        state_load(code, ids, slot, R8);
        req_put32(code, ids, 4, R8);
        state_load(code, ids, ST_WINDOW, R8);
        req_put32(code, ids, 8, R8);
        req_imm32(code, ids, 12, mask);
        if white {
            state_load(code, ids, ST_WHITE, R8);
            req_put32(code, ids, 16, R8);
        } else {
            req_imm32(code, ids, 16, color);
        }
        if mask == 0x4004 {
            state_load(code, ids, ST_FONT, R8);
            req_put32(code, ids, 20, R8);
        }
        send_request(code, ids, length as u32);
    }

    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_x11_rect(opcode = third argument)`: send one filled or outlined
/// rectangle from the four stack words `-32`/`-40`/`-48`/`-56` and the brush.
fn emit_rect_request(code: &mut Code, ids: &Ids, opcode: u8, brush: i32) {
    req_byte(code, ids, 0, opcode);
    req_byte(code, ids, 1, 0);
    req_imm16(code, ids, 2, 5);
    state_load(code, ids, ST_WINDOW, R8);
    req_put32(code, ids, 4, R8);
    state_load(code, ids, brush, R8);
    req_put32(code, ids, 8, R8);
    code.load(R8, -32);
    req_put16(code, ids, 12, R8);
    code.load(R8, -40);
    req_put16(code, ids, 14, R8);
    code.load(R8, -48);
    req_put16(code, ids, 16, R8);
    code.load(R8, -56);
    req_put16(code, ids, 18, R8);
    send_request(code, ids, 20);
}

/// `rt_x11_draw_widget(index = rdi)`: draw one label or button in the window.
fn emit_draw(code: &mut Code, ids: &Ids) {
    code.label("rt_x11_draw_widget");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    // -8 record base, -16 kind, -24 caption, -32 x, -40 y, -48 w, -56 h,
    // -64 caption length, -72 padded length, -80 word length, -88 pad count.
    code.mov_data_address(R8, ids.widgets);
    code.mov_imm32(R10, W_SIZE);
    code.imul_rr(R10, RDI);
    code.add_rr(R8, R10);
    code.store(-8, R8);
    state_load(code, ids, ST_FD, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "x11_draw_done");
    code.load_ptr_disp32(RAX, R8, W_KIND);
    code.store(-16, RAX);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_E, "x11_draw_known");
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_E, "x11_draw_known");
    code.jmp("x11_draw_done");
    code.label("x11_draw_known");
    code.load_ptr_disp32(RAX, R8, W_TEXT);
    code.store(-24, RAX);
    code.load_ptr_disp32(RAX, R8, W_X);
    code.store(-32, RAX);
    code.load_ptr_disp32(RAX, R8, W_Y);
    code.store(-40, RAX);
    code.load_ptr_disp32(RAX, R8, W_W);
    code.store(-48, RAX);
    code.load_ptr_disp32(RAX, R8, W_H);
    code.store(-56, RAX);

    // A button is a grey body with a black edge.
    code.load(RAX, -16);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_NE, "x11_draw_label");
    emit_rect_request(code, ids, OP_POLY_FILL_RECTANGLE, ST_GC_FILL);
    emit_rect_request(code, ids, OP_POLY_RECTANGLE, ST_GC_TEXT);
    code.jmp("x11_draw_text");
    // A label clears its own area first, so a new caption leaves no old one.
    code.label("x11_draw_label");
    emit_rect_request(code, ids, OP_POLY_FILL_RECTANGLE, ST_GC_BACK);
    code.label("x11_draw_text");

    code.load(RAX, -24);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "x11_draw_done");
    code.load_ptr(RAX, RAX);
    code.cmp_imm32(RAX, 200);
    code.jcc(CC_LE, "x11_draw_len");
    code.mov_imm32(RAX, 200);
    code.label("x11_draw_len");
    code.store(-64, RAX);
    // Padded length = (length + 3) & ~3; word length = 4 + padded / 4.
    code.add_imm32(RAX, 3);
    code.and_imm32(RAX, -4);
    code.store(-72, RAX);
    code.shr_imm(RAX, 2);
    code.add_imm32(RAX, 4);
    code.store(-80, RAX);

    req_byte(code, ids, 0, OP_IMAGE_TEXT8);
    code.mov_data_address(R10, ids.reqbuf);
    code.lea_disp32(R11, R10, 1);
    code.load(R8, -64);
    code.store_byte(R11, R8);
    code.load(R8, -80);
    req_put16(code, ids, 2, R8);
    state_load(code, ids, ST_WINDOW, R8);
    req_put32(code, ids, 4, R8);
    state_load(code, ids, ST_GC_TEXT, R8);
    req_put32(code, ids, 8, R8);
    code.load(R8, -32);
    code.add_imm32(R8, 4);
    req_put16(code, ids, 12, R8);
    code.load(R8, -40);
    code.load(R10, -16);
    code.cmp_imm32(R10, 2);
    code.jcc(CC_NE, "x11_draw_baseline");
    code.add_imm32(R8, 19);
    code.jmp("x11_draw_baseline_done");
    code.label("x11_draw_baseline");
    code.add_imm32(R8, 14);
    code.label("x11_draw_baseline_done");
    req_put16(code, ids, 14, R8);

    // Copy the caption bytes to reqbuf + 16 and zero the padding.
    code.mov_data_address(RDI, ids.reqbuf);
    code.add_imm32(RDI, 16);
    code.load(RSI, -24);
    code.add_imm32(RSI, 8);
    code.load(RCX, -64);
    code.rep_movsb();
    code.load(R10, -72);
    code.load(R11, -64);
    code.sub_rr(R10, R11);
    code.store(-88, R10);
    code.mov_data_address(R8, ids.reqbuf);
    code.add_imm32(R8, 16);
    code.add_rr(R8, R11);
    code.label("x11_draw_pad");
    code.load(R10, -88);
    code.test_rr(R10, R10);
    code.jcc(CC_E, "x11_draw_send");
    code.store_byte_imm(R8, 0);
    code.inc(R8);
    code.dec(R10);
    code.store(-88, R10);
    code.jmp("x11_draw_pad");
    code.label("x11_draw_send");
    state_load(code, ids, ST_FD, RDI);
    code.mov_data_address(RSI, ids.reqbuf);
    code.load(RDX, -72);
    code.add_imm32(RDX, 16);
    code.call("rt_x11_send");
    code.label("x11_draw_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rt_x11_draw_all`: draw every recorded widget.
    code.label("rt_x11_draw_all");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.xor_rr(RAX, RAX);
    code.store(-8, RAX);
    code.label("x11_draw_all_loop");
    code.load(RAX, -8);
    state_load(code, ids, ST_COUNT, RCX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "x11_draw_all_done");
    code.mov_rr(RDI, RAX);
    code.call("rt_x11_draw_widget");
    code.load(RAX, -8);
    code.inc(RAX);
    code.store(-8, RAX);
    code.jmp("x11_draw_all_loop");
    code.label("x11_draw_all_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_x11_hit(x = rdi, y = rsi)`: the callback id of the button under the
/// point, or 0.
fn emit_hit(code: &mut Code, ids: &Ids) {
    code.label("rt_x11_hit");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    // -8 x, -16 y, -24 index, -32 record base, -40 callback id.
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.xor_rr(RAX, RAX);
    code.store(-24, RAX);
    code.label("x11_hit_loop");
    code.load(RAX, -24);
    state_load(code, ids, ST_COUNT, RCX);
    code.cmp_rr(RAX, RCX);
    code.jcc(CC_GE, "x11_hit_none");
    code.mov_data_address(R8, ids.widgets);
    code.mov_imm32(R10, W_SIZE);
    code.imul_rr(R10, RAX);
    code.add_rr(R8, R10);
    code.store(-32, R8);
    code.load_ptr_disp32(RCX, R8, W_KIND);
    code.cmp_imm32(RCX, 2);
    code.jcc(CC_NE, "x11_hit_next");
    code.load_ptr_disp32(RCX, R8, W_ID);
    code.store(-40, RCX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "x11_hit_next");
    // x within [left, left + width)?
    code.load_ptr_disp32(RCX, R8, W_X);
    code.load(R10, -8);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_L, "x11_hit_next");
    code.load_ptr_disp32(R11, R8, W_W);
    code.add_rr(RCX, R11);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "x11_hit_next");
    // y within [top, top + height)?
    code.load_ptr_disp32(RCX, R8, W_Y);
    code.load(R10, -16);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_L, "x11_hit_next");
    code.load_ptr_disp32(R11, R8, W_H);
    code.add_rr(RCX, R11);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "x11_hit_next");
    code.load(RAX, -40);
    code.leave();
    code.ret();
    code.label("x11_hit_next");
    code.load(RAX, -24);
    code.inc(RAX);
    code.store(-24, RAX);
    code.jmp("x11_hit_loop");
    code.label("x11_hit_none");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_close` marks the window closed; `rt_app_set` has its own routine.
fn emit_noops(code: &mut Code, ids: &Ids) {
    code.label("rt_app_close");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.mov_imm32(RAX, 1);
    state_store(code, ids, ST_CLOSED, RAX);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_run(window = rdi)`: return at once when the window is closed.
/// Otherwise connect, CreateWindow with the stored size, send the stored
/// title (or the default) via ChangeProperty, MapWindow, make the brushes and
/// the font, then read 32-byte events: `Expose` redraws every widget, a
/// `ButtonRelease` on a button runs its callback, and a `ClientMessage`
/// (type 33) ends the loop, closes the socket and returns.
fn emit_run(code: &mut Code, ids: &Ids) {
    code.label("rt_app_run");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    state_load(code, ids, ST_CLOSED, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_run_closed");
    code.call("rt_x11_connect");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "x11_run_connected");
    code.mov_data_address(RDI, ids.window_failed);
    code.call("rt_app_fail");
    code.label("x11_run_connected");

    // CreateWindow: 1 opcode, 0, length 10, window, root, x, y, width,
    // height, border 0, class InputOutput 1, visual, mask (background pixel
    // and event mask), value 1 = the screen's white pixel, value 2 = the
    // events the window asks for. 40 bytes.
    req_byte(code, ids, 0, OP_CREATE_WINDOW);
    req_byte(code, ids, 1, 0);
    req_imm16(code, ids, 2, 10);
    state_load(code, ids, ST_WINDOW, R8);
    req_put32(code, ids, 4, R8);
    state_load(code, ids, ST_ROOT, R8);
    req_put32(code, ids, 8, R8);
    req_imm16(code, ids, 12, 0);
    req_imm16(code, ids, 14, 0);
    state_load(code, ids, ST_WIDTH, R8);
    req_put16(code, ids, 16, R8);
    state_load(code, ids, ST_HEIGHT, R8);
    req_put16(code, ids, 18, R8);
    req_imm16(code, ids, 20, 0);
    req_imm16(code, ids, 22, 1);
    state_load(code, ids, ST_VISUAL, R8);
    req_put32(code, ids, 24, R8);
    req_imm32(code, ids, 28, WINDOW_VALUE_MASK);
    state_load(code, ids, ST_WHITE, R8);
    req_put32(code, ids, 32, R8);
    req_imm32(code, ids, 36, EVENT_MASK);
    send_request(code, ids, 40);
    state_load(code, ids, ST_TITLE, RDI);
    code.test_rr(RDI, RDI);
    code.jcc(CC_NE, "x11_run_title");
    code.mov_data_address(RDI, ids.default_title);
    code.label("x11_run_title");
    code.call("rt_x11_set_title");

    // MapWindow: 8 opcode, 0, length 2, window. 8 bytes.
    req_byte(code, ids, 0, OP_MAP_WINDOW);
    req_byte(code, ids, 1, 0);
    req_imm16(code, ids, 2, 2);
    state_load(code, ids, ST_WINDOW, R8);
    req_put32(code, ids, 4, R8);
    send_request(code, ids, 8);
    code.call("rt_x11_init_draw");
    code.call("rt_x11_draw_all");

    code.label("x11_run_loop");
    state_load(code, ids, ST_FD, RDI);
    code.mov_data_address(RSI, ids.eventbuf);
    code.mov_imm32_zero(RDX, 32);
    code.call("rt_x11_read_full");
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "x11_run_end");
    code.mov_data_address(R10, ids.eventbuf);
    code.xor_rr(RCX, RCX);
    code.load_byte_index(RAX, R10, RCX);
    code.and_imm32(RAX, 0x7f);
    code.store(-8, RAX);
    code.cmp_imm32(RAX, 33);
    code.jcc(CC_E, "x11_run_end");
    code.cmp_imm32(RAX, 12);
    code.jcc(CC_E, "x11_run_redraw");
    code.cmp_imm32(RAX, 5);
    code.jcc(CC_E, "x11_run_click");
    code.jmp("x11_run_loop");

    code.label("x11_run_redraw");
    code.call("rt_x11_draw_all");
    code.jmp("x11_run_loop");

    // A ButtonRelease names its point at +24 (x) and +26 (y).
    code.label("x11_run_click");
    code.mov_data_address(R10, ids.eventbuf);
    code.lea_disp32(R11, R10, 24);
    code.load_u16(RAX, R11);
    code.store(-16, RAX);
    code.lea_disp32(R11, R10, 26);
    code.load_u16(RAX, R11);
    code.store(-24, RAX);
    code.load(RDI, -16);
    code.load(RSI, -24);
    code.call("rt_x11_hit");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "x11_run_loop");
    code.mov_rr(RDI, RAX);
    code.call("native_app_click");
    code.cmp_imm32(RDX, TAG_RAISED as i32);
    code.jcc(CC_E, "x11_run_end");
    code.jmp("x11_run_loop");

    code.label("x11_run_end");
    state_load(code, ids, ST_FD, RDI);
    code.mov_imm32_zero(RAX, SYS_CLOSE);
    code.syscall();
    code.xor_rr(RAX, RAX);
    state_store(code, ids, ST_FD, RAX);
    code.label("x11_run_closed");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_fail(text = rdi)`: print the message and exit 1.
fn emit_fail(code: &mut Code) {
    code.label("rt_app_fail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.mov_rr(RAX, RDI);
    code.call("rt_print_str");
    code.mov_imm32(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}
