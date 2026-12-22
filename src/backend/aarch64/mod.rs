//! Skeleton for the aarch64 (64-bit ARM) target.
//!
//! This target is registered in [`super::backends`] so the target factory and
//! the target triple are in place, but it is not runnable yet. Every program
//! is refused with the same `E177` path the x86-64 backend uses, before any
//! instruction is selected or any byte is written.
//!
//! The stages are stubbed as separate modules, in the shape the x86-64
//! backend already has:
//!
//! - [`analyze`] -- work out the value kinds for the slice, or refuse `E177`.
//! - [`sel`] -- instruction selection: MIR to aarch64 instructions.
//! - [`encode`] -- encoding: aarch64 instructions to raw bytes.

mod analyze;
mod encode;
mod sel;

pub(crate) use sel::compile;

use crate::runtime::TargetTriple;

/// The target triple this backend selects code generation for.
pub(crate) fn triple() -> TargetTriple {
    TargetTriple {
        arch: "aarch64",
        vendor: "unknown",
        os: "linux",
        abi: "gnu",
    }
}

/// Refuse a construct by name, through the shared `E177` path.
pub(crate) fn unsupported(what: &str) -> String {
    crate::shared::errors::native_unsupported(what)
}
