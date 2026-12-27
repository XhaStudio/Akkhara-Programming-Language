//! `akk test [dir] [--filter <name>]` — run `*.test.akk` files and report results.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn cmd_test(args: &[String]) {
    let mut filter: Option<String> = None;
    let mut dir = PathBuf::from(".");
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--filter" {
            if i + 1 < args.len() {
                filter = Some(args[i + 1].clone());
                i += 2;
                continue;
            }
        } else if dir == PathBuf::from(".") && !args[i].starts_with("--") {
            dir = PathBuf::from(&args[i]);
        }
        i += 1;
    }

    let mut files = Vec::new();
    collect_test_files(&dir, &mut files);
    files.sort();

    let akk = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("akk"));
    let mut passed = 0usize;
    let mut failed = 0usize;
    for file in &files {
        let name = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if let Some(f) = &filter {
            if !name.contains(f) {
                continue;
            }
        }
        let out = Command::new(&akk).arg(file).output();
        match out {
            Ok(o) => {
                if o.status.success() {
                    passed += 1;
                    println!("PASS {}", file.display());
                } else {
                    failed += 1;
                    println!("FAIL {}", file.display());
                }
            }
            Err(e) => {
                failed += 1;
                println!("FAIL {} ({})", file.display(), e);
            }
        }
    }
    println!("{} passed, {} failed", passed, failed);
    if failed > 0 {
        std::process::exit(1);
    }
}

fn collect_test_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_test_files(&path, out);
            } else if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                if name.ends_with(".test.akk") {
                    out.push(path);
                }
            }
        }
    }
}
