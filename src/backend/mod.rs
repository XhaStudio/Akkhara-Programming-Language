//! The native backend: MIR in, an executable file out.
//!
//! One target is implemented -- x86-64, for Linux (`elf`) and Windows (`pe`) --
//! and only a slice of the language: functions over `int`, `float`, `bool`
//! and string literals, with arithmetic, comparisons (strings included),
//! `print`, calls, `return`, the numeric builtins
//! `abs`/`min`/`max`/`floor`/`ceil`/`round`, and Step 3's first collection
//! slice: list/tuple/set/dict literals, indexing, `len` and collection
//! printing through the runtime value layer.
//! Everything else is refused with `E177` by
//! [`x86_64::analyze`] before a single byte is emitted, so an unsupported
//! program cannot become silently different code.
//!
//! No assembler or linker is used. The instructions are encoded by
//! `x86_64::encode`, `object` writes the file format, `link` puts the bytes on
//! disk and makes them executable, and `runtime` emits the `write`/`exit`/
//! `print` routines that are linked in.

pub(crate) mod app;
pub(crate) mod link;
pub(crate) mod object;
pub(crate) mod request_url;
pub(crate) mod routes;
pub(crate) mod x86_64;

use std::path::Path;

use crate::ir::mir::{MirInst, MirProgram};
use crate::runtime::Target;

pub(crate) use x86_64::Image;

/// What every target must provide.
pub(crate) trait Backend {
    /// Machine code and data for `program`.
    fn image(&self, program: &MirProgram) -> Result<Image, String>;

    /// The image wrapped in this platform's executable file format.
    fn executable(&self, image: &mut Image) -> Result<Vec<u8>, String>;
}

struct Native {
    target: Target,
}

impl Backend for Native {
    fn image(&self, program: &MirProgram) -> Result<Image, String> {
        x86_64::compile(program, self.target)
    }

    fn executable(&self, image: &mut Image) -> Result<Vec<u8>, String> {
        match self.target {
            Target::LinuxX86_64 => Ok(object::elf::write(image)),
            Target::WindowsX86_64 => object::pe::write(image),
        }
    }
}

/// The backend for the machine this compiler is running on, if one exists.
pub(crate) fn host() -> Result<Box<dyn Backend>, String> {
    match Target::host() {
        Some(target) => Ok(Box::new(Native { target })),
        None => Err(x86_64::unsupported(&format!(
            "this platform ({} on {})",
            std::env::consts::ARCH,
            std::env::consts::OS
        ))),
    }
}

/// `akk build <file>` for a program that imports script or package libraries:
/// they are compiled into the executable, so a call written
/// `Tools ၏ greet("Aung")` is a call to `greet` after the build.
///
/// The library's own top-level statements run at the start of the program, in
/// the order its import reaches it. That is where the interpreter runs them
/// only when the `use` line is reached and the bytecode VM runs them at the
/// first call, so a program that prints before its `use` line can see a
/// different order here; the difference is written down in `Step.md`.
pub(crate) fn build_source_with_libraries(
    source: &str,
    loader: &mut crate::project::library::LibraryLoader,
    out: &Path,
    optimize: bool,
) -> Result<(), String> {
    let tokens = crate::frontend::lexer::lex_source(source)?;
    let stmts = crate::frontend::parser::parse_source(&tokens, source)?;
    let units = crate::project::library::load_script_units(&stmts, loader)?;
    let pairs: Vec<(&str, &[crate::frontend::ast::Stmt])> = units
        .iter()
        .map(|unit| (unit.name.as_str(), unit.stmts.as_slice()))
        .collect();
    let hir = crate::ir::lower::hir_with_units(&stmts, &pairs);
    let mut program = lower_mir(hir)?;
    let names: std::collections::HashSet<String> =
        units.iter().map(|unit| unit.name.clone()).collect();
    resolve_script_calls(&mut program, &names);
    finish(program, out, optimize)
}

/// HIR -> MIR, with the middle end's refusal reported as the native backend's
/// own `E177` so the construct is still named.
fn lower_mir(hir: crate::ir::hir::HirProgram) -> Result<MirProgram, String> {
    match crate::ir::lower::mir(&hir) {
        Ok(program) => Ok(program),
        // The middle end will not model it (`E176`), so the native backend
        // cannot emit it either. `akk build` says that with the backend's own
        // code and quotes the reason, so the construct is still named.
        Err(reason) if reason.starts_with("E176") => {
            Err(crate::shared::errors::native_refusal(&reason))
        }
        Err(reason) => Err(reason),
    }
}

/// The tail every build shares: constant string work, the slice check, the
/// optimiser, then machine code written to `out`.
fn finish(mut program: MirProgram, out: &Path, optimize: bool) -> Result<(), String> {
    // Lower the string operations whose text is known at compile time. This
    // runs before the analyzer and in both optimiser modes: the native
    // runtime has no clustering tables, so `len(s)`, `s[i]` and `for ch in s`
    // are answered here or refused, never emitted as byte arithmetic.
    crate::opt::strings::run(&mut program);
    // Decide the slice before anything is optimised: folding is not allowed to
    // hide a construct the backend cannot emit (constant folding can turn a
    // refused expression into a value, but it is still outside the slice and
    // must be refused the same way with `--no-opt`).
    x86_64::analyze(&program)?;
    if optimize {
        crate::opt::optimize(&mut program);
    }
    let backend = host()?;
    let mut image = backend.image(&program)?;
    let bytes = backend.executable(&mut image)?;
    link::write(out, &bytes)
}

/// Write a call into a compiled-in script library as a call to the function
/// the library contributed to this program.
///
/// The library name a call is written with may be its alias, so the program's
/// own import list is what decides which library a name means -- the same
/// order `stdlib::resolve_library` uses for the built-in libraries.
fn resolve_script_calls(program: &mut MirProgram, script: &std::collections::HashSet<String>) {
    let libraries = program.libraries.clone();
    for function in &mut program.functions {
        for block in &mut function.blocks {
            for inst in &mut block.insts {
                let MirInst::LibCall {
                    dest,
                    lib,
                    func,
                    args,
                    ..
                } = inst
                else {
                    continue;
                };
                let canonical = libraries
                    .iter()
                    .find(|(library, alias)| {
                        let written = alias.as_deref().unwrap_or(library.as_str());
                        written == lib.as_str() || library == lib.as_str()
                    })
                    .map(|(library, _)| library.clone());
                if canonical.filter(|name| script.contains(name)).is_none() {
                    continue;
                }
                *inst = MirInst::Call {
                    dest: *dest,
                    name: func.clone(),
                    args: std::mem::take(args),
                };
            }
        }
    }
}
