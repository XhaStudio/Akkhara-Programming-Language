//! Types and text the front end, the middle end and the backend all share.
//!
//! A symbol belongs to the program, and the wording of an error is part of the
//! compiler's contract, so both live here rather than in one engine's module.

pub(crate) mod errors;
pub(crate) mod sym;

/// The marker that starts a `{အတု <field>}` interpolation placeholder: the
/// one that reads a field off the object under construction. It lives here,
/// not in the interpreter, because the middle end lowers interpolation too.
pub(crate) const SELF_PREFIX: &str = "အတု ";
