//! `akk fmt [file] [--check]` -- normalize whitespace in a source file.

use std::fs;

use crate::cli::{lexer, parser};

pub fn cmd_fmt(args: &[String]) {
    let mut check = false;
    let mut file: Option<String> = None;
    for arg in args {
        if arg == "--check" {
            check = true;
        } else if file.is_none() {
            file = Some(arg.clone());
        }
    }
    let Some(file) = file else {
        eprintln!("Usage: akk fmt <file name> [--check]");
        std::process::exit(1);
    };

    let source = match fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("akk fmt: cannot read {}: {}", file, e);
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

    let stmts_check = parser::parse(&tokens);
    if stmts_check.is_err() {
        if let Err(e) = stmts_check {
            eprintln!("{}", e);
        }
        std::process::exit(1);
    }

    let mut out = String::new();
    for (chunk, _) in parser::split_statements(&tokens) {
        let toks: Vec<String> = chunk.iter().map(token_text).collect();
        let mut joined = String::new();
        for (i, t) in toks.iter().enumerate() {
            if i > 0 && needs_space(&chunk[i - 1].tok, &chunk[i].tok) {
                joined.push(' ');
            }
            joined.push_str(t);
        }
        let trimmed = joined.trim();
        if !trimmed.is_empty() {
            out.push_str(trimmed);
            out.push('\n');
        }
    }

    if check {
        if out == source {
            std::process::exit(0);
        } else {
            eprintln!("akk fmt: {} is not formatted", file);
            std::process::exit(1);
        }
    }

    if let Err(e) = fs::write(&file, &out) {
        eprintln!("akk fmt: cannot write {}: {}", file, e);
        std::process::exit(1);
    }
}

fn needs_space(prev: &lexer::Tok, curr: &lexer::Tok) -> bool {
    use lexer::Tok;
    // No space before closing punctuation / terminators / commas.
    match curr {
        Tok::RBracket
        | Tok::RParen
        | Tok::RBrace
        | Tok::Comma
        | Tok::Semicolon
        | Tok::End
        | Tok::LineEnd => {
            return false;
        }
        _ => {}
    }
    // No space after an opening bracket / brace / paren / dot / comma.
    match prev {
        Tok::LBracket | Tok::LParen | Tok::LBrace | Tok::Dot | Tok::Comma => return false,
        _ => {}
    }
    true
}

fn token_text(tok: &lexer::Token) -> String {
    match &tok.tok {
        lexer::Tok::Ident(s) => s.clone(),
        lexer::Tok::Str(s) => {
            let mut escaped = String::new();
            for c in s.chars() {
                match c {
                    '\\' => escaped.push_str("\\\\"),
                    '"' => escaped.push_str("\\\""),
                    '\n' => escaped.push_str("\\n"),
                    '\t' => escaped.push_str("\\t"),
                    other => escaped.push(other),
                }
            }
            format!("\"{}\"", escaped)
        }
        lexer::Tok::Num(s) => s.clone(),
        lexer::Tok::Op(c) => match c {
            '^' => "**".to_string(),
            '\\' => "//".to_string(),
            other => other.to_string(),
        },
        lexer::Tok::Cmp(s) => s.clone(),
        lexer::Tok::And => "&&".to_string(),
        lexer::Tok::Or => "||".to_string(),
        lexer::Tok::Not => "!".to_string(),
        lexer::Tok::Dot => ".".to_string(),
        lexer::Tok::Question => "?".to_string(),
        lexer::Tok::Bool(b) => if *b { "true".to_string() } else { "false".to_string() },
        lexer::Tok::Assign => "=".to_string(),
        lexer::Tok::Arrow => "=>".to_string(),
        lexer::Tok::Colon => ":".to_string(),
        lexer::Tok::Semicolon => ";".to_string(),
        lexer::Tok::End => "။".to_string(),
        lexer::Tok::LineEnd => "\n".to_string(),
        lexer::Tok::LBracket => "[".to_string(),
        lexer::Tok::RBracket => "]".to_string(),
        lexer::Tok::LParen => "(".to_string(),
        lexer::Tok::RParen => ")".to_string(),
        lexer::Tok::LBrace => "{".to_string(),
        lexer::Tok::RBrace => "}".to_string(),
        lexer::Tok::Comma => ",".to_string(),
        lexer::Tok::Pipe => "|".to_string(),
    }
}
