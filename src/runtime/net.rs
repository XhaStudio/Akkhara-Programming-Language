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

use crate::backend::x86_64::{
    Code, Data, Import, CC_E, CC_NE, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI,
};
use crate::runtime::print::call_import;
use crate::runtime::Target;

const R12: u8 = 12;
const R13: u8 = 13;
const R14: u8 = 14;
const R15: u8 = 15;
const CC_GE: u8 = 0xD;
const CC_G: u8 = 0xF;
const CC_L: u8 = 0xC;
const CC_LE: u8 = 0xE;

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
        Target::LinuxX86_64 => emit_linux(code, data, address, lookup),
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

fn emit_linux(code: &mut Code, data: &mut Data, address: u32, lookup: u32) {
    // Buffers the Linux resolver needs. Reserved here so their offsets are
    // known while the routine below is emitted.
    let dns_query = data.reserve_arena(512);
    let dns_response = data.reserve_arena(512);
    let ns_addr = data.reserve_arena(16);
    let pollfd = data.reserve_arena(8);
    let hosts_buf = data.reserve_arena(8192);
    let resolv_buf = data.reserve_arena(4096);
    let server_ips = data.blob(&[8, 8, 8, 8, 1, 1, 1, 1]);
    let localhost_name = data.blob(b"localhost");
    let hosts_path = data.blob(b"/etc/hosts\0");
    let resolv_path = data.blob(b"/etc/resolv.conf\0");
    // The socket library needs no start-up call on Linux.
    code.label("rt_net_startup");
    code.mov_imm32_zero(RAX, 0);
    code.ret();

    // `lookup(name, port)`: resolve a host name to an IPv4 address. First
    // `localhost` is answered directly; other names go out as a UDP DNS
    // query to a small list of servers, with a short timeout per server.
    code.label("rt_net_lookup");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(0x200);
    code.push(R12);
    code.push(R13);
    code.push(R14);
    code.push(R15);
    // descriptor -> name length and bytes
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.load_ptr(RAX, RDI);
    code.store(-24, RAX);
    code.mov_rr(RAX, RDI);
    code.add_imm32(RAX, 8);
    code.store(-32, RAX);

    // Answer the common "localhost" name directly.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_NE, "dbg_after_localhost");
    code.mov_imm32(R10, 0x0100007f);
    code.store(-80, R10);
    code.load(R11, -32);
    code.xor_rr(R8, R8);
    code.load_byte_index(R9, R11, R8);
    code.cmp_imm32(R9, 108);
    code.jcc(CC_E, "dbg_localhost_ok");
    code.cmp_imm32(R9, 76);
    code.jcc(CC_E, "dbg_localhost_ok");
    code.jmp("dbg_after_localhost");
    code.label("dbg_localhost_ok");
    code.jmp("dns_build_sockaddr");
    code.label("dbg_after_localhost");
    code.xor_rr(R8, R8);
    code.store(-152, R8);

    // /etc/hosts fallback
    code.mov_data_address(RDI, hosts_path);
    code.mov_imm32_zero(RSI, 0);
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, 2);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "h_done");
    code.store(-120, RAX);
    code.load(RDI, -120);
    code.mov_data_address(RSI, hosts_buf);
    code.mov_imm32_zero(RDX, 8192);
    code.mov_imm32_zero(RAX, 0);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "h_close");
    code.store(-128, RAX);
    code.xor_rr(R10, R10);
    code.label("h_scan");
    code.load(R14, -128);
    code.mov_rr(R15, R10);
    code.load(RAX, -24);
    code.add_rr(R15, RAX);
    code.cmp_rr(R15, R14);
    code.jcc(CC_G, "h_done_scan");
    code.test_rr(R10, R10);
    code.jcc(CC_E, "h_bb_ok");
    code.mov_data_address(R9, hosts_buf);
    code.mov_rr(R8, R10);
    code.sub_imm32(R8, 1);
    code.load_byte_index(R11, R9, R8);
    code.cmp_imm32(R11, 32);
    code.jcc(CC_E, "h_bb_ok");
    code.cmp_imm32(R11, 9);
    code.jcc(CC_E, "h_bb_ok");
    code.cmp_imm32(R11, 10);
    code.jcc(CC_E, "h_bb_ok");
    code.cmp_imm32(R11, 13);
    code.jcc(CC_E, "h_bb_ok");
    code.jmp("h_next");
    code.label("h_bb_ok");
    code.xor_rr(R8, R8);
    code.label("h_cmp");
    code.load(RAX, -24);
    code.cmp_rr(R8, RAX);
    code.jcc(CC_E, "h_cmp_done");
    code.mov_data_address(R9, hosts_buf);
    code.mov_rr(R11, R10);
    code.add_rr(R11, R8);
    code.load_byte_index(R12, R9, R11);
    code.mov_rr(R13, R12);
    code.cmp_imm32(R13, 65);
    code.jcc(CC_L, "h_lc1");
    code.cmp_imm32(R13, 90);
    code.jcc(CC_G, "h_lc1");
    code.add_imm32(R13, 32);
    code.label("h_lc1");
    code.load(RAX, -32);
    code.mov_rr(R9, RAX);
    code.load_byte_index(R11, R9, R8);
    code.mov_rr(RAX, R11);
    code.cmp_imm32(RAX, 65);
    code.jcc(CC_L, "h_lc2");
    code.cmp_imm32(RAX, 90);
    code.jcc(CC_G, "h_lc2");
    code.add_imm32(RAX, 32);
    code.label("h_lc2");
    code.cmp_rr(R13, RAX);
    code.jcc(CC_NE, "h_next");
    code.add_imm32(R8, 1);
    code.jmp("h_cmp");
    code.label("h_cmp_done");
    code.mov_rr(R15, R10);
    code.load(RAX, -24);
    code.add_rr(R15, RAX);
    code.load(R14, -128);
    code.cmp_rr(R15, R14);
    code.jcc(CC_E, "h_ba_ok");
    code.mov_data_address(R9, hosts_buf);
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 32);
    code.jcc(CC_E, "h_ba_ok");
    code.cmp_imm32(R11, 9);
    code.jcc(CC_E, "h_ba_ok");
    code.cmp_imm32(R11, 10);
    code.jcc(CC_E, "h_ba_ok");
    code.cmp_imm32(R11, 13);
    code.jcc(CC_E, "h_ba_ok");
    code.cmp_imm32(R11, 35);
    code.jcc(CC_E, "h_ba_ok");
    code.jmp("h_next");
    code.label("h_ba_ok");
    code.mov_rr(R15, R10);
    code.label("h_ls");
    code.test_rr(R15, R15);
    code.jcc(CC_E, "h_ls_done");
    code.mov_data_address(R9, hosts_buf);
    code.mov_rr(R8, R15);
    code.sub_imm32(R8, 1);
    code.load_byte_index(R11, R9, R8);
    code.cmp_imm32(R11, 10);
    code.jcc(CC_E, "h_ls_done");
    code.sub_imm32(R15, 1);
    code.jmp("h_ls");
    code.label("h_ls_done");
    code.label("h_ss");
    code.mov_data_address(R9, hosts_buf);
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 32);
    code.jcc(CC_E, "h_ss_one");
    code.cmp_imm32(R11, 9);
    code.jcc(CC_E, "h_ss_one");
    code.jmp("h_parse");
    code.label("h_ss_one");
    code.add_imm32(R15, 1);
    code.jmp("h_ss");
    code.label("h_parse");
    code.xor_rr(R13, R13);
    code.label("h_oct_loop");
    code.cmp_imm32(R13, 4);
    code.jcc(CC_E, "h_oct_done");
    code.xor_rr(R8, R8);
    code.xor_rr(R12, R12);
    code.label("h_dig");
    code.mov_data_address(R9, hosts_buf);
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 48);
    code.jcc(CC_L, "h_dig_done");
    code.cmp_imm32(R11, 57);
    code.jcc(CC_G, "h_dig_done");
    code.mov_rr(R10, R11);
    code.sub_imm32(R10, 48);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 3);
    code.shl_imm(R8, 1);
    code.add_rr(R8, R9);
    code.add_rr(R8, R10);
    code.cmp_imm32(R8, 255);
    code.jcc(CC_G, "h_next");
    code.mov_imm32(R12, 1);
    code.add_imm32(R15, 1);
    code.jmp("h_dig");
    code.label("h_dig_done");
    code.test_rr(R12, R12);
    code.jcc(CC_E, "h_next");
    code.cmp_imm32(R13, 0);
    code.jcc(CC_NE, "h_st1");
    code.store(-160, R8);
    code.jmp("h_stdone");
    code.label("h_st1");
    code.cmp_imm32(R13, 1);
    code.jcc(CC_NE, "h_st2");
    code.store(-168, R8);
    code.jmp("h_stdone");
    code.label("h_st2");
    code.cmp_imm32(R13, 2);
    code.jcc(CC_NE, "h_st3");
    code.store(-176, R8);
    code.jmp("h_stdone");
    code.label("h_st3");
    code.store(-184, R8);
    code.label("h_stdone");
    code.cmp_imm32(R13, 3);
    code.jcc(CC_E, "h_oct_done");
    code.mov_data_address(R9, hosts_buf);
    code.load_byte_index(R10, R9, R15);
    code.cmp_imm32(R10, 46);
    code.jcc(CC_NE, "h_next");
    code.add_imm32(R15, 1);
    code.add_imm32(R13, 1);
    code.jmp("h_oct_loop");
    code.label("h_oct_done");
    code.mov_data_address(R9, hosts_buf);
    code.load_byte_index(R10, R9, R15);
    code.cmp_imm32(R10, 32);
    code.jcc(CC_E, "h_ipok");
    code.cmp_imm32(R10, 9);
    code.jcc(CC_E, "h_ipok");
    code.cmp_imm32(R10, 10);
    code.jcc(CC_E, "h_ipok");
    code.cmp_imm32(R10, 13);
    code.jcc(CC_E, "h_ipok");
    code.cmp_imm32(R10, 35);
    code.jcc(CC_E, "h_ipok");
    code.load(R14, -128);
    code.cmp_rr(R15, R14);
    code.jcc(CC_E, "h_ipok");
    code.jmp("h_next");
    code.label("h_ipok");
    code.load(R8, -160);
    code.load(R9, -168);
    code.shl_imm(R9, 8);
    code.or_rr(R8, R9);
    code.load(R9, -176);
    code.shl_imm(R9, 16);
    code.or_rr(R8, R9);
    code.load(R9, -184);
    code.shl_imm(R9, 24);
    code.or_rr(R8, R9);
    code.store(-80, R8);
    code.load(RDI, -120);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.jmp("dns_build_sockaddr");
    code.label("h_next");
    code.add_imm32(R10, 1);
    code.jmp("h_scan");
    code.label("h_done_scan");
    code.label("h_close");
    code.load(RDI, -120);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.label("h_done");

    // /etc/resolv.conf
    code.mov_data_address(RDI, resolv_path);
    code.mov_imm32_zero(RSI, 0);
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, 2);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "r_done");
    code.store(-120, RAX);
    code.load(RDI, -120);
    code.mov_data_address(RSI, resolv_buf);
    code.mov_imm32_zero(RDX, 4096);
    code.mov_imm32_zero(RAX, 0);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "r_close");
    code.store(-128, RAX);
    code.xor_rr(R10, R10);
    code.label("r_scan");
    code.load(R14, -128);
    code.cmp_rr(R10, R14);
    code.jcc(CC_GE, "r_close");
    code.mov_rr(R15, R10);
    code.add_imm32(R15, 10);
    code.cmp_rr(R15, R14);
    code.jcc(CC_G, "r_next");
    code.mov_data_address(R9, resolv_buf);
    code.xor_rr(R8, R8);
    code.label("r_tok");
    code.cmp_imm32(R8, 10);
    code.jcc(CC_E, "r_tok_ok");
    code.mov_rr(R11, R10);
    code.add_rr(R11, R8);
    code.load_byte_index(R12, R9, R11);
    code.mov_rr(R13, R12);
    code.cmp_imm32(R13, 65);
    code.jcc(CC_L, "r_lc");
    code.cmp_imm32(R13, 90);
    code.jcc(CC_G, "r_lc");
    code.add_imm32(R13, 32);
    code.label("r_lc");
    code.cmp_imm32(R8, 0); code.jcc(CC_NE, "r_e1"); code.mov_imm32(R11, 110); code.jmp("r_ed");
    code.label("r_e1");
    code.cmp_imm32(R8, 1); code.jcc(CC_NE, "r_e2"); code.mov_imm32(R11, 97); code.jmp("r_ed");
    code.label("r_e2");
    code.cmp_imm32(R8, 2); code.jcc(CC_NE, "r_e3"); code.mov_imm32(R11, 109); code.jmp("r_ed");
    code.label("r_e3");
    code.cmp_imm32(R8, 3); code.jcc(CC_NE, "r_e4"); code.mov_imm32(R11, 101); code.jmp("r_ed");
    code.label("r_e4");
    code.cmp_imm32(R8, 4); code.jcc(CC_NE, "r_e5"); code.mov_imm32(R11, 115); code.jmp("r_ed");
    code.label("r_e5");
    code.cmp_imm32(R8, 5); code.jcc(CC_NE, "r_e6"); code.mov_imm32(R11, 101); code.jmp("r_ed");
    code.label("r_e6");
    code.cmp_imm32(R8, 6); code.jcc(CC_NE, "r_e7"); code.mov_imm32(R11, 114); code.jmp("r_ed");
    code.label("r_e7");
    code.cmp_imm32(R8, 7); code.jcc(CC_NE, "r_e8"); code.mov_imm32(R11, 118); code.jmp("r_ed");
    code.label("r_e8");
    code.cmp_imm32(R8, 8); code.jcc(CC_NE, "r_e9"); code.mov_imm32(R11, 101); code.jmp("r_ed");
    code.label("r_e9");
    code.mov_imm32(R11, 114);
    code.label("r_ed");
    code.cmp_rr(R13, R11);
    code.jcc(CC_NE, "r_next");
    code.add_imm32(R8, 1);
    code.jmp("r_tok");
    code.label("r_tok_ok");
    code.mov_rr(R15, R10);
    code.add_imm32(R15, 10);
    code.cmp_rr(R15, R14);
    code.jcc(CC_E, "r_boundary_ok");
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 32);
    code.jcc(CC_E, "r_boundary_ok");
    code.cmp_imm32(R11, 9);
    code.jcc(CC_E, "r_boundary_ok");
    code.cmp_imm32(R11, 10);
    code.jcc(CC_E, "r_boundary_ok");
    code.cmp_imm32(R11, 13);
    code.jcc(CC_E, "r_boundary_ok");
    code.jmp("r_next");
    code.label("r_boundary_ok");
    code.label("r_skip");
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 32);
    code.jcc(CC_E, "r_skip_one");
    code.cmp_imm32(R11, 9);
    code.jcc(CC_E, "r_skip_one");
    code.jmp("r_parse_ip");
    code.label("r_skip_one");
    code.add_imm32(R15, 1);
    code.jmp("r_skip");
    code.label("r_parse_ip");
    code.xor_rr(R13, R13);
    code.label("r_oct_loop");
    code.cmp_imm32(R13, 4);
    code.jcc(CC_E, "r_oct_done");
    code.xor_rr(R8, R8);
    code.xor_rr(R12, R12);
    code.label("r_dig");
    code.mov_data_address(R9, resolv_buf);
    code.load_byte_index(R11, R9, R15);
    code.cmp_imm32(R11, 48);
    code.jcc(CC_L, "r_dig_done");
    code.cmp_imm32(R11, 57);
    code.jcc(CC_G, "r_dig_done");
    code.mov_rr(R10, R11);
    code.sub_imm32(R10, 48);
    code.mov_rr(R9, R8);
    code.shl_imm(R9, 3);
    code.shl_imm(R8, 1);
    code.add_rr(R8, R9);
    code.add_rr(R8, R10);
    code.cmp_imm32(R8, 255);
    code.jcc(CC_G, "r_next");
    code.mov_imm32(R12, 1);
    code.add_imm32(R15, 1);
    code.jmp("r_dig");
    code.label("r_dig_done");
    code.test_rr(R12, R12);
    code.jcc(CC_E, "r_next");
    code.cmp_imm32(R13, 0); code.jcc(CC_NE, "r_st1"); code.store(-160, R8); code.jmp("r_stdone");
    code.label("r_st1");
    code.cmp_imm32(R13, 1); code.jcc(CC_NE, "r_st2"); code.store(-168, R8); code.jmp("r_stdone");
    code.label("r_st2");
    code.cmp_imm32(R13, 2); code.jcc(CC_NE, "r_st3"); code.store(-176, R8); code.jmp("r_stdone");
    code.label("r_st3");
    code.store(-184, R8);
    code.label("r_stdone");
    code.cmp_imm32(R13, 3);
    code.jcc(CC_E, "r_oct_done");
    code.mov_data_address(R9, resolv_buf);
    code.load_byte_index(R10, R9, R15);
    code.cmp_imm32(R10, 46);
    code.jcc(CC_NE, "r_next");
    code.add_imm32(R15, 1);
    code.add_imm32(R13, 1);
    code.jmp("r_oct_loop");
    code.label("r_oct_done");
    code.load(R8, -160);
    code.load(R9, -168);
    code.shl_imm(R9, 8);
    code.or_rr(R8, R9);
    code.load(R9, -176);
    code.shl_imm(R9, 16);
    code.or_rr(R8, R9);
    code.load(R9, -184);
    code.shl_imm(R9, 24);
    code.or_rr(R8, R9);
    code.store(-152, R8);
    code.jmp("r_close");
    code.label("r_next");
    code.add_imm32(R10, 1);
    code.jmp("r_scan");
    code.label("r_close");
    code.load(RDI, -120);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.label("r_done");
    // Build a minimal DNS A query for the name into `dns_query`.
    code.mov_data_address(R9, dns_query);
    code.xor_rr(R8, R8);
    code.store_ptr(R9, R8);
    code.mov_rr(R10, R9);
    code.add_imm32(R10, 8);
    code.store_ptr(R10, R8);
    // ID 0x1234, flags 0x0100, QDCOUNT 1
    code.mov_imm32(R8, 0x12);
    code.mov_imm32(R11, 0);
    code.store_byte_index(R9, R11, R8);
    code.mov_imm32(R8, 0x34);
    code.mov_imm32(R11, 1);
    code.store_byte_index(R9, R11, R8);
    code.mov_imm32(R8, 0x01);
    code.mov_imm32(R11, 2);
    code.store_byte_index(R9, R11, R8);
    code.mov_imm32(R8, 0x00);
    code.mov_imm32(R11, 3);
    code.store_byte_index(R9, R11, R8);
    code.mov_imm32(R8, 0x00);
    code.mov_imm32(R11, 4);
    code.store_byte_index(R9, R11, R8);
    code.mov_imm32(R8, 0x01);
    code.mov_imm32(R11, 5);
    code.store_byte_index(R9, R11, R8);
    // QNAME
    code.mov_imm32(R15, 12);
    code.xor_rr(R10, R10);
    code.label("dq_loop");
    code.load(R8, -24);
    code.cmp_rr(R10, R8);
    code.jcc(CC_GE, "dq_final");
    code.mov_rr(R13, R15);
    code.add_imm32(R15, 1);
    code.xor_rr(R12, R12);
    code.label("dq_label");
    code.load(R8, -24);
    code.cmp_rr(R10, R8);
    code.jcc(CC_GE, "dq_label_end");
    code.load(R9, -32);
    code.load_byte_index(R8, R9, R10);
    code.cmp_imm32(R8, 46);
    code.jcc(CC_E, "dq_label_end");
    code.mov_data_address(R9, dns_query);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.add_imm32(R12, 1);
    code.add_imm32(R10, 1);
    code.jmp("dq_label");
    code.label("dq_label_end");
    code.mov_data_address(R9, dns_query);
    code.mov_rr(R11, R13);
    code.store_byte_index(R9, R11, R12);
    code.load(R8, -24);
    code.cmp_rr(R10, R8);
    code.jcc(CC_GE, "dq_final");
    code.add_imm32(R10, 1);
    code.jmp("dq_loop");
    code.label("dq_final");
    code.mov_data_address(R9, dns_query);
    code.xor_rr(R8, R8);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.mov_imm32(R8, 0);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.mov_imm32(R8, 1);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.mov_imm32(R8, 0);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.mov_imm32(R8, 1);
    code.mov_rr(R11, R15);
    code.store_byte_index(R9, R11, R8);
    code.add_imm32(R15, 1);
    code.store(-56, R15);
    // server loop: two servers
    code.xor_rr(R13, R13);
    code.label("dns_server_loop");
    code.store(-100, R13);
    code.cmp_imm32(R13, 3);
    code.jcc(CC_E, "dns_fail");
    // load server ip u32
    code.cmp_imm32(R13, 0);
    code.jcc(CC_NE, "srv_not0");
    code.load(R15, -152);
    code.test_rr(R15, R15);
    code.jcc(CC_E, "dns_next_server");
    code.jmp("srv_ip_done");
    code.label("srv_not0");
    code.cmp_imm32(R13, 1);
    code.jcc(CC_NE, "srv_idx2");
    code.mov_data_address(R14, server_ips);
    code.load_u32(R15, R14);
    code.jmp("srv_ip_done");
    code.label("srv_idx2");
    code.mov_data_address(R14, server_ips);
    code.add_imm32(R14, 4);
    code.load_u32(R15, R14);
    code.label("srv_ip_done");
    code.store(-88, R15); // current server ip
    // socket
    code.mov_imm32_zero(RDI, 2); // AF_INET
    code.mov_imm32_zero(RSI, 2); // SOCK_DGRAM
    code.mov_imm32_zero(RDX, 0);
    code.mov_imm32_zero(RAX, 41);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "dns_next_server");
    code.store(-40, RAX); // fd
    // build ns_addr (16 bytes): family+port+ip
    code.mov_data_address(R10, ns_addr);
    code.mov_imm32(R9, 0);
    // store 8-byte first word: AF_INET | (53 netorder <<16) | (ip <<32)
    // port 53 network order = 53<<8? 53 = 0x0035, network order bytes 0x00,0x35 -> u16 0x3500.
    code.mov_imm32(R8, 53);
    // network order port
    code.mov_rr(R11, R8);
    code.and_imm32(R11, 0xff);
    code.shl_imm(R11, 8);
    code.shr_imm(R8, 8);
    code.and_imm32(R8, 0xff);
    code.or_rr(R11, R8);
    code.shl_imm(R11, 16);
    code.add_imm32(R11, 2); // AF_INET
    code.load(R8, -88);
    code.shl_imm(R8, 32);
    code.or_rr(R11, R8);
    code.store_ptr(R10, R11);
    // sendto
    code.load(RDI, -40);
    code.mov_data_address(RSI, dns_query);
    code.load(RDX, -56);
    code.mov_imm32_zero(R10, 0);
    code.mov_data_address(R8, ns_addr);
    code.mov_imm32_zero(R9, 16);
    code.mov_imm32_zero(RAX, 44);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "dns_close_continue");
    // poll
    code.mov_data_address(R10, pollfd);
    code.load(RAX, -40);
    // store fd as i32? pollfd first 4 bytes. Use 64-bit store
    code.store_ptr(R10, RAX);
    // events = 1 (POLLIN) at offset 4 (short). store word
    code.mov_imm32(R9, 1);
    code.mov_imm32(R8, 4);
    code.store_byte_index(R10, R8, R9);
    code.mov_imm32(R9, 0);
    code.mov_imm32(R8, 5);
    code.store_byte_index(R10, R8, R9);
    code.mov_imm32(R8, 6);
    code.store_byte_index(R10, R8, R9);
    code.mov_imm32(R8, 7);
    code.store_byte_index(R10, R8, R9);
    // poll
    code.mov_data_address(RDI, pollfd);
    code.mov_imm32_zero(RSI, 1);
    code.mov_imm32_zero(RDX, 2000);
    code.mov_imm32_zero(RAX, 7);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "dns_close_continue");
    // recvfrom
    code.load(RDI, -40);
    code.mov_data_address(RSI, dns_response);
    code.mov_imm32_zero(RDX, 512);
    code.mov_imm32_zero(R10, 0);
    code.mov_imm32_zero(R8, 0);
    code.mov_imm32_zero(R9, 0);
    code.mov_imm32_zero(RAX, 45);
    code.syscall();
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "dns_close_continue");
    code.store(-48, RAX); // resp_len

    // parse response
    code.mov_data_address(R10, dns_response);
    // QR bit and RCODE
    code.mov_imm32(R11, 2);
    code.load_byte_index(R9, R10, R11);
    code.mov_rr(R8, R9);
    code.and_imm32(R8, 0x80);
    code.cmp_imm32(R8, 0x80);
    code.jcc(CC_NE, "dns_parse_fail");
    code.mov_imm32(R11, 3);
    code.load_byte_index(R9, R10, R11);
    code.mov_rr(R8, R9);
    code.and_imm32(R8, 0x0F);
    code.cmp_imm32(R8, 0);
    code.jcc(CC_NE, "dns_parse_fail");
    // qdcount = bytes[4..6]
    code.mov_imm32(R11, 4);
    code.load_byte_index(R9, R10, R11);
    code.shl_imm(R9, 8);
    code.mov_imm32(R11, 5);
    code.load_byte_index(R8, R10, R11);
    code.or_rr(R9, R8);
    code.store(-84, R9);
    // ancount = bytes[6..8]
    code.mov_imm32(R11, 6);
    code.load_byte_index(R9, R10, R11);
    code.shl_imm(R9, 8);
    code.mov_imm32(R11, 7);
    code.load_byte_index(R8, R10, R11);
    code.or_rr(R9, R8);
    code.store(-92, R9);

    // skip questions
    code.mov_imm32(R11, 12);
    code.store(-72, R11);
    code.label("dns_skip_q");
    code.load(R8, -84);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "dns_skip_q_done");
    // skip name
    code.mov_data_address(R9, dns_response);
    code.load(R10, -72);
    code.label("dns_skipname_q");
    code.load_byte_index(R8, R9, R10);
    code.cmp_imm32(R8, 0);
    code.jcc(CC_E, "dns_skipname_q_zero");
    code.mov_rr(R11, R8);
    code.and_imm32(R11, 0xC0);
    code.cmp_imm32(R11, 0xC0);
    code.jcc(CC_E, "dns_skipname_q_ptr");
    code.mov_rr(R11, R8);
    code.add_imm32(R11, 1);
    code.add_rr(R10, R11);
    code.jmp("dns_skipname_q");
    code.label("dns_skipname_q_ptr");
    code.add_imm32(R10, 2);
    code.jmp("dns_skipname_q_done");
    code.label("dns_skipname_q_zero");
    code.add_imm32(R10, 1);
    code.label("dns_skipname_q_done");
    code.store(-72, R10);
    // skip type+class
    code.load(R10, -72);
    code.add_imm32(R10, 4);
    code.store(-72, R10);
    code.load(R8, -84);
    code.sub_imm32(R8, 1);
    code.store(-84, R8);
    code.jmp("dns_skip_q");
    code.label("dns_skip_q_done");

    // parse answers
    code.label("dns_ans_loop");
    code.load(R8, -92);
    code.test_rr(R8, R8);
    code.jcc(CC_E, "dns_parse_fail");
    // skip answer name
    code.mov_data_address(R9, dns_response);
    code.load(R10, -72);
    code.label("dns_skipname_a");
    code.load_byte_index(R8, R9, R10);
    code.cmp_imm32(R8, 0);
    code.jcc(CC_E, "dns_skipname_a_zero");
    code.mov_rr(R11, R8);
    code.and_imm32(R11, 0xC0);
    code.cmp_imm32(R11, 0xC0);
    code.jcc(CC_E, "dns_skipname_a_ptr");
    code.mov_rr(R11, R8);
    code.add_imm32(R11, 1);
    code.add_rr(R10, R11);
    code.jmp("dns_skipname_a");
    code.label("dns_skipname_a_ptr");
    code.add_imm32(R10, 2);
    code.jmp("dns_skipname_a_done");
    code.label("dns_skipname_a_zero");
    code.add_imm32(R10, 1);
    code.label("dns_skipname_a_done");
    code.store(-72, R10);
    // type at off, class off+2, ttl off+4..+7, rdlength off+8..+9
    code.load(R10, -72);
    code.mov_data_address(R9, dns_response);
    // type
    code.load_byte_index(R8, R9, R10);
    code.shl_imm(R8, 8);
    code.mov_rr(R11, R10);
    code.add_imm32(R11, 1);
    code.load_byte_index(R12, R9, R11);
    code.or_rr(R8, R12);
    // class
    code.mov_rr(R11, R10);
    code.add_imm32(R11, 2);
    code.load_byte_index(R12, R9, R11);
    code.shl_imm(R12, 8);
    code.mov_rr(RAX, R10);
    code.add_imm32(RAX, 3);
    code.load_byte_index(R13, R9, RAX);
    code.or_rr(R12, R13);
    // rdlength at off+8
    code.mov_rr(R11, R10);
    code.add_imm32(R11, 8);
    code.load_byte_index(R13, R9, R11);
    code.shl_imm(R13, 8);
    code.mov_rr(RAX, R10);
    code.add_imm32(RAX, 9);
    code.load_byte_index(R14, R9, RAX);
    code.or_rr(R13, R14);
    // check type==1 && class==1 && rdlength==4
    code.cmp_imm32(R8, 1);
    code.jcc(CC_NE, "dns_ans_next");
    code.cmp_imm32(R12, 1);
    code.jcc(CC_NE, "dns_ans_next");
    code.cmp_imm32(R13, 4);
    code.jcc(CC_NE, "dns_ans_next");
    // extract IP at off+10
    code.mov_rr(R11, R10);
    code.add_imm32(R11, 10);
    code.load_byte_index(R8, R9, R11);
    code.mov_rr(R12, R11);
    code.add_imm32(R12, 1);
    code.load_byte_index(R13, R9, R12);
    code.shl_imm(R13, 8);
    code.or_rr(R8, R13);
    code.mov_rr(R12, R11);
    code.add_imm32(R12, 2);
    code.load_byte_index(R13, R9, R12);
    code.shl_imm(R13, 16);
    code.or_rr(R8, R13);
    code.mov_rr(R12, R11);
    code.add_imm32(R12, 3);
    code.load_byte_index(R13, R9, R12);
    code.shl_imm(R13, 24);
    code.or_rr(R8, R13);
    code.store(-80, R8);
    code.jmp("dns_build_sockaddr");

    code.label("dns_ans_next");
    // off += 10 + rdlength
    code.load(R10, -72);
    code.add_imm32(R10, 10);
    code.add_rr(R10, R13);
    code.store(-72, R10);
    code.load(R8, -92);
    code.sub_imm32(R8, 1);
    code.store(-92, R8);
    code.jmp("dns_ans_loop");

    code.label("dns_parse_fail");
    code.label("dns_close_continue");
    // close socket
    code.load(RDI, -40);
    code.mov_imm32_zero(RAX, 3);
    code.syscall();
    code.label("dns_next_server");
    code.load(R13, -100);
    code.add_imm32(R13, 1);
    code.jmp("dns_server_loop");

    code.label("dns_fail");
    code.xor_rr(RAX, RAX);
    code.pop(R15);
    code.pop(R14);
    code.pop(R13);
    code.pop(R12);
    code.leave();
    code.ret();

    code.label("dns_build_sockaddr");
    code.load(R8, -16);
    code.mov_rr(R11, R8);
    code.and_imm32(R11, 0xff);
    code.shl_imm(R11, 8);
    code.mov_rr(R9, R8);
    code.shr_imm(R9, 8);
    code.and_imm32(R9, 0xff);
    code.or_rr(R11, R9);
    code.shl_imm(R11, 16);
    code.add_imm32(R11, 2);
    code.load(R10, -80);
    code.shl_imm(R10, 32);
    code.or_rr(R10, R11);
    code.mov_data_address(RDX, lookup);
    code.store_ptr(RDX, R10);
    code.mov_rr(RAX, RDX);
    code.pop(R15);
    code.pop(R14);
    code.pop(R13);
    code.pop(R12);
    code.leave();
    code.ret();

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
