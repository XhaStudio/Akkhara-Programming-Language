//! Running a program: read, lex, parse, check, compile natively, run.

use super::build::*;
use super::*;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

/// Saves everything the run showed on the terminal next to the program as
/// `<file name>.akop`: the output collected while the program ran, followed
/// by the error message when it fails (nothing extra when it succeeds). It is
/// written on every run, so a failing program leaves its `.akop` behind as
/// well.
pub(crate) fn save_terminal_log(filename: &str, output: Option<String>, closing_line: &str) {
    // Appended as-is, without forcing a line break: a program that ends in a
    // prompt (printed without a trailing newline) shows its closing line on
    // the same terminal line, and the log keeps that text.
    let mut log = output.unwrap_or_default();
    if closing_line.is_empty() {
        // No closing line: the transcript is the program's own output, ending
        // with the newline it already has.
        if !log.is_empty() && !log.ends_with('\n') {
            log.push('\n');
        }
    } else {
        log.push_str(closing_line);
        log.push('\n');
    }
    let out_path = PathBuf::from(filename).with_extension("akop");
    let first = match fs::write(&out_path, &log) {
        Ok(()) => return,
        Err(e) => e,
    };
    // A built file writes beside itself first. When that folder is not
    // writable, the same `<name>.akop` in the current directory is tried
    // before the run gives up on the transcript.
    if let Some(fallback) = out_path.file_name().map(PathBuf::from) {
        match fs::write(&fallback, &log) {
            Ok(()) => return,
            Err(e) => {
                eprintln!("ဖိုင် \"{}\" ကို ရေး၍မရပါ - {}", out_path.display(), first);
                eprintln!("ဖိုင် \"{}\" ကို ရေး၍မရပါ - {}", fallback.display(), e);
                return;
            }
        }
    }
    eprintln!("ဖိုင် \"{}\" ကို ရေး၍မရပါ - {}", out_path.display(), first);
}

/// What a run shows and writes. `akk file.akk` gets every setting on; `akk
/// run` takes them from the manifest's `[run]` table.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RunOptions {
    /// Write the `<file>.akop` transcript (including after a failure).
    transcript: bool,
    /// Show the static and runtime warnings.
    warnings: bool,
}

impl RunOptions {
    /// The historical behavior of `akk file.akk` (`--no-warn` turns only the
    /// warnings off).
    pub(crate) fn defaults(no_warn: bool) -> Self {
        RunOptions {
            transcript: true,
            warnings: !no_warn,
        }
    }

    /// A manifest's `[run]` settings, with `--no-warn` still winning.
    pub(crate) fn from_manifest(run: &manifest::RunSettings, no_warn: bool) -> Self {
        RunOptions {
            transcript: run.transcript,
            warnings: run.warnings && !no_warn,
        }
    }

    /// The settings a built file baked in at `akk build` time (the header
    /// flags in `bundle`); `--no-warn` still wins on the command line.
    pub(crate) fn from_flags(flags: u32) -> Self {
        RunOptions {
            transcript: flags & 0b0010 != 0,
            warnings: flags & 0b0100 != 0,
        }
    }
}

/// Run one program file, honoring `options`, and return the exit code the
/// process should end with. This is the whole plain run path: `akk file.akk`
/// and `akk run` both come through here, so the two behave identically apart
/// from the settings, the extra manifest warnings and `project` -- the header
/// lines only a project run prints.
pub(crate) fn run_program(
    filename: &str,
    options: RunOptions,
    extra_warnings: &[String],
    dependencies: &[(String, PathBuf)],
    project: Option<progress::ProjectHeader>,
) -> i32 {
    let reporter = progress::Reporter::new(project);
    // `Compiling`: the entry file is about to be read, lexed and parsed.
    reporter.compiling();

    let src = match fs::read_to_string(filename) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!("ဖိုင် \"{}\" ကို ဖတ်၍မရပါ - {}", filename, e);
            eprintln!("{}", msg);
            if options.transcript {
                save_terminal_log(filename, None, &msg);
            }
            return 1;
        }
    };

    // Let this program import a neighboring `<name>.akk` script with
    // `နည်းပညာများ <name> ကို သုံးမည်။`: search the program's own folder
    // first, then the current working directory, before the libraries/
    // folder next to the binary. The static warning pass uses the same
    // folders, so a script's own source is checked too.
    let script_dir = PathBuf::from(filename)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let cwd = env::current_dir().ok();

    let mut search_dirs = vec![script_dir];
    if let Some(cwd) = cwd {
        search_dirs.push(cwd);
    }

    run_source(
        filename,
        src,
        search_dirs,
        options,
        extra_warnings,
        dependencies,
        &reporter,
    )
}

/// The shared run path. `run_program` reads the file first; a built executable
/// hands over the source it carries instead, so both go through exactly these
/// steps. `anchor` is the path the `.akop` transcript is written beside, and
/// the reporter carries the header lines (`None` for a built file, which
/// prints none of them).
pub(crate) fn run_source(
    anchor: &str,
    src: String,
    search_dirs: Vec<PathBuf>,
    options: RunOptions,
    extra_warnings: &[String],
    dependencies: &[(String, PathBuf)],
    reporter: &progress::Reporter,
) -> i32 {
    let tokens = match lexer::lex_source(&src) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", e);
            if options.transcript {
                save_terminal_log(anchor, None, &e);
            }
            return 1;
        }
    };

    let stmts = match parser::parse_source(&tokens, &src) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            if options.transcript {
                save_terminal_log(anchor, None, &e);
            }
            return 1;
        }
    };

    // `Building`: the static phase. `library_warnings` reads and parses every
    // script this program brings in, so it is part of this phase and runs
    // before the `Building` line is printed. The warnings it produces are
    // shown next (and saved into the `.akop` transcript), and they never
    // change what the program does.
    let static_warnings = if options.warnings {
        let mut all: Vec<String> = extra_warnings.to_vec();
        all.extend(crate::sema::check::library_warnings(
            libraries_dir(),
            &stmts,
            &search_dirs,
            dependencies,
        ));
        all
    } else {
        Vec::new()
    };
    reporter.building_done();
    // `write_warnings` prints each line to stderr and hands back the text the
    // transcript starts with; it is empty when there is nothing to show.
    let warning_prefix = write_warnings(&static_warnings);

    // `Running`: the native executable is about to start.
    reporter.running();
    let out = single_file_cache_path(anchor);
    let outcome = match run_native(&src, &out, true) {
        Ok(outcome) => outcome,
        Err((message, code)) => {
            eprintln!("{}", message);
            if options.transcript {
                save_terminal_log(anchor, with_warnings(&warning_prefix, None), &message);
            }
            return code;
        }
    };

    // A failing run still saves its transcript: what the program managed to
    // print, then the error the terminal showed.
    if let Some(error) = &outcome.error {
        if options.transcript {
            save_terminal_log(
                anchor,
                with_warnings(&warning_prefix, outcome.output.clone()),
                error,
            );
        }
        return if outcome.code == 0 { 1 } else { outcome.code };
    }

    // No run-time timer is printed: the only timing line is the `Compiled in`
    // one a build shows. The transcript still ends with its own newline (see
    // `save_terminal_log`).
    if options.transcript {
        save_terminal_log(
            anchor,
            with_warnings(&warning_prefix, outcome.output.clone()),
            "",
        );
    }
    outcome.code
}

/// `akk run [file]` -- the manifest-aware run.
///
/// With no file, the nearest `akk.toml` supplies the entry and `[run]`
/// settings. With a file, that file runs instead, but still takes the
/// manifest's settings and dependencies when there is one. With neither a
/// file nor a manifest there is nothing to run.
pub(crate) fn cmd_run(no_warn: bool, file: Option<&str>) -> i32 {
    let cwd = match env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            eprintln!("E146 akk.toml ကို ရှာရာတွင် အမှား ဖြစ်ပေါ်ခဲ့ပါသည် - {}", e);
            return 1;
        }
    };

    let found = match manifest::discover(&cwd) {
        Some(path) => match manifest::load(&path) {
            Ok(manifest) => Some(manifest),
            Err(e) => {
                eprintln!("{}", e);
                return 1;
            }
        },
        None => None,
    };

    // `akk run` runs the compiled executable when it is current and compiles
    // first when it is not: a project uses `build/<name>`, an explicit file
    // uses `<file_name>.exe` beside it.
    if let Some(file) = file {
        return run_compiled_file(file, no_warn, found.as_ref());
    }
    if let Some(manifest) = found.as_ref() {
        return run_compiled_project(manifest, no_warn);
    }

    let (filename, options, warnings, dependencies, project) = match (found, file) {
        (Some(manifest), None) => {
            if let Err(e) = manifest.validate_entry() {
                eprintln!("{}", e);
                return 1;
            }
            let dependencies = match manifest.resolve_dependencies(&libraries_dir()) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            };
            // The header exists only on this arm: `akk run` in project mode
            // with no file argument. It is built after resolution succeeded,
            // so a dependency failure still prints with no `Compiling` line.
            let project = Some(progress::ProjectHeader {
                name: manifest.package.name.clone(),
                version: manifest.package.version.clone(),
                root: plain_path(
                    &fs::canonicalize(&manifest.root).unwrap_or_else(|_| manifest.root.clone()),
                ),
            });
            (
                manifest.entry_path().display().to_string(),
                RunOptions::from_manifest(&manifest.run, no_warn),
                manifest.warnings.clone(),
                dependency_pairs(dependencies),
                project,
            )
        }
        (Some(manifest), Some(file)) => {
            let dependencies = match manifest.resolve_dependencies(&libraries_dir()) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("{}", e);
                    return 1;
                }
            };
            (
                file.to_string(),
                RunOptions::from_manifest(&manifest.run, no_warn),
                manifest.warnings.clone(),
                dependency_pairs(dependencies),
                None,
            )
        }
        (None, Some(file)) => (
            file.to_string(),
            RunOptions::defaults(no_warn),
            Vec::new(),
            Vec::new(),
            None,
        ),
        (None, None) => {
            eprintln!("error: akk.toml ကို `{}` ၌ မတွေ့ပါ။", plain_path(&cwd));
            return 1;
        }
    };

    run_program(&filename, options, &warnings, &dependencies, project)
}

/// Run the program appended to this executable. `argv` is ignored except for
/// the literal `--no-warn`: `myapp update` and `myapp build` run the program,
/// not the updater or the builder. No header lines are printed, no `libraries/`
/// folder is created, and the `.akop` transcript is written beside the
/// executable.
pub(crate) fn run_bundle(program: bundle::Bundle) -> i32 {
    let no_warn = env::args().skip(1).any(|a| a == "--no-warn");
    let mut options = RunOptions::from_flags(program.flags);
    if no_warn {
        options.warnings = false;
    }

    let anchor = plain_path(&program.anchor);
    let exe_dir = program
        .anchor
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    // Frozen order for a built file: the embedded scripts (the loader checks
    // them before any folder) first, then a script in the current directory,
    // then `<exe dir>/libraries`, then a built-in library.
    let mut search_dirs = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        search_dirs.push(cwd);
    }
    search_dirs.push(exe_dir);

    // A bytecode bundle carries instructions, not source: decode them and run
    // the VM. Nothing is lexed, parsed or compiled at start-up.
    if let Some(bytes) = &program.bytecode {
        return run_bundle_bytecode(bytes, &options, &anchor);
    }

    // A build from before this version carries the program's source text,
    // which only the tree-walking interpreter could run. That engine is gone,
    // so the file is refused with the code that says exactly that.
    eprintln!(
        "E179 ဤ ဖိုင် \"{}\" ကို interpreter ပါသော ဗားရှင်းဖြင့် build ထားသဖြင့် ယခု မဖွင့်နိုင်ပါ။ `akk build` ဖြင့် ပြန် build ပါ။",
        anchor
    );
    1
}
/// Run a built file whose payload is compiled instructions.
///
/// Output streams as the program produces it (so an input prompt appears
/// before the read blocks) and `[run] transcript` is honored exactly as the
/// source-carrying bundle path does it: the same `<anchor>.akop`, the same
/// contents, the same closing line.
pub(crate) fn run_bundle_bytecode(bytes: &[u8], options: &RunOptions, anchor: &str) -> i32 {
    let program = match bytecode::Program::decode(bytes) {
        Ok(program) => program,
        Err(e) => {
            eprintln!("{}", e);
            if options.transcript {
                save_terminal_log(anchor, None, &e);
            }
            return 1;
        }
    };
    let mut vm = bytecode::Vm::streaming(&program);
    let result = vm.run();
    match result {
        Ok(()) => {
            // A built file never prints a timer; its compile time was shown
            // by the `akk build`/`akk run` that produced it.
            let closing_line = String::new();
            if options.transcript {
                save_terminal_log(anchor, Some(vm.log.clone()), &closing_line);
            }
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            if options.transcript {
                save_terminal_log(anchor, Some(vm.log.clone()), &e);
            }
            1
        }
    }
}

/// `akk --vm <file>` -- compile the program to bytecode and run it on the
/// stack machine in `bytecode`. Output goes to stdout exactly as a normal run
/// prints it; a compile or runtime error is printed once and exits 1.
pub(crate) fn run_bytecode(file: &str, no_warn: bool) -> i32 {
    let src = match fs::read_to_string(file) {
        Ok(src) => src,
        Err(e) => {
            eprintln!("ဖိုင် \"{}\" ကို ဖတ်၍မရပါ - {}", file, e);
            return 1;
        }
    };
    // The static warnings a normal run shows first, from the same parse tree,
    // so both backends put identical text on stderr ahead of the run.
    let stmts = match lexer::lex_source(&src).and_then(|tokens| parser::parse_source(&tokens, &src))
    {
        Ok(stmts) => stmts,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if !no_warn {
        let mut search_dirs = Vec::new();
        if let Some(parent) = std::path::Path::new(file).parent() {
            if !parent.as_os_str().is_empty() {
                search_dirs.push(parent.to_path_buf());
            }
        }
        for warning in
            crate::sema::check::library_warnings(libraries_dir(), &stmts, &search_dirs, &[])
        {
            eprintln!("{}", warning);
        }
    }
    // Script libraries next to the program (and in the working directory),
    // plus installed packages next to the binary: the same places the
    // interpreter's loader looks.
    let mut libraries = crate::project::library::LibraryLoader::new(libraries_dir());
    if let Some(parent) = std::path::Path::new(file).parent() {
        if !parent.as_os_str().is_empty() {
            libraries.add_script_dir(parent.to_path_buf());
        }
    }
    if let Ok(cwd) = env::current_dir() {
        libraries.add_script_dir(cwd);
    }
    match bytecode::compile_with_libraries(&stmts, &src, &mut libraries) {
        Ok(program) => {
            // Streamed, exactly like a normal run: a prompt has to be on
            // screen before the read that follows it blocks.
            let mut vm = bytecode::Vm::streaming(&program);
            match vm.run() {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("{}", e);
                    1
                }
            }
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

/// Run a built file, inheriting this process's stdio, and return its exit code.
pub(crate) fn run_executable(path: &Path, args: &[&str]) -> i32 {
    // A bare `one.exe` would be looked up on PATH, not in the current folder,
    // so the file is resolved to an absolute path first.
    let exe = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    match std::process::Command::new(&exe).args(args).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("ဖိုင် \"{}\" ကို ဖွင့်၍မရပါ - {}", plain_path(path), e);
            1
        }
    }
}

/// `akk run` in a project: reuse `build/<name>` when it is current, otherwise
/// build it first. Warnings are shown by the build; the executable it then
/// runs is passed `--no-warn` so they are not printed twice.
pub(crate) fn run_compiled_project(manifest: &manifest::Manifest, no_warn: bool) -> i32 {
    if let Err(e) = manifest.validate_entry() {
        eprintln!("{}", e);
        return 1;
    }
    let out = match manifest_output_path(manifest) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    let extra = dependency_paths(manifest);
    let skip = manifest.root.join(&manifest.build.out_dir);
    if build_is_current(&out, &manifest.root, Some(&skip), &extra) {
        eprintln!("{}", progress::RUNNING);
        eprintln!();
        return run_executable(&out, &[]);
    }
    let code = cmd_build(no_warn);
    if code != 0 {
        return code;
    }
    eprintln!("{}", progress::RUNNING);
    eprintln!();
    run_executable(&out, &["--no-warn"])
}

/// `akk run <file>`: run the compiled file, compiling it first when it is
/// missing or stale.
///
/// The compiled file lives in a `build` folder beside the source
/// (`build/<file_name>.exe`). No `build` folder, no file, or a file older than
/// its inputs all mean the same thing: compile it, then run it. The source is
/// never interpreted directly by `akk run`.
pub(crate) fn run_compiled_file(
    file: &str,
    no_warn: bool,
    manifest: Option<&manifest::Manifest>,
) -> i32 {
    let out = single_file_cache_path(file);
    // In a project every script the build can read sits under the project
    // root, so a change anywhere there invalidates the file; without a
    // manifest only the source's own folder is scanned.
    let root = manifest.map(|m| m.root.clone()).unwrap_or_else(|| {
        Path::new(file)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."))
    });
    let extra = manifest.map(dependency_paths).unwrap_or_default();
    if build_is_current(&out, &root, None, &extra) {
        return run_executable(&out, &[]);
    }
    if let Err(code) = build_single_file(file, no_warn, manifest) {
        return code;
    }
    run_executable(&out, &[])
}

/// Compile one source file into `build/<file_name>.exe` beside it, creating
/// the `build` folder when it is not there yet. Bytecode is used
/// when the program can be carried that way (no imported scripts, and no
/// construct the VM refuses with `E170`); a program that needs the bytecode
/// VM's fallback -- an `App` or `request` library, a script import -- is
/// embedded as source, which still runs identically.
pub(crate) fn build_single_file(
    file: &str,
    no_warn: bool,
    manifest: Option<&manifest::Manifest>,
) -> Result<(), i32> {
    let started = std::time::Instant::now();
    let src = match fs::read_to_string(file) {
        Ok(src) => src,
        Err(e) => {
            eprintln!("ဖိုင် \"{}\" ကို ဖတ်၍မရပါ - {}", file, e);
            return Err(1);
        }
    };
    let stmts = match lexer::lex_source(&src).and_then(|tokens| parser::parse_source(&tokens, &src))
    {
        Ok(stmts) => stmts,
        Err(e) => {
            eprintln!("{}", e);
            return Err(1);
        }
    };
    let script_dir = PathBuf::from(file)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let mut search_dirs = vec![script_dir];
    if let Ok(cwd) = env::current_dir() {
        if !search_dirs.iter().any(|dir| *dir == cwd) {
            search_dirs.push(cwd);
        }
    }
    let dependencies: Vec<(String, PathBuf)> = manifest
        .map(|m| dependency_pairs(m.resolve_dependencies(&libraries_dir()).unwrap_or_default()))
        .unwrap_or_default();
    let options = manifest
        .map(|m| RunOptions::from_manifest(&m.run, no_warn))
        .unwrap_or_else(|| RunOptions::defaults(no_warn));
    if options.warnings {
        let mut all: Vec<String> = manifest.map(|m| m.warnings.clone()).unwrap_or_default();
        all.extend(crate::sema::check::library_warnings(
            libraries_dir(),
            &stmts,
            &search_dirs,
            &dependencies,
        ));
        let _ = write_warnings(&all);
    }

    let out = single_file_cache_path(file);
    match crate::backend::build_source(&src, &out, true) {
        Ok(()) => {
            progress::compiled_in(started.elapsed().as_secs_f64());
            Ok(())
        }
        Err(e) => {
            eprintln!("{}", e);
            Err(1)
        }
    }
}

/// Build `source` with the native backend and run the executable it writes.
///
/// `out` is where the build puts the file; `show` forwards the program's
/// output to this process's terminal as it arrives (`akk report` keeps it under
/// its own heading instead). The program's stdin is this process's stdin, so a
/// prompt appears before the read that follows it blocks.
///
/// `Err` is a message and exit code for a program that never started: a
/// refused build, or an executable that could not be launched.
#[allow(clippy::result_large_err)]
fn run_native(source: &str, out: &Path, show: bool) -> Result<RunOutcome, (String, i32)> {
    if let Some(dir) = out.parent() {
        if let Err(e) = fs::create_dir_all(dir) {
            return Err((
                format!("ဖိုဒါ \"{}\" ကို ဖန်တီး၍မရပါ - {}", plain_path(dir), e),
                1,
            ));
        }
    }
    crate::backend::build_source(source, out, true).map_err(|e| (e, 1))?;

    let exe = fs::canonicalize(out).unwrap_or_else(|_| out.to_path_buf());
    let started = std::time::Instant::now();
    let mut child = match process::Command::new(&exe)
        .stdin(process::Stdio::inherit())
        .stdout(process::Stdio::piped())
        .stderr(process::Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            return Err((
                format!("ဖိုင် \"{}\" ကို ဖွင့်၍မရပါ - {}", plain_path(out), e),
                1,
            ))
        }
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_pipe = std::thread::spawn(move || match stdout {
        Some(pipe) => pump(pipe, show, false),
        None => String::new(),
    });
    let err_pipe = std::thread::spawn(move || match stderr {
        Some(pipe) => pump(pipe, show, true),
        None => String::new(),
    });
    let code = match child.wait() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            return Err((format!("ပရိုဂရမ် ပြီးဆုံးသည်ကို မစောင့်နိုင်ပါ - {}", e), 1))
        }
    };
    let elapsed = started.elapsed().as_secs_f64();
    let printed = out_pipe.join().unwrap_or_default();
    let errors = err_pipe.join().unwrap_or_default();
    Ok(RunOutcome {
        code,
        elapsed,
        output: if printed.is_empty() { None } else { Some(printed) },
        error: if code == 0 || errors.trim().is_empty() {
            None
        } else {
            Some(errors)
        },
    })
}

/// Copy one of the program's output pipes to this process's own stream, and
/// hand the text back for the transcript. Output is flushed as it arrives, so
/// a prompt is on screen before the read that follows it blocks. `show` is
/// false for `akk report`, which prints the same text under a heading.
fn pump(mut pipe: impl std::io::Read + Send + 'static, show: bool, stderr: bool) -> String {
    use std::io::Write;
    let mut text = String::new();
    let mut buffer = [0u8; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let chunk = String::from_utf8_lossy(&buffer[..read]).into_owned();
                if show {
                    if stderr {
                        let _ = std::io::stderr().write_all(chunk.as_bytes());
                        let _ = std::io::stderr().flush();
                    } else {
                        let _ = std::io::stdout().write_all(chunk.as_bytes());
                        let _ = std::io::stdout().flush();
                    }
                }
                text.push_str(&chunk);
            }
            Err(_) => break,
        }
    }
    text
}

/// Show the static warnings on stderr and hand back the lines they contribute
/// to the run's `.akop` transcript, so a saved transcript holds everything the
/// terminal showed. Warnings are printed before the program runs.
pub(crate) fn write_warnings(warnings: &[String]) -> String {
    let mut text = String::new();
    for warning in warnings {
        eprintln!("{}", warning);
        text.push_str(warning);
        text.push('\n');
    }
    text
}

/// The transcript `save_terminal_log` writes: the static warnings first (they
/// are shown before the program starts), then the program's own output.
pub(crate) fn with_warnings(prefix: &str, output: Option<String>) -> Option<String> {
    if prefix.is_empty() {
        return output;
    }
    Some(format!("{}{}", prefix, output.unwrap_or_default()))
}

/// What a native run produced: the exit status, the timed section's
/// duration, the output captured for the `.akop` transcript, and the error
/// text the program ended with (if any).
pub(crate) struct RunOutcome {
    code: i32,
    elapsed: f64,
    output: Option<String>,
    error: Option<String>,
}

/// `akk report [folder]` -- runs every `.akk` program in `folder` (default:
/// `output`) and prints, one heading per program, what each one produced: its
/// warnings, its error when it failed, and its own output -- then a count of
/// how many succeeded and failed. The programs run with their output captured,
/// so everything stays under its own heading; `--no-warn` silences the static
/// warnings. Exits 0 when every program succeeded and 1 when one did not.
pub(crate) fn cmd_report(folder: &str, no_warn: bool) {
    let dir = PathBuf::from(folder);
    let mut files: Vec<PathBuf> = match fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "akk"))
            .collect(),
        Err(e) => {
            eprintln!("ဖိုင် \"{}\" ကို ဖတ်၍မရပါ - {}", dir.display(), e);
            process::exit(1);
        }
    };
    files.sort();

    println!("==> {} ထဲရှိ .akk ပရိုဂရမ် {} ခု", dir.display(), files.len());

    let mut successes = 0usize;
    let mut failures = 0usize;
    let mut warning_count = 0usize;

    for file in &files {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| file.display().to_string());
        println!();
        println!("--- {} ---", name);

        let src = match fs::read_to_string(file) {
            Ok(src) => src,
            Err(e) => {
                println!("[ERROR] သတိပေးချက် 0၊ အမှား 1");
                println!("    {}", e);
                failures += 1;
                continue;
            }
        };

        // Parse, check, run -- the same order and the same checks a plain
        // `akk <file>` does, so the report sees exactly what a run shows.
        let stmts =
            match lexer::lex_source(&src).and_then(|tokens| parser::parse_source(&tokens, &src)) {
                Ok(stmts) => stmts,
                Err(e) => {
                    println!("[ERROR] သတိပေးချက် 0၊ အမှား 1");
                    println!("    {}", e);
                    failures += 1;
                    continue;
                }
            };
        let mut search_dirs = Vec::new();
        if let Some(parent) = file.parent() {
            search_dirs.push(parent.to_path_buf());
        }
        let found_warnings: Vec<String> = if no_warn {
            Vec::new()
        } else {
            crate::sema::check::library_warnings(libraries_dir(), &stmts, &search_dirs, &[])
        };
        // Each program is compiled on its own, in a folder of its own, so one
        // program writing a file cannot reach the next one.
        let out = std::env::temp_dir()
            .join("akk-report")
            .join(std::process::id().to_string())
            .join(&name);
        let outcome = match run_native(&src, &out, false) {
            Ok(outcome) => outcome,
            Err((message, _)) => {
                println!("[ERROR] သတိပေးချက် {}၊ အမှား 1", found_warnings.len());
                println!("    {}", message);
                failures += 1;
                continue;
            }
        };

        // The heading comes first and the lines under it are its details:
        // the static warnings, then whatever the program itself printed (a
        // runtime warning such as E046 sits where it was printed), then the
        // error that ended a failing run.
        if outcome.error.is_some() {
            println!(
                "[ERROR] သတိပေးချက် {}၊ အမှား 1၊ run {:.3}s",
                found_warnings.len(),
                outcome.elapsed
            );
            failures += 1;
        } else {
            println!(
                "[SUCCESS] သတိပေးချက် {}၊ အမှား 0၊ run {:.3}s",
                found_warnings.len(),
                outcome.elapsed
            );
            successes += 1;
        }
        for warning in &found_warnings {
            println!("{}", warning);
        }
        warning_count += found_warnings.len();
        if let Some(output) = &outcome.output {
            print!("{}", output);
        }
        if let Some(error) = &outcome.error {
            println!("{}", error);
        }
    }

    println!();
    println!(
        "==> စုစုပေါင်း - အောင်မြင် {} ခု၊ အမှား {} ခု၊ သတိပေးချက် {} ခု",
        successes, failures, warning_count
    );
    if failures > 0 {
        process::exit(1);
    }
}

/// `akk ir [--opt] <file>`: print the symbol table, HIR and MIR the middle end
/// builds. `--opt` adds the MIR again after constant folding and dead-code
/// elimination, so the two sections can be compared. Nothing is executed, and
/// no file is written. A construct MIR cannot represent is printed as its
/// `E176` message after the HIR, and the exit code says the dump is partial.
pub(crate) fn cmd_ir(file: &str, optimize: bool) -> i32 {
    let options = crate::ir::Options { optimize };
    match crate::ir::dump_file(file, options) {
        Ok(dump) => {
            print!("{}", dump.text);
            if dump.refused.is_some() {
                1
            } else {
                0
            }
        }
        Err(message) => {
            eprintln!("{}", message);
            1
        }
    }
}
