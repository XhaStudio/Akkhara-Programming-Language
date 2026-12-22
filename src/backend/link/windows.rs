//! Writing a Windows executable: a PE image needs no permission change, the
//! `.exe` suffix is what makes it runnable.

use super::Linker;
use std::path::Path;

/// The Windows linker.
pub(crate) struct WindowsLinker;

impl Linker for WindowsLinker {
    fn write(&self, out: &Path, bytes: &[u8]) -> Result<(), String> {
        write_file(out, bytes)
    }
}

fn write_file(out: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(out, bytes)
        .map_err(|error| format!("E168 \"{}\" ကို ရေး၍မရပါ - {}", out.display(), error))
}
