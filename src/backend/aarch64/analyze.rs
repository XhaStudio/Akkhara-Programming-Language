//! Analysis stub for aarch64: value kinds for the slice, or `E177`.
//!
//! Not implemented yet, so every program is refused through the same `E177`
//! path the x86-64 analyzer uses.

use super::unsupported;
use crate::ir::mir::MirProgram;

/// Work out the kind of every value, or refuse the program.
pub(crate) fn analyze(_program: &MirProgram) -> Result<(), String> {
    Err(unsupported("the aarch64 target"))
}
