//! Parsing written type annotations (`list<int>`, `option<str>`,
//! `fn(int, str) -> bool`) from tokens.
//!
//! The parser accepts the built-in names in both spellings. A bare unknown
//! name stays `E101` for now: TS-1 adds the model and annotations, while
//! checking user-defined names against declared classes/enums belongs to the
//! type checker.

use super::*;
use crate::types::Type;
use std::cell::RefCell;

thread_local! {
    static TYPE_PARAMS: RefCell<Vec<Vec<String>>> = RefCell::new(Vec::new());
    static KNOWN_TYPES: RefCell<std::collections::HashSet<String>> =
        RefCell::new(std::collections::HashSet::new());
}

/// Names the current file declares as a class or enum, so an annotation can
/// name that type even though the declaration sits elsewhere in the file.
pub(crate) fn set_known_types(names: std::collections::HashSet<String>) {
    KNOWN_TYPES.with(|known| *known.borrow_mut() = names);
}

fn is_known_type(name: &str) -> bool {
    KNOWN_TYPES.with(|known| known.borrow().contains(name))
}

/// Collect class and enum names from a token stream before any statement is
/// parsed.
pub(crate) fn collect_declared_type_names(
    tokens: &[Token],
) -> std::collections::HashSet<String> {
    let mut names = std::collections::HashSet::new();
    let mut i = 0usize;
    while i + 1 < tokens.len() {
        let declares = ident_eq(&tokens[i].tok, KW_CLASS_DEF)
            || ident_eq(&tokens[i].tok, KW_ENUM_DEF)
            || ident_eq(&tokens[i].tok, ENG_ENUM);
        if declares {
            if let Tok::Ident(name) = &tokens[i + 1].tok {
                names.insert(name.clone());
            }
        }
        i += 1;
    }
    names
}

pub(crate) struct TypeParamGuard;

impl Drop for TypeParamGuard {
    fn drop(&mut self) {
        TYPE_PARAMS.with(|stack| {
            stack.borrow_mut().pop();
        });
    }
}

/// Allow generic type parameter names while parsing a function signature.
pub(crate) fn push_type_params(params: Vec<String>) -> TypeParamGuard {
    TYPE_PARAMS.with(|stack| stack.borrow_mut().push(params));
    TypeParamGuard
}

fn is_type_param(name: &str) -> bool {
    TYPE_PARAMS.with(|stack| {
        stack
            .borrow()
            .iter()
            .any(|params| params.iter().any(|p| p == name))
    })
}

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
        // Union type: `list<int> | str`.
        if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Pipe)) {
            let (rhs, next) = parse_type_at(tokens, index + 1, line)?;
            return Ok((Type::Union(vec![ty, rhs]), next));
        }
        // Nullable shorthand: `list<int>?` wraps the whole type in Option.
        if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Question)) {
            return Ok((Type::Option(Box::new(ty)), index + 1));
        }
        return Ok((ty, index));
    }

    // A bare name. `fn` is the English function-type keyword; the model's
    // canonical bare name is `func`.
    let lookup = if base == "fn" { "func" } else { base.as_str() };
    let ty = match Type::named(lookup) {
        Some(ty) => ty,
        None if is_type_param(&base) || is_known_type(&base) => Type::Named(base.clone()),
        None => return Err(eng_bad_type_err(line, &display)),
    };
    // Union type: `int | str`.
    if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Pipe)) {
        let (rhs, next) = parse_type_at(tokens, index + 1, line)?;
        return Ok((Type::Union(vec![ty, rhs]), next));
    }
    // Nullable shorthand: `int?` wraps the type in Option.
    if matches!(tokens.get(index).map(|t| &t.tok), Some(Tok::Question)) {
        Ok((Type::Option(Box::new(ty)), index + 1))
    } else {
        Ok((ty, index))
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
        "option" | "Option" => Ok(Type::Option(Box::new(one(args)?))),
        "result" | "Result" => {
            let (ok, err) = two(args)?;
            Ok(Type::Result(Box::new(ok), Box::new(err)))
        }
        _ => Err(eng_bad_type_err(line, display)),
    }
}
