//! Putting the finished image on disk.
//!
//! There is no external linker in this pipeline -- the object writer already
//! produced a complete file -- so "linking" is writing the bytes and, on
//! Linux, marking the file executable. `Linker` is the common interface; the
//! backend and the runtime test helpers pick one for a target.

pub(crate) mod linux;
pub(crate) mod windows;

use std::path::Path;

use crate::runtime::Target;
use linux::LinuxLinker;
use windows::WindowsLinker;

/// Writes finished executable bytes to disk.
pub(crate) trait Linker {
    /// Write `bytes` to `out`, making the file executable where the platform
    /// needs it.
    fn write(&self, out: &Path, bytes: &[u8]) -> Result<(), String>;
}

/// The linker for `target`.
pub(crate) fn linker(target: Target) -> Box<dyn Linker> {
    match target {
        Target::LinuxX86_64 => Box::new(LinuxLinker),
        Target::WindowsX86_64 => Box::new(WindowsLinker),
        // macOS is a Unix: writing the bytes and setting the executable bit is
        // the same file operation.
        Target::MacX86_64 => Box::new(LinuxLinker),
    }
}

/// Write `bytes` to `out` for the host platform.
pub(crate) fn write(out: &Path, bytes: &[u8]) -> Result<(), String> {
    if cfg!(windows) {
        WindowsLinker.write(out, bytes)
    } else {
        LinuxLinker.write(out, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_target_writes_the_bytes_to_disk() {
        for (index, target) in [Target::LinuxX86_64, Target::WindowsX86_64, Target::MacX86_64]
            .into_iter()
            .enumerate()
        {
            let path = std::env::temp_dir().join(format!(
                "akk-link-test-{}-{}.bin",
                std::process::id(),
                index
            ));
            let bytes = [1u8, 2, 3, 4];
            linker(target).write(&path, &bytes).expect("write");
            assert_eq!(std::fs::read(&path).expect("read"), bytes);
            let _ = std::fs::remove_file(&path);
        }
    }
}
