//! Sockets for compiled programs: the layer a native `serve` and a native
//! `request` stand on.
//!
//! Since step 4, `serve` reaches the listening half (`rt_net_listen`,
//! `rt_net_accept`), and since step 5 the `request` library reaches the
//! connecting half (`rt_net_connect`) and the send/receive pair. The routines
//! are emitted with every executable (they cost a few hundred bytes and no
//! strings), which also keeps the layer's unit test honest: it builds a small
//! executable out of them, runs it, connects to it over TCP and compares the
//! bytes that come back, so the machinery is proven by a real connection
//! rather than by inspection.
//!
//! * Windows goes through `ws2_32.dll` -- `WSAStartup`, `socket`, `bind`,
//!   `listen`, `connect`, `accept`, `recv`, `send`, `closesocket`.
//! * Linux uses the `socket`, `bind`, `listen`, `connect`, `accept`, `read`,
//!   `write` and `close` syscalls, so a compiled program needs no libc.
//!
//! The routines follow the runtime's own convention: arguments in
//! `rdi`, `rsi`, `rdx` (in that order), the answer in `rax`, and `-1` where a
//! handle or a count could not be produced.
//!
//! | routine | arguments | answer |
//! |---|---|---|
//! | `rt_net_startup` | -- | 0 when the socket library is ready |
//! | `rt_net_listen` | `rdi` = port | listener handle, `-1` on failure |
//! | `rt_net_connect` | `rdi` = address of a `sockaddr_in` | connection handle, `-1` on failure |
//! | `rt_net_lookup` | `rdi` = host name, `rsi` = port | address of a `sockaddr_in` it fills, `0` on failure |
//! | `rt_net_accept` | `rdi` = listener | connection handle, `-1` on failure |
//! | `rt_net_recv` | `rdi` = connection, `rsi` = buffer, `rdx` = capacity | bytes read (`0` = closed), `-1` on error |
//! | `rt_net_send` | `rdi` = connection, `rsi` = buffer, `rdx` = length | bytes written, `-1` on error |
//! | `rt_net_close` | `rdi` = handle | 0 |
//!
//! `rt_net_listen` binds every interface (`0.0.0.0`) with a backlog of eight,
//! so a program can be reached from another machine on the network, exactly
//! as the interpreter's server is.

use crate::backend::x86_64::encode::CC_L;
use crate::backend::x86_64::{
    Code, Data, Import, CC_E, CC_NE, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI,
};
use crate::runtime::print::call_import;
use crate::runtime::Target;

/// The `ws2_32.dll` entry points, as loader-filled `.data` slots. Every one is
/// `None` on Linux, where the same work is a syscall.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct NetApi {
    startup: Option<u32>,
    socket: Option<u32>,
    bind: Option<u32>,
    listen: Option<u32>,
    connect: Option<u32>,
    lookup: Option<u32>,
    accept: Option<u32>,
    recv: Option<u32>,
    send: Option<u32>,
    close: Option<u32>,
}

/// `AF_INET`, `SOCK_STREAM` and the Linux syscall numbers.
const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const LISTEN_BACKLOG: u32 = 8;
const SOCKADDR_IN_LEN: u32 = 16;
const LINUX_SOCKET: u32 = 41;
const LINUX_CONNECT: u32 = 42;
const LINUX_ACCEPT: u32 = 43;
const LINUX_BIND: u32 = 49;
const LINUX_LISTEN: u32 = 50;
const LINUX_CLOSE: u32 = 3;
const LINUX_READ: u32 = 0;
const LINUX_WRITE: u32 = 1;

/// Reserve the import slots. They are taken before any string is interned, so
/// the image's `FirstThunk` array stays contiguous.
pub(crate) fn declare_imports(
    data: &mut Data,
    imports: &mut Vec<Import>,
    target: Target,
) -> NetApi {
    match target {
        Target::LinuxX86_64 => NetApi::default(),
        Target::WindowsX86_64 => NetApi {
            startup: Some(import(data, imports, "WSAStartup")),
            socket: Some(import(data, imports, "socket")),
            bind: Some(import(data, imports, "bind")),
            listen: Some(import(data, imports, "listen")),
            connect: Some(import(data, imports, "connect")),
            // A name becomes an address with `gethostbyname`, which answers
            // IPv4 only -- the family the request layer sends over.
            lookup: Some(import(data, imports, "gethostbyname")),
            accept: Some(import(data, imports, "accept")),
            recv: Some(import(data, imports, "recv")),
            send: Some(import(data, imports, "send")),
            close: Some(import(data, imports, "closesocket")),
        },
    }
}

fn import(data: &mut Data, imports: &mut Vec<Import>, name: &'static str) -> u32 {
    let slot = data.reserve_slot();
    imports.push(Import {
        dll: "ws2_32.dll",
        name,
        slot,
    });
    slot
}

/// Emit the socket layer for `target`.
pub(crate) fn emit(code: &mut Code, data: &mut Data, target: Target, api: NetApi) {
    // A zeroed `sockaddr_in` the listen routine fills in, and the `WSADATA`
    // block `WSAStartup` writes. Both are plain writable data.
    let address = data.reserve_arena(SOCKADDR_IN_LEN as usize);
    // Where `rt_net_lookup` writes the address a name resolved to.
    let lookup = data.reserve_arena(SOCKADDR_IN_LEN as usize);
    let wsadata = data.reserve_arena(512);
    match target {
        Target::WindowsX86_64 => emit_windows(code, api, address, lookup, wsadata),
        Target::LinuxX86_64 => emit_linux(code, address, lookup),
    }
}

/// `mov reg32, ...` leaves the register's upper half alone, so an `int` a
/// Windows call returned has to be zero-extended before it is compared with a
/// 64-bit immediate. This is `mov rax, (u32)rax`.
fn zero_extend_eax(code: &mut Code) {
    code.mov_rr(R11, RAX);
    code.shl_imm(R11, 32);
    code.shr_imm(R11, 32);
    code.mov_rr(RAX, R11);
}

/// Fill `[reg]` with an `AF_INET` address for `0.0.0.0:port`, where `port` is
/// loaded from `rbp + disp`. The port's two bytes go in network order; the
/// family and the four address bytes are already right in little-endian (the
/// address is zero, the family is 2). Leaves the address in `RDX`.
fn build_sockaddr(code: &mut Code, address: u32, disp: i32) {
    code.load(R10, disp);
    code.mov_rr(R11, R10);
    code.and_imm32(R11, 0xff);
    code.shl_imm(R11, 8);
    code.shr_imm(R10, 8);
    code.and_imm32(R10, 0xff);
    code.or_rr(R11, R10);
    code.shl_imm(R11, 16);
    code.add_imm32(R11, AF_INET as i32);
    code.mov_data_address(RDX, address);
    code.store_ptr(RDX, R11);
}

fn emit_windows(code: &mut Code, api: NetApi, address: u32, lookup: u32, wsadata: u32) {
    // `WSAStartup(0x0202, &wsadata)` -- the socket library has to be started
    // before any other call, once per process.
    code.label("rt_net_startup");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.mov_imm32_zero(RCX, 0x0202);
    code.mov_data_address(RDX, wsadata);
    if let Some(startup) = api.startup {
        call_import(code, startup);
    }
    code.leave();
    code.ret();

    // `listen(port)`: socket, bind, listen -- the handle, or -1.
    code.label("rt_net_listen");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x40);
    code.store(-8, RDI);
    code.call("rt_net_startup");
    build_sockaddr(code, address, -8);
    code.mov_imm32_zero(RCX, AF_INET);
    code.mov_imm32_zero(RDX, SOCK_STREAM);
    code.mov_imm32_zero(R8, 0);
    if let Some(socket) = api.socket {
        call_import(code, socket);
    }
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "rt_net_listen_fail");
    code.store(-16, RAX);
    code.mov_rr(RCX, RAX);
    code.mov_data_address(RDX, address);
    code.mov_imm32_zero(R8, SOCKADDR_IN_LEN);
    if let Some(bind) = api.bind {
        call_import(code, bind);
    }
    zero_extend_eax(code);
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_NE, "rt_net_listen_abort");
    code.load(RCX, -16);
    code.mov_imm32_zero(RDX, LISTEN_BACKLOG);
    if let Some(listen) = api.listen {
        call_import(code, listen);
    }
    zero_extend_eax(code);
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_NE, "rt_net_listen_abort");
    code.load(RAX, -16);
    code.leave();
    code.ret();
    code.label("rt_net_listen_abort");
    code.load(RCX, -16);
    if let Some(close) = api.close {
        call_import(code, close);
    }
    code.label("rt_net_listen_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `connect(sockaddr)`: socket then connect -- the handle, or -1.
    code.label("rt_net_connect");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x40);
    code.store(-8, RDI);
    // A name that did not resolve leaves no address at all.
    code.test_rr(RDI, RDI);
    code.jcc(CC_E, "rt_net_connect_fail");
    code.call("rt_net_startup");
    code.mov_imm32_zero(RCX, AF_INET);
    code.mov_imm32_zero(RDX, SOCK_STREAM);
    code.mov_imm32_zero(R8, 0);
    if let Some(socket) = api.socket {
        call_import(code, socket);
    }
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "rt_net_connect_fail");
    code.store(-16, RAX);
    code.mov_rr(RCX, RAX);
    code.load(RDX, -8);
    code.mov_imm32_zero(R8, SOCKADDR_IN_LEN);
    if let Some(connect) = api.connect {
        call_import(code, connect);
    }
    zero_extend_eax(code);
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_E, "rt_net_connect_ok");
    // The socket connected to nothing: close it before answering -1.
    code.load(RCX, -16);
    if let Some(close) = api.close {
        call_import(code, close);
    }
    code.label("rt_net_connect_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();
    code.label("rt_net_connect_ok");
    code.load(RAX, -16);
    code.leave();
    code.ret();

    // `lookup(name, port)`: `gethostbyname` answers the first IPv4 address the
    // name has, which goes into a `sockaddr_in` of its own. No address at all
    // answers 0, and the connect that follows then fails the request.
    code.label("rt_net_lookup");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_net_startup");
    // The descriptor's length is its first word; the bytes follow it.
    code.load(RCX, -8);
    code.add_imm32(RCX, 8);
    if let Some(lookup_fn) = api.lookup {
        call_import(code, lookup_fn);
    }
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "rt_net_lookup_fail");
    // `hostent.h_addr_list` is its fifth member: offset 24 on this ABI.
    code.load_ptr_disp32(R11, RAX, 24);
    code.test_rr(R11, R11);
    code.jcc(CC_E, "rt_net_lookup_fail");
    code.load_ptr(R11, R11);
    code.test_rr(R11, R11);
    code.jcc(CC_E, "rt_net_lookup_fail");
    code.load_u32(R10, R11);
    // The port in network order, at bits 16..32.
    code.load(RCX, -16);
    code.mov_rr(R8, RCX);
    code.and_imm32(R8, 0xff);
    code.shl_imm(R8, 8);
    code.shr_imm(RCX, 8);
    code.and_imm32(RCX, 0xff);
    code.or_rr(R8, RCX);
    code.shl_imm(R8, 16);
    // The address in network order, above the port, and the family below it.
    code.shl_imm(R10, 32);
    code.or_rr(R10, R8);
    code.add_imm32(R10, AF_INET as i32);
    code.mov_data_address(RDX, lookup);
    code.store_ptr(RDX, R10);
    code.mov_rr(RAX, RDX);
    code.leave();
    code.ret();
    code.label("rt_net_lookup_fail");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `accept(listener)`: one connection, blocking.
    code.label("rt_net_accept");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.mov_rr(RCX, RDI);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    if let Some(accept) = api.accept {
        call_import(code, accept);
    }
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "rt_net_accept_fail");
    code.leave();
    code.ret();
    code.label("rt_net_accept_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `recv(connection, buffer, capacity)`.
    code.label("rt_net_recv");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.mov_rr(R8, RDX);
    code.mov_rr(RDX, RSI);
    code.mov_rr(RCX, RDI);
    code.mov_imm32_zero(R9, 0);
    if let Some(recv) = api.recv {
        call_import(code, recv);
    }
    // A winsock `int` return: below zero is `SOCKET_ERROR`, which becomes -1.
    code.mov_rr(R11, RAX);
    code.shl_imm(R11, 32);
    code.test_rr(R11, R11);
    code.jcc(CC_L, "rt_net_recv_error");
    code.shr_imm(R11, 32);
    code.mov_rr(RAX, R11);
    code.leave();
    code.ret();
    code.label("rt_net_recv_error");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `send(connection, buffer, length)`.
    code.label("rt_net_send");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.mov_rr(R8, RDX);
    code.mov_rr(RDX, RSI);
    code.mov_rr(RCX, RDI);
    code.mov_imm32_zero(R9, 0);
    if let Some(send) = api.send {
        call_import(code, send);
    }
    code.mov_rr(R11, RAX);
    code.shl_imm(R11, 32);
    code.test_rr(R11, R11);
    code.jcc(CC_L, "rt_net_send_error");
    code.shr_imm(R11, 32);
    code.mov_rr(RAX, R11);
    code.leave();
    code.ret();
    code.label("rt_net_send_error");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `closesocket(handle)`: always 0, so a caller does not have to check.
    code.label("rt_net_close");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x30);
    code.mov_rr(RCX, RDI);
    if let Some(close) = api.close {
        call_import(code, close);
    }
    code.mov_imm32_zero(RAX, 0);
    code.leave();
    code.ret();
}

fn emit_linux(code: &mut Code, address: u32, _lookup: u32) {
    // The socket library needs no start-up call on Linux.
    code.label("rt_net_startup");
    code.mov_imm32_zero(RAX, 0);
    code.ret();

    // The Linux runtime is syscalls only, so it links no resolver: a name
    // answers 0 and the connect that follows fails. A Linux build refuses a
    // host name before this can run (`backend::x86_64::gen`).
    code.label("rt_net_lookup");
    code.xor_rr(RAX, RAX);
    code.ret();

    // `socket(AF_INET, SOCK_STREAM, 0)`, `bind`, `listen`.
    code.label("rt_net_listen");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x20);
    code.store(-8, RDI);
    build_sockaddr(code, address, -8);
    code.mov_imm32_zero(RDI, AF_INET);
    code.mov_imm32_zero(RSI, SOCK_STREAM);
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, LINUX_SOCKET);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_listen_fail");
    code.store(-16, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, address);
    code.mov_imm32_zero(RDX, SOCKADDR_IN_LEN);
    code.mov_imm32_zero(RAX, LINUX_BIND);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_listen_abort");
    code.load(RDI, -16);
    code.mov_imm32_zero(RSI, LISTEN_BACKLOG);
    code.mov_imm32_zero(RAX, LINUX_LISTEN);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_listen_abort");
    code.load(RAX, -16);
    code.leave();
    code.ret();
    code.label("rt_net_listen_abort");
    code.load(RDI, -16);
    code.mov_imm32_zero(RAX, LINUX_CLOSE);
    code.syscall();
    code.label("rt_net_listen_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `connect(sockaddr)`: socket then connect, through two syscalls.
    code.label("rt_net_connect");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x20);
    code.store(-8, RDI);
    // A name that did not resolve leaves no address at all.
    code.test_rr(RDI, RDI);
    code.jcc(CC_E, "rt_net_connect_fail");
    code.mov_imm32_zero(RDI, AF_INET);
    code.mov_imm32_zero(RSI, SOCK_STREAM);
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, LINUX_SOCKET);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_connect_fail");
    code.store(-16, RAX);
    code.mov_rr(RDI, RAX);
    code.load(RSI, -8);
    code.mov_imm32_zero(RDX, SOCKADDR_IN_LEN);
    code.mov_imm32_zero(RAX, LINUX_CONNECT);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_connect_abort");
    code.load(RAX, -16);
    code.leave();
    code.ret();
    code.label("rt_net_connect_abort");
    code.load(RDI, -16);
    code.mov_imm32_zero(RAX, LINUX_CLOSE);
    code.syscall();
    code.label("rt_net_connect_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `accept(listener, NULL, NULL)`.
    code.label("rt_net_accept");
    code.mov_imm32_zero(RSI, 0);
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, LINUX_ACCEPT);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_accept_fail");
    code.ret();
    code.label("rt_net_accept_fail");
    code.mov_imm32(RAX, -1);
    code.ret();

    // `read(connection, buffer, capacity)` -- a socket reads like a file.
    code.label("rt_net_recv");
    code.mov_imm32_zero(RAX, LINUX_READ);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_recv_error");
    code.ret();
    code.label("rt_net_recv_error");
    code.mov_imm32(RAX, -1);
    code.ret();

    // `write(connection, buffer, length)`.
    code.label("rt_net_send");
    code.mov_imm32_zero(RAX, LINUX_WRITE);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "rt_net_send_error");
    code.ret();
    code.label("rt_net_send_error");
    code.mov_imm32(RAX, -1);
    code.ret();

    // `close(handle)`.
    code.label("rt_net_close");
    code.mov_imm32_zero(RAX, LINUX_CLOSE);
    code.syscall();
    code.mov_imm32_zero(RAX, 0);
    code.ret();
}

// ---------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------

/// The socket layer is not reachable from the language yet, so the test builds
/// its own tiny program: listen, accept one connection, copy what arrives to
/// stdout, close, exit. That is enough to prove the imports, the address built
/// by hand, the accept loop's blocking call and the byte copy all work on a
/// real connection.
#[cfg(test)]
mod socket_check {
    use super::*;
    use crate::backend::x86_64::encode::CC_LE;
    use crate::backend::x86_64::Image;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A port nothing is listening on, taken from the system and then given
    /// back. The window before the built program binds it is tiny.
    fn free_port() -> u16 {
        let probe = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        let port = probe.local_addr().expect("the port").port();
        drop(probe);
        port
    }

    fn executable_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "akk-net-check-{}{}",
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        ))
    }

    /// Build the socket program described above and write it to `path`.
    fn build(path: &PathBuf, port: u16) {
        let target = Target::host().expect("a host target");
        let mut code = Code::new();
        let mut data = Data::default();
        let mut imports = Vec::new();
        // Only the two layers this program needs -- stdout and sockets. Both
        // reserve their import slots before any string is interned.
        let platform = crate::runtime::print::declare_imports(&mut data, &mut imports, target);
        let api = declare_imports(&mut data, &mut imports, target);
        let buffer = data.reserve_arena(64);

        // `main`, emitted first: entry 0 is the start of `.text`.
        code.push(RBP);
        code.mov_rbp_rsp();
        code.sub_rsp(0x40);
        code.mov_imm32(RDI, port as i32);
        code.call("rt_net_listen");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "rt_net_check_listen_failed");
        code.store(-8, RAX);
        code.mov_rr(RDI, RAX);
        code.call("rt_net_accept");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "rt_net_check_accept_failed");
        code.store(-16, RAX);
        code.mov_rr(RDI, RAX);
        code.mov_data_address(RSI, buffer);
        code.mov_imm32_zero(RDX, 32);
        code.call("rt_net_recv");
        code.cmp_imm32(RAX, 0);
        code.jcc(CC_LE, "rt_net_check_exit");
        code.mov_rr(RCX, RAX);
        code.mov_data_address(RAX, buffer);
        code.call("rt_write");
        code.jmp("rt_net_check_exit");
        code.label("rt_net_check_listen_failed");
        code.mov_imm32_zero(RAX, 2);
        code.call("rt_exit");
        code.label("rt_net_check_accept_failed");
        code.mov_imm32_zero(RAX, 3);
        code.call("rt_exit");
        code.label("rt_net_check_exit");
        code.mov_imm32_zero(RAX, 0);
        code.call("rt_exit");

        crate::runtime::print::emit_write_and_exit(&mut code, &platform);
        emit(&mut code, &mut data, target, api);
        let (text, data_fixups) = code.finish().expect("the socket routines assemble");
        let (bytes, data_pointers) = data.into_parts();
        let mut image = Image {
            entry: 0,
            text,
            data: bytes,
            data_fixups,
            data_pointers,
            imports,
        };
        let executable = match target {
            Target::WindowsX86_64 => crate::backend::object::pe::write(&mut image),
            Target::LinuxX86_64 => Ok(crate::backend::object::elf::write(&mut image)),
        }
        .expect("the image writes");
        crate::backend::link::write(path, &executable).expect("the executable lands on disk");
    }

    #[test]
    fn the_socket_layer_listens_accepts_and_reads() {
        if !cfg!(target_arch = "x86_64") {
            eprintln!("skipping: the socket layer is x86-64 only");
            return;
        }
        if !cfg!(windows) && !cfg!(target_os = "linux") {
            eprintln!("skipping: no socket layer for this platform");
            return;
        }
        let port = free_port();
        let path = executable_path();
        build(&path, port);

        let child = Command::new(&path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the built program starts");

        // The program binds the port as it starts, so the first connect may
        // arrive a moment too early.
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut stream = None;
        while Instant::now() < deadline {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(connection) => {
                    stream = Some(connection);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        let mut stream = match stream {
            Some(stream) => stream,
            None => {
                let output = child.wait_with_output().expect("the program finishes");
                let _ = std::fs::remove_file(&path);
                panic!(
                    "the compiled program never accepted a connection (exit {:?}, stderr {:?})",
                    output.status.code(),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        };
        stream.write_all(b"PING").expect("the request reaches it");
        stream.flush().expect("the request is flushed");
        let mut answer = Vec::new();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a read timeout");
        let _ = stream.read_to_end(&mut answer);
        drop(stream);

        let output = child.wait_with_output().expect("the program finishes");
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "PING",
            "the compiled program should have written back what it read (exit {:?}, stderr {:?})",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
