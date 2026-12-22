//! Instruction selection stub for aarch64: MIR to aarch64 instructions.
//!
//! Not implemented yet. Selection begins with [`super::analyze::analyze`], so
//! a program is refused with `E177` before any instruction is selected.

use super::analyze::analyze;
use crate::ir::mir::MirProgram;

/// Compile a whole MIR program into an aarch64 image.
pub(crate) fn compile(program: &MirProgram) -> Result<(), String> {
    analyze(program)
}
