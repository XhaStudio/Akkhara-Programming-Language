//! Register allocation for x86-64.
//!
//! The current strategy is fixed registers: selection names the physical
//! register of every operand, so allocation does not rewrite the stream. The
//! calling-convention registers live here, so a later strategy can change
//! them in one place.

use super::inst::{Code, R8, RAX, RCX, RDI, RDX, R9, RSI};
use super::MAX_ARGS;

/// The registers arguments travel in, in order.
pub(crate) const ARGS: [u8; MAX_ARGS] = [RDI, RSI, RDX, RCX, R8, R9];

/// The register that carries a function's result.
pub(crate) const RESULT: u8 = RAX;

/// The register allocator. With fixed registers it only answers which
/// register the calling convention uses.
pub(crate) struct RegAlloc;

impl RegAlloc {
    pub(crate) fn new() -> RegAlloc {
        RegAlloc
    }

    /// How many arguments travel in registers. The rest travel on the stack.
    pub(crate) fn argument_count(&self) -> usize {
        MAX_ARGS
    }

    /// The register that carries argument `position` into a function.
    pub(crate) fn argument(&self, position: usize) -> u8 {
        ARGS[position]
    }

    /// The register that carries a function's result.
    pub(crate) fn result(&self) -> u8 {
        RESULT
    }

    /// Allocate registers for a selected instruction stream.
    ///
    /// Fixed registers are already written by selection, so the stream passes
    /// through unchanged.
    pub(crate) fn run(&self, code: Code) -> Code {
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_travel_in_the_documented_registers() {
        let alloc = RegAlloc::new();
        assert_eq!(alloc.argument(0), RDI);
        assert_eq!(alloc.argument(1), RSI);
        assert_eq!(alloc.argument(2), RDX);
        assert_eq!(alloc.argument(3), RCX);
        assert_eq!(alloc.argument(4), R8);
        assert_eq!(alloc.argument(5), R9);
    }

    #[test]
    fn the_result_travels_in_rax() {
        assert_eq!(RegAlloc::new().result(), RAX);
    }

    #[test]
    fn fixed_allocation_keeps_the_instruction_stream() {
        let mut selected = Code::new();
        selected.mov_imm64(RAX, 7);
        let mut expected = Code::new();
        expected.mov_imm64(RAX, 7);
        let (before, _) = expected.finish().expect("labels");
        let allocated = RegAlloc::new().run(selected);
        let (after, _) = allocated.finish().expect("labels");
        assert_eq!(before, after);
    }
}
