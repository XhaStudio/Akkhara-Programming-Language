//! Executable image writers, one per platform container.
//!
//! `ObjectWriter` is the common interface: the backend and the runtime test
//! helpers ask `writer` for a target and call `write`. `elf`, `pe` and `macho`
//! each produce a complete runnable file for their platform.

pub(crate) mod elf;
pub(crate) mod macho;
pub(crate) mod pe;

use crate::backend::x86_64::Image;
use crate::runtime::Target;

/// Writes a finished machine image in one platform's file format.
pub(crate) trait ObjectWriter {
    /// Wrap `image` in this container's executable format.
    fn write(&self, image: &mut Image) -> Result<Vec<u8>, String>;
}

/// The object writer for `target`.
pub(crate) fn writer(target: Target) -> Box<dyn ObjectWriter> {
    match target {
        Target::LinuxX86_64 => Box::new(elf::Elf),
        Target::WindowsX86_64 => Box::new(pe::Pe),
        Target::MacX86_64 => Box::new(macho::Macho),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::x86_64::compile;

    fn image_for(target: Target) -> Image {
        let tokens = crate::frontend::lexer::lex("1 ကို ဖော်ပြပါ။").expect("lex");
        let stmts = crate::frontend::parser::parse(&tokens).expect("parse");
        let hir = crate::ir::lower::hir(&stmts);
        let program = crate::ir::lower::mir(&hir).expect("mir");
        compile(&program, target).expect("code")
    }

    #[test]
    fn each_target_routes_to_its_own_writer() {
        let mut linux = image_for(Target::LinuxX86_64);
        let file = writer(Target::LinuxX86_64)
            .write(&mut linux)
            .expect("elf");
        assert_eq!(&file[..4], b"\x7FELF");
        let mut windows = image_for(Target::WindowsX86_64);
        let file = writer(Target::WindowsX86_64)
            .write(&mut windows)
            .expect("pe");
        assert_eq!(&file[..2], b"MZ");
    }
}
