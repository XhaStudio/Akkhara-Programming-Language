//! The native heap: a growable allocator with size classes, so a compiled
//! program is no longer bounded by the zeroed arena the image carries.
//!
//! A block is one header word followed by its payload:
//!
//! ```text
//!   +0   class    (4..=20, or [`DEDICATED`] for a block past the largest)
//!   +8   payload  (exactly what `rt_alloc` handed out, zeroed)
//! ```
//!
//! `rt_alloc(rdi = bytes)` returns the payload address in `rax`, or takes the
//! documented `E177` path and exits 1 when the system will not give the heap
//! any more memory. The size classes are powers of two from 16 bytes (class 4)
//! to 1 MiB (class 20); a freed block goes on its class's list and the next
//! request of that class reuses it, so a loop that grows and drops buffers
//! (a `join` builder, say) stops asking the system for memory.
//!
//! The first chunk is the zeroed arena the image already reserves, used lazily:
//! the first allocation makes it current and the heap only asks the operating
//! system (`mmap` on Linux, `VirtualAlloc` on Windows) once that is full. Each
//! new chunk doubles the previous step, capped at 64 MiB, and is at least as
//! large as the block that did not fit. Blocks past class 20 are dedicated:
//! exactly their own size, marked so `rt_free` leaves them alone -- they are
//! released when the process exits, not reused.
//!
//! `rt_free(rdi = payload)` ignores a null pointer. Nothing else in the runtime
//! frees: a value's strings and collections have value semantics, so a
//! descriptor may still be aliased by another binding and only the compiler
//! could prove otherwise. The builder's scratch block is the one buffer whose
//! lifetime is known, and `string.rs` frees exactly that.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data};
use crate::runtime::print::{call_import, Platform};
use crate::runtime::Target;

/// The smallest size class: 2^4 = 16-byte blocks, 8 bytes of payload.
pub(crate) const MIN_CLASS: u32 = 4;
/// The largest size class: 2^20 = 1 MiB blocks.
pub(crate) const MAX_CLASS: u32 = 20;
/// The header word of a block larger than any class.
const DEDICATED: i32 = 0xFFFF;
/// How many free lists `Heap::lists` points at.
pub(crate) const FREE_LISTS: usize = (MAX_CLASS - MIN_CLASS + 1) as usize;
/// The largest growth step, so one request cannot reserve a huge image.
const MAX_CHUNK: u32 = 64 * 1024 * 1024;

/// What `rt_alloc` reports when the system refuses it memory.
const FAILED: &str = "E177 native runtime heap ကို တိုးချဲ့ရန် မမ်မိုရီ မရနိုင်ပါ။";

/// The heap's `.data` state: the bump pointer, the end of the current chunk,
/// the next chunk's size, the free lists and the image's first chunk.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Heap {
    /// The address of the next unused byte in the current chunk.
    pub(crate) cur: u32,
    /// The address just past the current chunk.
    pub(crate) end: u32,
    /// The size of the next chunk to ask the system for.
    pub(crate) chunk: u32,
    /// The base of [`FREE_LISTS`] contiguous slots, one head each.
    pub(crate) lists: u32,
    /// The zeroed first chunk, in the image's writable data.
    pub(crate) arena: u32,
    /// Its length in bytes.
    pub(crate) arena_size: u32,
}

/// Emit the allocator: `rt_heap_chunk`, `rt_heap_take`, `rt_alloc` and
/// `rt_free`. The rest of the runtime reaches the heap only through `rt_alloc`
/// and `rt_free`, so this is the whole interface.
pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    target: Target,
    platform: &Platform,
    heap: Heap,
) {
    let newline = data.intern("\n");
    let failed = data.intern(FAILED);
    emit_chunk(code, target, platform, heap, failed, newline);
    emit_take(code, heap);
    emit_alloc(code, heap, failed, newline);
    emit_free(code, heap);
}

/// `rt_heap_chunk`: `rdi` is the smallest chunk that would help; a fresh chunk
/// comes back in `rax` with its end in `rdx`. The size is the larger of the
/// request and the doubling growth step, rounded up to a page.
fn emit_chunk(
    code: &mut Code,
    target: Target,
    platform: &Platform,
    heap: Heap,
    failed: u32,
    newline: u32,
) {
    code.label("rt_heap_chunk");
    code.push(RBP);
    code.mov_rbp_rsp();
    // Five slots, and the low 32 bytes stay free as the shadow space a Windows
    // import needs, so `rsp` is aligned at every call.
    code.sub_rsp(96);
    code.store(-8, RDI);
    // A chunk never shrinks: every new one is twice the last step until the
    // cap, so a program that keeps allocating makes a small number of calls.
    code.mov_data_address(RCX, heap.chunk);
    code.load_ptr(RAX, RCX);
    code.store(-16, RAX);
    code.load(RDX, -8);
    code.cmp_rr(RDX, RAX);
    code.jcc(CC_BE, "chunk_step_is_enough");
    code.mov_rr(RAX, RDX);
    code.label("chunk_step_is_enough");
    // A page is the granularity both systems hand out; rounding up keeps the
    // accounting simple and never gives a block less room than it asked for.
    code.add_imm32(RAX, 4095);
    code.and_imm32(RAX, -4096);
    code.store(-24, RAX);
    code.load(RCX, -16);
    code.shl_imm(RCX, 1);
    code.mov_imm32(R8, MAX_CHUNK as i32);
    code.cmp_rr(RCX, R8);
    code.jcc(CC_BE, "chunk_next_step_ok");
    code.mov_rr(RCX, R8);
    code.label("chunk_next_step_ok");
    code.mov_data_address(R8, heap.chunk);
    code.store_ptr(R8, RCX);

    match target {
        Target::LinuxX86_64 | Target::MacX86_64 => {
            // `mmap(NULL, size, PROT_READ|PROT_WRITE, private|anon, -1, 0)`.
            // Linux: syscall 9, flags 0x22, an errno is `-4095..=-1`.
            // Darwin: syscall 197, flags 0x1002, an error sets the carry flag.
            code.mov_imm32_zero(RDI, 0);
            code.load(RSI, -24);
            code.mov_imm32_zero(RDX, 3);
            code.mov_imm32(R10, if target == Target::MacX86_64 { 0x1002 } else { 0x22 });
            code.mov_imm32(R8, -1);
            code.mov_imm32_zero(R9, 0);
            match target {
                Target::MacX86_64 => {
                    code.mov_imm64(RAX, 0x200_00C5);
                    code.syscall();
                    code.jcc(CC_B, "heap_chunk_failed");
                }
                _ => {
                    code.mov_imm32_zero(RAX, 9);
                    code.syscall();
                    code.cmp_imm32(RAX, -4096);
                    code.jcc(CC_AE, "heap_chunk_failed");
                }
            }
        }
        Target::WindowsX86_64 => match platform.virtual_alloc {
            // `VirtualAlloc(NULL, size, MEM_COMMIT|MEM_RESERVE,
            // PAGE_READWRITE)`; a zero answer is the failure.
            Some(slot) => {
                code.mov_imm32_zero(RCX, 0);
                code.load(RDX, -24);
                code.mov_imm32(R8, 0x3000);
                code.mov_imm32(R9, 4);
                call_import(code, slot);
                code.test_rr(RAX, RAX);
                code.jcc(CC_E, "heap_chunk_failed");
            }
            None => code.jmp("heap_chunk_failed"),
        },
    }

    code.load(RCX, -24);
    code.mov_rr(RDX, RAX);
    code.add_rr(RDX, RCX);
    code.leave();
    code.ret();

    code.label("heap_chunk_failed");
    fail(code, failed, newline);
}

/// `rt_heap_take`: `rdi` bytes from the bump chunk, in `rax`. The first call
/// makes the image's arena current; once a chunk is full the next one comes
/// from `rt_heap_chunk`. The bytes are not zeroed here -- `rt_alloc` does that
/// for the payload, and a freshly mapped chunk is zero already.
fn emit_take(code: &mut Code, heap: Heap) {
    code.label("rt_heap_take");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.store(-8, RDI);
    // Lazy start: `cur` is zero until the first block is wanted.
    code.mov_data_address(RCX, heap.cur);
    code.mov_data_address(R8, heap.end);
    code.load_ptr(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "take_have_chunk");
    code.mov_data_address(RAX, heap.arena);
    code.store_ptr(RCX, RAX);
    code.mov_rr(RDX, RAX);
    code.add_imm32(RDX, heap.arena_size as i32);
    code.store_ptr(R8, RDX);
    code.label("take_have_chunk");
    code.load(RDX, -8);
    code.load_ptr(RAX, RCX);
    code.mov_rr(R9, RAX);
    code.add_rr(R9, RDX);
    code.store(-16, R9);
    code.load_ptr(R10, R8);
    code.cmp_rr(R9, R10);
    code.jcc(CC_BE, "take_fits");
    // Full: a fresh chunk, at least as large as the block that did not fit.
    code.mov_rr(RDI, RDX);
    code.call("rt_heap_chunk");
    code.mov_data_address(RCX, heap.cur);
    code.mov_data_address(R8, heap.end);
    code.store_ptr(RCX, RAX);
    code.store_ptr(R8, RDX);
    code.mov_rr(R9, RAX);
    code.load(RDX, -8);
    code.add_rr(R9, RDX);
    code.store(-16, R9);
    code.label("take_fits");
    code.load_ptr(RAX, RCX);
    code.load(R9, -16);
    code.store_ptr(RCX, R9);
    code.leave();
    code.ret();
}

/// `rt_alloc`: `rdi` bytes, at least eight-byte aligned and zeroed, in `rax`.
/// A class with a free block reuses it; otherwise the block is carved from the
/// bump chunk. A request past class 20 gets a dedicated block of its own size.
fn emit_alloc(code: &mut Code, heap: Heap, failed: u32, newline: u32) {
    code.label("rt_alloc");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 size, -16 size + header, -24 block size, -32 class, -40 the class's
    // free-list slot, -48 the block.
    code.sub_rsp(64);
    code.store(-8, RDI);
    // A request whose size arithmetic could wrap is refused the same honest
    // way an out-of-memory is, instead of handing back a short block.
    code.mov_imm64(RCX, 1 << 40);
    code.load(RDX, -8);
    code.cmp_rr(RDX, RCX);
    code.jcc(CC_A, "alloc_failed");
    code.add_imm8(RDX, 8);
    code.store(-16, RDX);
    // The smallest class whose block holds the header and the payload.
    code.mov_imm32_zero(RCX, 16);
    code.mov_imm32_zero(R8, MIN_CLASS);
    code.label("alloc_class_loop");
    code.cmp_rr(RCX, RDX);
    code.jcc(CC_AE, "alloc_class_found");
    code.mov_imm32_zero(R9, MAX_CLASS);
    code.cmp_rr(R8, R9);
    code.jcc(CC_AE, "alloc_dedicated");
    code.shl_imm(RCX, 1);
    code.inc(R8);
    code.jmp("alloc_class_loop");

    code.label("alloc_class_found");
    code.store(-24, RCX);
    code.store(-32, R8);
    // The list lives at `lists + (class - MIN_CLASS) * 8`.
    code.mov_data_address(RCX, heap.lists);
    code.load(R8, -32);
    code.sub_imm8(R8, MIN_CLASS as i8);
    code.shl_imm(R8, 3);
    code.add_rr(RCX, R8);
    code.store(-40, RCX);
    code.load_ptr(RDX, RCX);
    code.test_rr(RDX, RDX);
    code.jcc(CC_NE, "alloc_reuse");
    code.load(RDI, -24);
    code.call("rt_heap_take");
    code.store(-48, RAX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 0, RCX);
    code.jmp("alloc_zero");

    code.label("alloc_reuse");
    // The head's payload holds the next free block of that class.
    code.store(-48, RDX);
    code.load_ptr_disp32(RAX, RDX, 8);
    code.load(RCX, -40);
    code.store_ptr(RCX, RAX);
    code.jmp("alloc_zero");

    code.label("alloc_dedicated");
    // Past the last class: the block is exactly its own size, rounded to a
    // word, and `rt_free` will not take it back.
    code.load(RAX, -16);
    code.add_imm8(RAX, 7);
    code.and_imm32(RAX, -8);
    code.store(-24, RAX);
    code.mov_rr(RDI, RAX);
    code.call("rt_heap_take");
    code.store(-48, RAX);
    code.mov_imm32(RCX, DEDICATED);
    code.store_ptr_disp32(RAX, 0, RCX);

    code.label("alloc_zero");
    // The fixed arena used to arrive zeroed; a reused block must not leak the
    // bytes the last owner left in it.
    code.load(RAX, -48);
    code.mov_rr(RDI, RAX);
    code.add_imm8(RDI, 8);
    code.load(RCX, -24);
    code.sub_imm8(RCX, 8);
    code.xor_rr(RAX, RAX);
    code.rep_stosb();
    code.load(RAX, -48);
    code.add_imm8(RAX, 8);
    code.leave();
    code.ret();

    code.label("alloc_failed");
    fail(code, failed, newline);
}

/// `rt_free`: `rdi` is a payload address from `rt_alloc`, or zero. A classed
/// block goes back on its free list, ready for the next request of that size.
fn emit_free(code: &mut Code, heap: Heap) {
    code.label("rt_free");
    code.test_rr(RDI, RDI);
    code.jcc(CC_E, "free_done");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.mov_rr(RAX, RDI);
    code.sub_imm8(RAX, 8);
    code.load_ptr(RCX, RAX);
    // A dedicated block has nowhere to go until the process exits, and a
    // header that is not a class is not ours to trust: both are left alone.
    code.mov_imm32(R8, DEDICATED);
    code.cmp_rr(RCX, R8);
    code.jcc(CC_E, "free_leave");
    code.cmp_imm32(RCX, MIN_CLASS as i32);
    code.jcc(CC_B, "free_leave");
    code.cmp_imm32(RCX, MAX_CLASS as i32);
    code.jcc(CC_A, "free_leave");
    code.mov_data_address(R8, heap.lists);
    code.sub_imm8(RCX, MIN_CLASS as i8);
    code.shl_imm(RCX, 3);
    code.add_rr(R8, RCX);
    code.load_ptr(RDX, R8);
    code.store_ptr_disp32(RAX, 8, RDX);
    code.store_ptr(R8, RAX);
    code.label("free_leave");
    code.leave();
    code.ret();
    code.label("free_done");
    code.ret();
}

/// The one failure path: `E177` on stderr, a newline, and exit 1.
fn fail(code: &mut Code, failed: u32, newline: u32) {
    code.mov_data_address(RAX, failed + 8);
    code.mov_imm32(RCX, FAILED.len() as i32);
    code.call("rt_write_err");
    code.mov_data_address(RAX, newline + 8);
    code.mov_imm32(RCX, 1);
    code.call("rt_write_err");
    code.mov_imm32_zero(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}
