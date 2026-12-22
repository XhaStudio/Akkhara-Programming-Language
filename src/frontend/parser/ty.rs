//! Parsing written type annotations (`list<int>`, `option<str>`,
//! `fn(int, str) -> bool`) from tokens.
//!
//! The parser accepts the built-in names in both spellings. A bare unknown
//! name stays `E101` for now: TS-1 adds the model and annotations, while
//! checking user-defined names against declared classes/enums belongs to the
//! type checker.

use super::*;
use crate::types::Type;

/// Parse a complete type annotation from `tokens`.
pub(crate) fn parse_type_tokens(tokens: &[Token], line: usize) -> Result<Type, String> {
    if tokens.is_empty() {
        return Err(eng_bad_form_err(line));
    }
    let (ty, next) = parse_type_at(tokens, 0, line)?;
    if next != tokens.len() {
        return Err(eng_bad_form_err(line));
    }
    Ok(ty)
}

/// Parse one type starting at `tokens[pos]`; returns the type and the index
/// just past its last token.
pub(crate) fn parse_type_at(
    tokens: &[Token],
    pos: usize,
    line: usize,
) -> Result<(Type, usize), String> {
    let Some(first) = tokens.get(pos) else {
        return Err(eng_bad_form_err(line));
    };
    // `မှန်/မှား` arrives as three tokens because the lexer splits on '/'.
    let (base, display, mut index) = if matches!(&first.tok, Tok::Ident(s) if s == "မှန်")
        && matches!(
            tokens.get(pos + 1).map(|t| &t.tok),
            Some(Tok::Op('/'))
        )
        && matches!(
            tokens.get(pos + 2).map(|t| &t.tok),
            Some(Tok::Ident(s)) if s == "မှား"
        ) {
        ("bool".to_string(), "မှန်/မှား".to_string(), pos + 3)
    } else if let Tok::Ident(name) = &first.tok {
        (name.clone(), name.clone(), pos + 1)
    } else {
        return Err(eng_bad_form_err(line));
    };

    // Function type: `fn(<params>) -> <return>` (also `func` / `အလုပ်`).
    if matches!(base.as_str(), "fn" | "func" | "အလုပ်")
        && matches!(
            tokens.get(index).map(|t| &t.tok),
            Some(Tok::LParen)
        )
    {
        index += 1;
        let mut params = Vec::new();
        if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::RParen)) {
            index += 1;
        } else {
            loop {
                let (param, next) = parse_type_at(tokens, index, line)?;
                params.push(param);
                index = next;
                match tokens.get(index).map(|t| &t.tok) {
                    Some(Tok::Comma) => {
                        index += 1;
                    }
                    Some(Tok::RParen) => {
                        index += 1;
                        break;
                    }
                    _ => return Err(eng_bad_form_err(line)),
                }
            }
        }
        let has_arrow = matches!(
            tokens.get(index).map(|t| &t.tok),
            Some(Tok::Op('-'))
        ) && matches!(
            tokens.get(index + 1).map(|t| &t.tok),
            Some(Tok::Cmp(s)) if s == ">"
        );
        if !has_arrow {
            return Err(eng_bad_form_err(line));
        }
        let (ret, next) = parse_type_at(tokens, index + 2, line)?;
        return Ok((Type::Func(params, Box::new(ret)), next));
    }

    // Generic type: `list<int>`, `dict<str, int>`, `option<str>` ...
    if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == "<")
    {
        index += 1;
        let mut args = Vec::new();
        if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == ">") {
            index += 1;
        } else {
            loop {
                let (arg, next) = parse_type_at(tokens, index, line)?;
                args.push(arg);
                index = next;
                match tokens.get(index).map(|t| &t.tok) {
                    Some(Tok::Comma) => {
                        index += 1;
                    }
                    Some(Tok::Cmp(s)) if s == ">" => {
                        index += 1;
                        break;
                    }
                    _ => return Err(eng_bad_form_err(line)),
                }
            }
        }
        let ty = apply_type_args(&base, args, line, &display)?;
        return Ok((ty, index));
    }

    // A bare name. `fn` is the English function-type keyword; the model's
    // canonical bare name is `func`.
    let lookup = if base == "fn" { "func" } else { base.as_str() };
    match Type::named(lookup) {
        Some(ty) => Ok((ty, index)),
        None => Err(eng_bad_type_err(line, &display)),
    }
}

fn apply_type_args(
    base: &str,
    args: Vec<Type>,
    line: usize,
    display: &str,
) -> Result<Type, String> {
    let one = |args: Vec<Type>| -> Result<Type, String> {
        match args.as_slice() {
            [only] => Ok(only.clone()),
            _ => Err(eng_bad_form_err(line)),
        }
    };
    let two = |args: Vec<Type>| -> Result<(Type, Type), String> {
        match args.as_slice() {
            [first, second] => Ok((first.clone(), second.clone())),
            _ => Err(eng_bad_form_err(line)),
        }
    };
    match base {
        "list" | "စာရင်း" => Ok(Type::List(Box::new(one(args)?))),
        "set" | "အစုအဝေး" => Ok(Type::Set(Box::new(one(args)?))),
        "dict" | "အဘိဓာန်" => {
            let (key, value) = two(args)?;
            Ok(Type::Dict(Box::new(key), Box::new(value)))
        }
        "tuple" | "အစု" => Ok(Type::Tuple(args)),
        "option" => Ok(Type::Option(Box::new(one(args)?))),
        "result" => {
            let (ok, err) = two(args)?;
            Ok(Type::Result(Box::new(ok), Box::new(err)))
        }
        _ => Err(eng_bad_type_err(line, display)),
    }
}
