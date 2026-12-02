//! The HTTP/1.1 request parser for compiled programs: step 2 of the native
//! plan (`Step.md`).
//!
//! `rt_http_request(connection, buffer, capacity)` reads one request off a
//! connection and answers a six-word record:
//!
//! | word | holds |
//! |---|---|
//! | 0 | `method` -- a string descriptor |
//! | 8 | `path` -- the request target before `?` |
//! | 16 | `query` -- the text after `?`, or `""` |
//! | 24 | `body` -- exactly `Content-Length` bytes, or `""` |
//! | 32 | `headers` -- each header line, `\r` removed, `\n` ended |
//! | 40 | the status to answer instead: `0` when the request parsed, `400` or `413` |
//!
//! The same rules the interpreter's server library follows, so a compiled
//! server answers the same requests the same way: the head ends at the first
//! `\r\n\r\n`, the method must be uppercase ASCII, the target must start with
//! `/`, the query is split off at the first `?`, the headers are read as
//! received with their CRs dropped, and the body is exactly `Content-Length`
//! bytes. A head that will not fit in `capacity` is a `400`; a body larger
//! than what is left of it, or larger than the caller's limit, is a `413`.
//! Nothing here builds the Akkhara request *object* yet -- that arrives with
//! the route table in step 3, which supplies `path_params`, and every field
//! here is already the text that object will carry.
//!
//! A failed parse still answers a record, with the status set and every string
//! word zero, so a caller has one shape to handle.
//!
//! Helpers, all following the runtime convention (arguments in `rdi`, `rsi`,
//! `rdx`, `rcx`; answer in `rax`):
//!
//! * `rt_http_find` -- index of `needle` in a byte range, or `-1`.
//! * `rt_http_slice` -- a fresh string descriptor holding `length` bytes.
//! * `rt_http_headers` -- the header block normalised to `Name: value\n`.
//! * `rt_http_length` -- the `Content-Length` value, or `-1` when absent.
//! * `rt_http_request` -- the whole parse, as the record above.

use crate::backend::x86_64::encode::{CC_E, CC_G, CC_GE, CC_L, CC_LE, CC_NE};
use crate::backend::x86_64::{Code, Data, R10, R11, R8, R9, RAX, RBP, RCX, RDI, RDX, RSI};

/// The record `rt_http_request` answers, in bytes.
pub(crate) const RECORD_SIZE: u32 = 6 * 8;
/// Where the status word sits inside it.
pub(crate) const RECORD_STATUS: i32 = 40;

/// Emit the parser. The interned and blobbed constants are per executable, so
/// every sentence and separator is one copy in the image.
pub(crate) fn emit(code: &mut Code, data: &mut Data) {
    let crlf2 = data.blob(b"\r\n\r\n");
    let crlf = data.blob(b"\r\n");
    let space = data.blob(b" ");
    let question = data.blob(b"?");
    let name = data.blob(b"content-length");
    let empty = data.intern("");

    emit_find(code);
    emit_slice(code);
    emit_headers(code);
    emit_length(code, name);
    emit_request(code, crlf2, crlf, space, question, empty);
}

/// `rt_http_find(hay, hay_len, needle, needle_len)` -> the index of the first
/// match, or `-1`.
fn emit_find(code: &mut Code) {
    code.label("rt_http_find");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 hay, -16 hay length, -24 needle, -32 needle length, -40 i, -48 j,
    // -56 hay + i.
    code.sub_rsp(0x40);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);

    code.label("http_find_outer");
    // `i + needle_len > hay_len` leaves no room for a match.
    code.load(RAX, -40);
    code.load(R10, -32);
    code.add_rr(RAX, R10);
    code.load(R11, -16);
    code.cmp_rr(RAX, R11);
    code.jcc(CC_G, "http_find_miss");
    code.load(R10, -8);
    code.load(R11, -40);
    code.add_rr(R10, R11);
    code.store(-56, R10);
    code.xor_rr(RAX, RAX);
    code.store(-48, RAX);

    code.label("http_find_inner");
    code.load(RAX, -48);
    code.load(R11, -32);
    code.cmp_rr(RAX, R11);
    code.jcc(CC_GE, "http_find_hit");
    code.load(R10, -56);
    code.load(R11, -48);
    code.load_byte_index(R8, R10, R11);
    code.load(R10, -24);
    code.load_byte_index(R9, R10, R11);
    code.cmp_rr(R8, R9);
    code.jcc(CC_NE, "http_find_next");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("http_find_inner");

    code.label("http_find_next");
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.jmp("http_find_outer");

    code.label("http_find_hit");
    code.load(RAX, -40);
    code.leave();
    code.ret();
    code.label("http_find_miss");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();
}

/// `rt_http_slice(pointer, length)` -> a fresh string descriptor.
fn emit_slice(code: &mut Code) {
    code.label("rt_http_slice");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 pointer, -16 length, -24 descriptor.
    code.sub_rsp(0x30);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_rr(RDI, RSI);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.load(RCX, -16);
    code.store_ptr(RAX, RCX);
    code.mov_rr(RDI, RAX);
    code.add_imm32(RDI, 8);
    code.load(RSI, -8);
    code.load(RCX, -16);
    code.rep_movsb();
    code.load(RAX, -24);
    code.leave();
    code.ret();
}

/// `rt_http_headers(pointer, length)` -> a string descriptor of the header
/// block with every `\r` dropped. The block arrives as `Name: value\r\n` lines
/// ending in the blank line's first CRLF, which the caller excludes; dropping
/// the CRs leaves the `Name: value\n` shape the interpreter's request object
/// carries.
fn emit_headers(code: &mut Code) {
    code.label("rt_http_headers");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 source, -16 length, -24 descriptor, -32 destination, -40 i, -48 out.
    code.sub_rsp(0x40);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_rr(RDI, RSI);
    code.add_imm32(RDI, 1);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_rr(R10, RAX);
    code.add_imm32(R10, 8);
    code.store(-32, R10);
    code.xor_rr(RAX, RAX);
    code.store(-40, RAX);
    code.store(-48, RAX);

    code.label("http_headers_loop");
    code.load(R11, -40);
    code.load(R10, -16);
    code.cmp_rr(R11, R10);
    code.jcc(CC_GE, "http_headers_done");
    code.load(RDX, -8);
    code.load_byte_index(R8, RDX, R11);
    code.load(R11, -40);
    code.inc(R11);
    code.store(-40, R11);
    code.cmp_imm32(R8, 13);
    code.jcc(CC_E, "http_headers_loop");
    code.load(R9, -32);
    code.load(R11, -48);
    code.store_byte_index(R9, R11, R8);
    code.load(R11, -48);
    code.inc(R11);
    code.store(-48, R11);
    code.jmp("http_headers_loop");

    code.label("http_headers_done");
    code.load(R10, -24);
    code.load(R11, -48);
    code.store_ptr(R10, R11);
    code.mov_rr(RAX, R10);
    code.leave();
    code.ret();
}

/// `rt_http_length(pointer, length)` -> the `Content-Length` value, or `-1`.
///
/// The header block it reads is the normalised one, so a line ends at `\n` and
/// the name is compared case-insensitively against `content-length`.
fn emit_length(code: &mut Code, name: u32) {
    code.label("rt_http_length");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 text, -16 length, -24 line start, -32 line end, -40 colon, -48 j,
    // -56 value.
    code.sub_rsp(0x60);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.xor_rr(RAX, RAX);
    code.store(-24, RAX);

    code.label("http_length_line");
    code.load(RAX, -24);
    code.load(R10, -16);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_GE, "http_length_none");
    // Find the end of this line: the first `\n`, or the end of the block.
    code.store(-48, RAX);
    code.label("http_length_scan");
    code.load(RAX, -48);
    code.load(R10, -16);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_GE, "http_length_line_end");
    code.load(R10, -8);
    code.load(R11, -48);
    code.load_byte_index(R8, R10, R11);
    code.cmp_imm32(R8, 10);
    code.jcc(CC_E, "http_length_line_end");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("http_length_scan");
    code.label("http_length_line_end");
    code.load(RAX, -48);
    code.store(-32, RAX);

    // Find the colon that separates the name from the value.
    code.load(RAX, -24);
    code.store(-40, RAX);
    code.label("http_length_colon");
    code.load(RAX, -40);
    code.load(R10, -32);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_GE, "http_length_next");
    code.load(R10, -8);
    code.load(R11, -40);
    code.load_byte_index(R8, R10, R11);
    code.cmp_imm32(R8, 58);
    code.jcc(CC_E, "http_length_have_colon");
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-40, RAX);
    code.jmp("http_length_colon");

    code.label("http_length_next");
    code.load(RAX, -32);
    code.inc(RAX);
    code.store(-24, RAX);
    code.jmp("http_length_line");

    code.label("http_length_have_colon");
    // The name is exactly `content-length`, compared without case.
    code.load(RAX, -40);
    code.load(R10, -24);
    code.sub_rr(RAX, R10);
    code.cmp_imm32(RAX, 14);
    code.jcc(CC_NE, "http_length_next");
    code.mov_data_address(R9, name);
    code.xor_rr(RAX, RAX);
    code.store(-48, RAX);
    code.label("http_length_name");
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 14);
    code.jcc(CC_GE, "http_length_name_ok");
    code.load(R10, -8);
    code.load(R11, -24);
    code.add_rr(R10, R11);
    code.load(R11, -48);
    code.load_byte_index(R8, R10, R11);
    // `A`-`Z` becomes `a`-`z`.
    code.cmp_imm32(R8, 65);
    code.jcc(CC_L, "http_length_name_lowered");
    code.cmp_imm32(R8, 90);
    code.jcc(CC_G, "http_length_name_lowered");
    code.add_imm32(R8, 32);
    code.label("http_length_name_lowered");
    code.load_byte_index(RDI, R9, R11);
    code.cmp_rr(R8, RDI);
    code.jcc(CC_NE, "http_length_next");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("http_length_name");

    code.label("http_length_name_ok");
    // Skip spaces and tabs, then read decimal digits.
    code.load(RAX, -40);
    code.inc(RAX);
    code.store(-48, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-56, RAX);
    code.label("http_length_skip");
    code.load(RAX, -48);
    code.load(R10, -32);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_GE, "http_length_done");
    code.load(R10, -8);
    code.load(R11, -48);
    code.load_byte_index(R8, R10, R11);
    code.cmp_imm32(R8, 32);
    code.jcc(CC_E, "http_length_skip_one");
    code.cmp_imm32(R8, 9);
    code.jcc(CC_NE, "http_length_digits");
    code.label("http_length_skip_one");
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("http_length_skip");

    code.label("http_length_digits");
    code.cmp_imm32(R8, 48);
    code.jcc(CC_L, "http_length_done");
    code.cmp_imm32(R8, 57);
    code.jcc(CC_G, "http_length_done");
    code.load(RAX, -56);
    code.mov_imm32(R10, 10);
    code.imul_rr(RAX, R10);
    code.sub_imm32(R8, 48);
    code.add_rr(RAX, R8);
    code.store(-56, RAX);
    code.load(RAX, -48);
    code.inc(RAX);
    code.store(-48, RAX);
    code.jmp("http_length_skip");

    code.label("http_length_done");
    code.load(RAX, -56);
    code.leave();
    code.ret();
    code.label("http_length_none");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();
}

/// `rt_http_request(connection, buffer, capacity)` -> the six-word record.
fn emit_request(code: &mut Code, crlf2: u32, crlf: u32, space: u32, question: u32, empty: u32) {
    code.label("rt_http_request");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 connection, -16 buffer, -24 capacity, -32 total read, -40 head length,
    // -48 first space, -56 second space, -64 method, -72 path, -80 query,
    // -88 body, -96 headers, -104 content length, -112 record,
    // -120 body bytes held, -128 target length, -136 target pointer,
    // -144 question mark index.
    code.sub_rsp(0xa0);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.xor_rr(RAX, RAX);
    code.store(-32, RAX);
    code.mov_imm32(RAX, -1);
    code.store(-40, RAX);

    // Read until the blank line that ends the head arrives.
    code.label("http_req_read");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(R10, -32);
    code.add_rr(RSI, R10);
    code.load(RDX, -24);
    code.sub_rr(RDX, R10);
    code.call("rt_net_recv");
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "http_req_bad");
    code.load(R10, -32);
    code.add_rr(R10, RAX);
    code.store(-32, R10);
    code.load(RDI, -16);
    code.load(RSI, -32);
    code.mov_data_address(RDX, crlf2);
    code.mov_imm32(RCX, 4);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "http_req_head");
    // A full buffer with no blank line is a request this parser cannot read.
    code.load(R10, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "http_req_bad");
    code.jmp("http_req_read");

    code.label("http_req_head");
    code.add_imm32(RAX, 4);
    code.store(-40, RAX);

    // The request line: `<METHOD> <target> <version>`.
    code.load(RDI, -16);
    code.load(RSI, -40);
    code.mov_data_address(RDX, space);
    code.mov_imm32(RCX, 1);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_req_bad");
    code.store(-48, RAX);
    code.load(RDI, -16);
    code.load(R10, -48);
    code.add_rr(RDI, R10);
    code.inc(RDI);
    code.load(RSI, -40);
    code.load(R10, -48);
    code.sub_rr(RSI, R10);
    code.dec(RSI);
    code.mov_data_address(RDX, space);
    code.mov_imm32(RCX, 1);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_req_bad");
    code.load(R10, -48);
    code.inc(R10);
    code.add_rr(RAX, R10);
    code.store(-56, RAX);

    // A method is uppercase ASCII and a target starts with `/`.
    code.load(R10, -48);
    code.cmp_imm32(R10, 0);
    code.jcc(CC_LE, "http_req_bad");
    code.load(RDI, -16);
    code.xor_rr(RAX, RAX);
    code.store(-144, RAX);
    code.label("http_req_method_check");
    code.load(RAX, -144);
    code.load(R10, -48);
    code.cmp_rr(RAX, R10);
    code.jcc(CC_GE, "http_req_method_ok");
    code.load(RDX, -16);
    code.load(R11, -144);
    code.load_byte_index(R8, RDX, R11);
    code.cmp_imm32(R8, 65);
    code.jcc(CC_L, "http_req_bad");
    code.cmp_imm32(R8, 90);
    code.jcc(CC_G, "http_req_bad");
    code.load(RAX, -144);
    code.inc(RAX);
    code.store(-144, RAX);
    code.jmp("http_req_method_check");
    code.label("http_req_method_ok");
    code.load(RDI, -16);
    code.load(R10, -48);
    code.add_rr(RDI, R10);
    code.inc(RDI);
    code.xor_rr(R11, R11);
    code.load_byte_index(R8, RDI, R11);
    code.cmp_imm32(R8, 47);
    code.jcc(CC_NE, "http_req_bad");
    code.load(RDI, -16);
    code.load(RSI, -48);
    code.call("rt_http_slice");
    code.store(-64, RAX);

    // The target, split at the first `?`.
    code.load(RDI, -16);
    code.load(R10, -48);
    code.add_rr(RDI, R10);
    code.inc(RDI);
    code.store(-136, RDI);
    code.load(RSI, -56);
    code.load(R10, -48);
    code.sub_rr(RSI, R10);
    code.dec(RSI);
    code.store(-128, RSI);
    code.mov_data_address(RDX, question);
    code.mov_imm32(RCX, 1);
    code.call("rt_http_find");
    code.store(-144, RAX);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_req_no_query");
    code.load(RDI, -136);
    code.load(RSI, -144);
    code.call("rt_http_slice");
    code.store(-72, RAX);
    code.load(RDI, -136);
    code.load(R10, -144);
    code.add_rr(RDI, R10);
    code.inc(RDI);
    code.load(RSI, -128);
    code.load(R10, -144);
    code.sub_rr(RSI, R10);
    code.dec(RSI);
    code.call("rt_http_slice");
    code.store(-80, RAX);
    code.jmp("http_req_headers");
    code.label("http_req_no_query");
    code.load(RDI, -136);
    code.load(RSI, -128);
    code.call("rt_http_slice");
    code.store(-72, RAX);
    code.mov_data_address(RAX, empty);
    code.store(-80, RAX);

    // The header block: from the line after the request line up to the blank
    // line that ends the head (`head_len - 4` is where that blank line's first
    // CRLF starts).
    code.label("http_req_headers");
    code.load(RDI, -16);
    code.load(R10, -56);
    code.add_rr(RDI, R10);
    code.inc(RDI);
    code.load(RSI, -40);
    code.load(R10, -56);
    code.sub_rr(RSI, R10);
    code.dec(RSI);
    code.mov_data_address(RDX, crlf);
    code.mov_imm32(RCX, 2);
    code.call("rt_http_find");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_E, "http_req_bad");
    code.load(R10, -56);
    code.add_rr(RAX, R10);
    code.add_imm32(RAX, 3);
    code.store(-136, RAX);
    // No header lines at all: the blank line starts where the first header
    // would have, so the block is empty rather than that blank line.
    code.load(R10, -40);
    code.sub_imm32(R10, 4);
    code.load(R11, -136);
    code.cmp_rr(R11, R10);
    code.jcc(CC_E, "http_req_no_headers");
    // `head_len - 2` is the end of the last header line's CRLF, which the
    // normaliser turns into the trailing `\n` the request object carries.
    code.load(RSI, -40);
    code.sub_imm32(RSI, 2);
    code.load(R10, -136);
    code.sub_rr(RSI, R10);
    code.jmp("http_req_headers_len");
    code.label("http_req_no_headers");
    code.xor_rr(RSI, RSI);
    code.label("http_req_headers_len");
    code.load(RDI, -16);
    code.load(R10, -136);
    code.add_rr(RDI, R10);
    code.call("rt_http_headers");
    code.store(-96, RAX);

    // `Content-Length`, read off the normalised block.
    code.mov_rr(R10, RAX);
    code.load_ptr(RSI, R10);
    code.mov_rr(RDI, R10);
    code.add_imm32(RDI, 8);
    code.call("rt_http_length");
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "http_req_length_ok");
    code.xor_rr(RAX, RAX);
    code.label("http_req_length_ok");
    code.store(-104, RAX);

    // A body larger than the room left for it cannot be read: 413.
    code.load(R10, -104);
    code.load(R11, -24);
    code.load(RDX, -40);
    code.sub_rr(R11, RDX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_G, "http_req_large");

    // Read the rest of the body, if any is still on the socket.
    code.load(R10, -32);
    code.load(R11, -40);
    code.sub_rr(R10, R11);
    code.store(-120, R10);
    code.label("http_req_body");
    code.load(R10, -120);
    code.load(R11, -104);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "http_req_body_done");
    code.load(R10, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "http_req_bad");
    code.load(RDI, -8);
    code.load(RSI, -16);
    code.load(R10, -32);
    code.add_rr(RSI, R10);
    code.load(RDX, -24);
    code.sub_rr(RDX, R10);
    code.call("rt_net_recv");
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "http_req_bad");
    code.load(R10, -32);
    code.add_rr(R10, RAX);
    code.store(-32, R10);
    code.load(R10, -120);
    code.add_rr(R10, RAX);
    code.store(-120, R10);
    code.jmp("http_req_body");
    code.label("http_req_body_done");
    code.load(RDI, -16);
    code.load(R10, -40);
    code.add_rr(RDI, R10);
    code.load(RSI, -104);
    code.call("rt_http_slice");
    code.store(-88, RAX);

    // The record: five descriptors, then the status word (0 here).
    code.mov_imm32(RDI, RECORD_SIZE as i32);
    code.call("rt_alloc");
    code.store(-112, RAX);
    code.mov_rr(R10, RAX);
    code.load(RAX, -64);
    code.store_ptr_disp32(R10, 0, RAX);
    code.load(RAX, -72);
    code.store_ptr_disp32(R10, 8, RAX);
    code.load(RAX, -80);
    code.store_ptr_disp32(R10, 16, RAX);
    code.load(RAX, -88);
    code.store_ptr_disp32(R10, 24, RAX);
    code.load(RAX, -96);
    code.store_ptr_disp32(R10, 32, RAX);
    code.xor_rr(RAX, RAX);
    code.store_ptr_disp32(R10, RECORD_STATUS, RAX);
    code.mov_rr(RAX, R10);
    code.leave();
    code.ret();

    // A request the parser would not accept: the record carries only a status.
    code.label("http_req_bad");
    code.mov_imm32(R10, 400);
    code.jmp("http_req_status_record");
    code.label("http_req_large");
    code.mov_imm32(R10, 413);
    code.label("http_req_status_record");
    code.store(-144, R10);
    code.mov_imm32(RDI, RECORD_SIZE as i32);
    code.call("rt_alloc");
    code.store(-112, RAX);
    code.mov_rr(R11, RAX);
    code.xor_rr(RAX, RAX);
    code.store_ptr_disp32(R11, 0, RAX);
    code.store_ptr_disp32(R11, 8, RAX);
    code.store_ptr_disp32(R11, 16, RAX);
    code.store_ptr_disp32(R11, 24, RAX);
    code.store_ptr_disp32(R11, 32, RAX);
    code.load(RAX, -144);
    code.store_ptr_disp32(R11, RECORD_STATUS, RAX);
    code.mov_rr(RAX, R11);
    code.leave();
    code.ret();
}

// ---------------------------------------------------------------------------
// The check
// ---------------------------------------------------------------------------

/// The parser is not reachable from the language yet, so the check builds its
/// own program: listen, accept one connection, parse the request, print what it
/// found and exit. Each case sends a real request over TCP and compares the
/// printed lines -- so the request line, the query split, the header block, the
/// `Content-Length` body and both failure statuses are proven on the wire.
#[cfg(test)]
mod request_check {
    use super::*;
    use crate::backend::x86_64::encode::CC_NE;
    use crate::backend::x86_64::Image;
    use crate::runtime::Target;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    fn free_port() -> u16 {
        let probe = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
        let port = probe.local_addr().expect("the port").port();
        drop(probe);
        port
    }

    fn executable_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "akk-http-{}-{}{}",
            tag,
            std::process::id(),
            std::env::consts::EXE_SUFFIX
        ))
    }

    /// Build a program that parses one request and prints its parts, one per
    /// line, with the header block between `<` and `>`.
    fn build(path: &PathBuf, port: u16, capacity: u32) {
        let target = Target::host().expect("a host target");
        let mut code = Code::new();
        let mut data = Data::default();
        let mut imports = Vec::new();
        let platform = crate::runtime::print::declare_imports(&mut data, &mut imports, target);
        let api = crate::runtime::net::declare_imports(&mut data, &mut imports, target);
        // The parser allocates its strings and its record, so the heap comes
        // along, laid out the way `compile` lays it out.
        let arena = data.reserve_arena(crate::backend::x86_64::ARENA_SIZE as usize);
        let heap = crate::runtime::heap::Heap {
            cur: data.reserve_slot(),
            end: data.reserve_slot(),
            chunk: data.blob(&(crate::backend::x86_64::ARENA_SIZE as u64).to_le_bytes()),
            lists: data.reserve_slots(crate::runtime::heap::FREE_LISTS),
            arena,
            arena_size: crate::backend::x86_64::ARENA_SIZE,
        };
        let buffer = data.reserve_arena(capacity as usize);
        let open = data.intern("<");
        let close = data.intern(">");

        code.push(RBP);
        code.mov_rbp_rsp();
        code.sub_rsp(0x60);
        code.mov_imm32(RDI, port as i32);
        code.call("rt_net_listen");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "http_check_listen_failed");
        code.store(-8, RAX);
        code.mov_rr(RDI, RAX);
        code.call("rt_net_accept");
        code.cmp_imm32(RAX, -1);
        code.jcc(CC_E, "http_check_accept_failed");
        code.store(-16, RAX);
        code.mov_rr(RDI, RAX);
        code.mov_data_address(RSI, buffer);
        code.mov_imm32(RDX, capacity as i32);
        code.call("rt_http_request");
        code.store(-24, RAX);

        // A failed parse carries a status and no strings.
        code.load(R10, -24);
        code.load_ptr_disp32(RAX, R10, RECORD_STATUS);
        code.test_rr(RAX, RAX);
        code.jcc(CC_NE, "http_check_status");

        print_record_word(&mut code, 0);
        code.call("rt_write_newline");
        print_record_word(&mut code, 8);
        code.call("rt_write_newline");
        print_record_word(&mut code, 16);
        code.call("rt_write_newline");
        print_record_word(&mut code, 24);
        code.call("rt_write_newline");
        code.mov_data_address(RAX, open + 8);
        code.mov_imm32(RCX, 1);
        code.call("rt_write");
        print_record_word(&mut code, 32);
        code.mov_data_address(RAX, close + 8);
        code.mov_imm32(RCX, 1);
        code.call("rt_write");
        code.call("rt_write_newline");

        code.label("http_check_status");
        code.load(R10, -24);
        code.load_ptr_disp32(RAX, R10, RECORD_STATUS);
        code.call("rt_print_int");
        code.mov_imm32_zero(RAX, 0);
        code.call("rt_exit");
        code.label("http_check_listen_failed");
        code.mov_imm32_zero(RAX, 2);
        code.call("rt_exit");
        code.label("http_check_accept_failed");
        code.mov_imm32_zero(RAX, 3);
        code.call("rt_exit");

        crate::runtime::print::emit_write_and_exit(&mut code, &platform);
        crate::runtime::print::emit_int(&mut code, &mut data);
        crate::runtime::print::emit_str(&mut code, &mut data);
        crate::runtime::heap::emit(&mut code, &mut data, target, &platform, heap);
        crate::runtime::net::emit(&mut code, &mut data, target, api);
        emit(&mut code, &mut data);
        let (text, data_fixups) = code.finish().expect("the parser assembles");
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

    fn print_record_word(code: &mut Code, offset: i32) {
        code.load(R10, -24);
        code.load_ptr_disp32(RAX, R10, offset);
        code.call("rt_write_str");
    }

    /// Send `request` to a fresh build and return what it printed.
    fn run_case(tag: &str, capacity: u32, request: &[u8]) -> String {
        let port = free_port();
        let path = executable_path(tag);
        build(&path, port, capacity);
        let child = Command::new(&path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the built program starts");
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
                    "{}: the program never accepted (exit {:?}, stderr {:?})",
                    tag,
                    output.status.code(),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        };
        stream.write_all(request).expect("the request reaches it");
        stream.flush().expect("the request is flushed");
        let mut ignored = Vec::new();
        let _ = stream.read_to_end(&mut ignored);
        drop(stream);
        let output = child.wait_with_output().expect("the program finishes");
        let _ = std::fs::remove_file(&path);
        assert!(
            output.status.success(),
            "{}: the program failed (exit {:?}, stderr {:?})",
            tag,
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
    }

    #[test]
    fn the_parser_reads_a_get_with_a_query_and_a_header() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case(
            "get",
            256,
            b"GET /a/b?x=1&y=2 HTTP/1.1\r\nHost: example\r\n\r\n",
        );
        assert_eq!(printed, "GET\n/a/b\nx=1&y=2\n\n<Host: example\n>\n0\n");
    }

    #[test]
    fn the_parser_reads_a_body_by_content_length() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case(
            "post",
            256,
            b"POST /echo HTTP/1.1\r\nHost: h\r\ncontent-LENGTH: 5\r\n\r\nhello",
        );
        assert_eq!(
            printed,
            "POST\n/echo\n\nhello\n<Host: h\ncontent-LENGTH: 5\n>\n0\n"
        );
    }

    #[test]
    fn the_parser_answers_400_for_a_request_line_it_cannot_read() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case("bad", 256, b"NONSENSE\r\n\r\n");
        assert_eq!(printed, "400\n");
    }

    #[test]
    fn the_parser_answers_413_when_the_body_is_larger_than_the_buffer() {
        if Target::host().is_none() {
            return;
        }
        let printed = run_case(
            "large",
            64,
            b"POST /x HTTP/1.1\r\nContent-Length: 400\r\n\r\n",
        );
        assert_eq!(printed, "413\n");
    }
}
