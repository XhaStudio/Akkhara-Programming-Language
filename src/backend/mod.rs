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

pub(crate) mod aarch64;
pub(crate) mod app;
pub(crate) mod link;
pub(crate) mod object;
pub(crate) mod request_url;
pub(crate) mod routes;
pub(crate) mod x86_64;

use std::sync::atomic::{AtomicBool, Ordering};
pub static STACKTRACE: AtomicBool = AtomicBool::new(false);

use std::path::Path;

use crate::ir::mir::{MirInst, MirProgram};
use crate::opt::Pass;
use crate::runtime::{Target, TargetTriple};

pub(crate) use x86_64::Image;

/// What every target must provide.
pub(crate) trait Backend {
    /// Short name of this backend's instruction set.
    fn name(&self) -> &'static str;

    /// The target triple this backend selects code generation and object format for.
    fn triple(&self) -> TargetTriple;

    /// Machine code and data for `program`.
    fn image(&self, program: &MirProgram) -> Result<Image, String>;

    /// The image wrapped in this platform's executable file format.
    fn executable(&self, image: &mut Image) -> Result<Vec<u8>, String>;
}

struct Native {
    target: Target,
}

impl Backend for Native {
    fn name(&self) -> &'static str {
        "x86_64"
    }

    fn triple(&self) -> TargetTriple {
        self.target.triple()
    }

    fn image(&self, program: &MirProgram) -> Result<Image, String> {
        x86_64::compile(program, self.target)
    }

    fn executable(&self, image: &mut Image) -> Result<Vec<u8>, String> {
        object::writer(self.target).write(image)
    }
}

/// The aarch64 backend skeleton: registered, but every program is refused
/// with `E177` until its stages are implemented.
struct AArch64;

impl Backend for AArch64 {
    fn name(&self) -> &'static str {
        "aarch64"
    }

    fn triple(&self) -> TargetTriple {
        aarch64::triple()
    }

    fn image(&self, program: &MirProgram) -> Result<Image, String> {
        aarch64::compile(program)?;
        Err(aarch64::unsupported("the aarch64 target"))
    }

    fn executable(&self, _image: &mut Image) -> Result<Vec<u8>, String> {
        Err(aarch64::unsupported("the aarch64 target"))
    }
}

/// Every backend this compiler can select.
pub(crate) fn backends() -> Vec<Box<dyn Backend>> {
    vec![
        Box::new(Native {
            target: Target::LinuxX86_64,
        }),
        Box::new(Native {
            target: Target::WindowsX86_64,
        }),
        Box::new(Native {
            target: Target::MacX86_64,
        }),
        Box::new(AArch64),
    ]
}

/// The backend for the machine this compiler is running on, if one exists.
pub(crate) fn host() -> Result<Box<dyn Backend>, String> {
    if let Some(triple) = TargetTriple::host() {
        if let Some(backend) = backends().into_iter().find(|b| b.triple() == triple) {
            return Ok(backend);
        }
    }
    Err(x86_64::unsupported(&format!(
        "this platform ({} on {})",
        std::env::consts::ARCH,
        std::env::consts::OS
    )))
}

/// The backend for `triple`, as written with `--target`.
pub(crate) fn backend_for(triple: &str) -> Result<Box<dyn Backend>, String> {
    let listed = backends();
    let available: Vec<String> = listed
        .iter()
        .map(|backend| backend.triple().to_string())
        .collect();
    if let Some(backend) = listed
        .into_iter()
        .find(|backend| backend.triple().to_string() == triple)
    {
        return Ok(backend);
    }
    Err(x86_64::unsupported(&format!(
        "the target `{}` (available targets: {})",
        triple,
        available.join(", ")
    )))
}

/// `akk build <file>` for a program that imports script or package libraries:
/// they are compiled into the executable, so a call written
/// `Tools ၏ greet("Aung")` is a call to `greet` after the build.
///
/// The library's own top-level statements run at the start of the program, in
/// the order its import reaches it. The removed interpreter ran them only when
/// the `use` line was reached, so a program that prints before its `use` line
/// can see a different order here; the difference is written down in `Step.md`.
pub(crate) fn build_source_with_libraries(
    source: &str,
    loader: &mut crate::project::library::LibraryLoader,
    out: &Path,
    optimize: bool,
    target: Option<&str>,
) -> Result<(), String> {
    let tokens = crate::frontend::lexer::lex_source(source)?;
    let stmts = crate::frontend::parser::parse_source(&tokens, source)?;
    let mut units = crate::project::library::load_script_units(&stmts, loader)?;
    // Type safety (TS-2/TS-3): check annotated programs and monomorphize
    // generic functions per concrete call type before lowering. Untyped code
    // stays dynamic and is left alone.
    let (stmts, mut type_errors) = crate::types::check::check_and_monomorphize(&stmts);
    for unit in &mut units {
        let (mono, errors) = crate::types::check::check_and_monomorphize(&unit.stmts);
        unit.stmts = mono;
        type_errors.extend(errors);
    }
    if let Some(error) = type_errors.into_iter().next() {
        return Err(error);
    }
    let pairs: Vec<(&str, &[crate::frontend::ast::Stmt])> = units
        .iter()
        .map(|unit| (unit.name.as_str(), unit.stmts.as_slice()))
        .collect();
    let hir = crate::ir::lower::hir_with_units(&stmts, &pairs);
    let mut program = lower_mir(hir)?;
    let names: std::collections::HashSet<String> =
        units.iter().map(|unit| unit.name.clone()).collect();
    resolve_script_calls(&mut program, &names);
    finish(program, out, optimize, target)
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

/// Lower string operations whose text is known at compile time.
struct LowerStrings;

impl Pass for LowerStrings {
    fn run(&mut self, program: &mut MirProgram) -> Result<(), String> {
        // This runs before the analyzer and in both optimiser modes: the
        // native runtime has no clustering tables, so `len(s)`, `s[i]` and
        // `for ch in s` are answered here or refused, never emitted as byte
        // arithmetic.
        crate::opt::strings::run(program);
        Ok(())
    }
}

/// Check that the backend can compile the program before anything is folded.
struct Analyze;

impl Pass for Analyze {
    fn run(&mut self, program: &mut MirProgram) -> Result<(), String> {
        // Folding is not allowed to hide a construct the backend cannot emit
        // (constant folding can turn a refused expression into a value, but it
        // is still outside the slice and must be refused the same way with
        // `--no-opt`).
        x86_64::analyze(program).map(|_| ())
    }
}

/// The middle-end optimiser, enabled unless the build says `--no-opt`.
struct Optimize {
    enabled: bool,
}

impl Pass for Optimize {
    fn run(&mut self, program: &mut MirProgram) -> Result<(), String> {
        if self.enabled {
            crate::opt::optimize(program);
        }
        Ok(())
    }
}

/// The ordered passes every build runs between MIR and codegen.
fn passes(optimize: bool) -> Vec<Box<dyn Pass>> {
    vec![
        Box::new(LowerStrings),
        Box::new(Analyze),
        Box::new(Optimize { enabled: optimize }),
    ]
}

/// Run the pass pipeline over `program`.
fn run_passes(program: &mut MirProgram, optimize: bool) -> Result<(), String> {
    for pass in &mut passes(optimize) {
        pass.run(program)?;
    }
    Ok(())
}

/// The tail every build shares: the pass pipeline, then machine code written
/// to `out`. `target` is the `--target` triple, or `None` for this host.
fn finish(
    mut program: MirProgram,
    out: &Path,
    optimize: bool,
    target: Option<&str>,
) -> Result<(), String> {
    run_passes(&mut program, optimize)?;
    let backend = match target {
        Some(triple) => backend_for(triple)?,
        None => host()?,
    };
    let mut image = backend.image(&program)?;
    let bytes = backend.executable(&mut image)?;
    link::write(out, &bytes)?;
    // A file for another target cannot run here: say so, so the user is not
    // left to try it and see the operating system refuse it.
    if let Some(host_triple) = TargetTriple::host() {
        let built_for = backend.triple();
        if built_for != host_triple {
            eprintln!(
                "Cross-compiled for {}; this host ({}) cannot run the result.",
                built_for, host_triple
            );
        }
    }
    Ok(())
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
                    line: 0,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::mir::{Const, Operand};

    fn mir_for(source: &str) -> MirProgram {
        let tokens = crate::frontend::lexer::lex(source).expect("lex");
        let stmts = crate::frontend::parser::parse(&tokens).expect("parse");
        let hir = crate::ir::lower::hir(&stmts);
        crate::ir::lower::mir(&hir).expect("mir")
    }

    #[test]
    fn pipeline_runs_analysis_and_optimizer() {
        let source = "အကယ်၍ (2 > 1) ဖြစ်လျှင်\n    \"yes\" ကို ဖော်ပြပါ။\nမဟုတ်လျှင်\n    \"no\" ကို ဖော်ပြပါ။\nပြီး။";
        let mut program = mir_for(source);
        let before = program.functions[0].blocks.len();
        run_passes(&mut program, true).expect("pipeline");
        assert!(program.functions[0].blocks.len() < before);
    }

    #[test]
    fn pipeline_lowers_strings_without_the_optimizer() {
        let mut program = mir_for("x သည် len(\"မြန်မာ\") ဖြစ်၏။\n");
        run_passes(&mut program, false).expect("pipeline");
        let instructions: Vec<&MirInst> = program.functions[0]
            .blocks
            .iter()
            .flat_map(|block| &block.insts)
            .collect();
        assert!(!instructions.iter().any(|instruction| matches!(
            instruction,
            MirInst::Call { name, .. } if name == "len"
        )));
        assert!(instructions.iter().any(|instruction| matches!(
            instruction,
            MirInst::Move {
                value: Operand::Const(Const::Int(3)),
                ..
            }
        )));
    }

    #[test]
    fn pipeline_reports_an_analysis_refusal() {
        let mut program = mir_for("print(1);\n");
        program.functions.clear();
        let error = run_passes(&mut program, true).expect_err("a program with no main");
        assert!(error.contains("E177"), "{}", error);
    }

    #[test]
    fn backends_cover_both_x86_64_targets() {
        let listed = backends();
        let x86: Vec<&Box<dyn Backend>> = listed
            .iter()
            .filter(|backend| backend.name() == "x86_64")
            .collect();
        let triples: Vec<String> = x86
            .iter()
            .map(|backend| backend.triple().to_string())
            .collect();
        assert!(triples.contains(&"x86_64-unknown-linux-gnu".to_string()));
        assert!(triples.contains(&"x86_64-pc-windows-msvc".to_string()));
        assert_eq!(x86.len(), 3);
        assert!(listed
            .iter()
            .any(|backend| backend.name() == "aarch64"
                && backend.triple().to_string() == "aarch64-unknown-linux-gnu"));
    }

    #[test]
    fn macos_target_compiles_a_hello_program() {
        let program = mir_for("\"hi\" ကို ဖော်ပြပါ။");
        let backend = backend_for("x86_64-apple-darwin").expect("macOS backend");
        let mut image = backend.image(&program).expect("macOS code");
        let file = backend.executable(&mut image).expect("mach-o");
        assert_eq!(&file[0..4], &0xFEED_FACFu32.to_le_bytes());
    }

    #[test]
    fn aarch64_backend_refuses_with_e177() {
        let program = mir_for("1 ကို ဖော်ပြပါ။");
        let backend = backends()
            .into_iter()
            .find(|backend| backend.name() == "aarch64")
            .expect("aarch64 backend");
        match backend.image(&program) {
            Err(error) => assert!(error.contains("E177"), "{}", error),
            Ok(_) => panic!("the aarch64 skeleton must refuse"),
        }
    }

    #[test]
    fn backend_for_selects_by_triple() {
        let windows = backend_for("x86_64-pc-windows-msvc").expect("windows backend");
        assert_eq!(windows.name(), "x86_64");
        let linux = backend_for("x86_64-unknown-linux-gnu").expect("linux backend");
        assert_eq!(linux.name(), "x86_64");
        let arm = backend_for("aarch64-unknown-linux-gnu").expect("aarch64 backend");
        assert_eq!(arm.name(), "aarch64");
        let mac = backend_for("x86_64-apple-darwin").expect("macOS backend");
        assert_eq!(mac.name(), "x86_64");
        let error = match backend_for("riscv64-unknown-linux-gnu") {
            Err(error) => error,
            Ok(_) => panic!("an unknown target must be refused"),
        };
        assert!(error.contains("E177"), "{}", error);
        assert!(error.contains("x86_64-unknown-linux-gnu"), "{}", error);
    }

    #[test]
    fn host_backend_matches_the_host_triple() {
        match (host(), TargetTriple::host()) {
            (Ok(backend), Some(triple)) => assert_eq!(backend.triple(), triple),
            (Err(_), None) => {}
            _ => panic!("host backend and host triple disagree"),
        }
    }
}
