//! `akk lint [file] [--deny]` — run the static warning pass and print findings.

use std::fs;
use std::path::PathBuf;

use crate::cli::{lexer, parser, libraries_dir};
use crate::project::library::LibraryLoader;
use crate::sema::warnings;

pub fn cmd_lint(args: &[String]) {
    let mut deny = false;
    let mut file: Option<String> = None;
    for arg in args {
        if arg == "--deny" {
            deny = true;
        } else if file.is_none() {
            file = Some(arg.clone());
        }
    }
    let Some(file) = file else {
        eprintln!("Usage: akk lint <file name> [--deny]");
        std::process::exit(1);
    };
    let source = match fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("akk lint: cannot read {}: {}", file, e);
            std::process::exit(1);
        }
    };
    let tokens = match lexer::lex(&source) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let stmts = match parser::parse(&tokens) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    // Resolve imports the way a run does, so an imported script or package is
    // checked too and its warnings are prefixed with its own file name.
    let mut loader = LibraryLoader::new(libraries_dir());
    let path = PathBuf::from(&file);
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    if parent.as_os_str().is_empty() {
        loader.add_script_dir(PathBuf::from("."));
    } else {
        loader.add_script_dir(parent.to_path_buf());
    }
    // Also search the current working directory, so a sibling script is found
    // even when the file name was given without a folder.
    if let Ok(cwd) = std::env::current_dir() {
        loader.add_script_dir(cwd);
    }
    let resolve = |name: &str| {
        loader
            .find_source(name)
            .map(|(path, source)| warnings::Library {
                file: path.display().to_string(),
                source,
            })
    };
    let warnings = warnings::check_program(&stmts, &resolve);
    for w in &warnings {
        // Library warnings already carry their own file prefix
        // ("Tools.akk: W001 ..."); program warnings do not, so prefix them
        // with the file being linted.
        if w.starts_with('W') {
            println!("{}: {}", file, w);
        } else {
            println!("{}", w);
        }
    }
    if deny && !warnings.is_empty() {
        std::process::exit(1);
    }
}
