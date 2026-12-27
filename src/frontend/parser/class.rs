use super::*;

/// Parse a class definition. `inner` is everything between the leading
/// "ပုံသေ" (already stripped by the caller) and the trailing "ပြီး" (also
/// already stripped). The header is the class name, an optional parenthesized
/// constructor parameter list, and a terminator bit ("သည်" or '။'):
///   - "<class name> သည် <method definitions...>"              (no arguments)
///   - "<class name>။ <method definitions...>"                  (older form)
///   - "<class name>(<p1>, <p2>) သည် <method definitions...>"  (constructor params)
///   - "<class name>() သည် <method definitions...>"             (explicitly none)
/// The parenthesized form declares the constructor's parameters up front. The
/// first method in the body is still the constructor and runs with those
/// parameters bound, so it must not declare parameters of its own.
pub(crate) fn parse_class_def(inner: &[Token], line: usize) -> Result<Stmt, String> {
    if inner.is_empty() {
        return Err(class_missing_name_err(line));
    }
    let name = match &inner[0].tok {
        Tok::Ident(s) => s.clone(),
        _ => return Err(class_missing_name_err(line)),
    };

    let rest = &inner[1..];

    // New/preferred header: "<class name>(<p1>, <p2>) သည်". The list accepts
    // either terminator ("သည်" after `()`, or '။' for symmetry with the
    // argument-less form).
    let (params, param_types, body_tokens) = if !rest.is_empty() && matches!(rest[0].tok, Tok::LParen) {
        let close = find_close(rest, 0, line).map_err(|_| class_bad_param_err(line))?;
        let param_tokens = &rest[1..close];
        let (params, param_types, defaults) = parse_eng_fn_sig(param_tokens, line)
            .map_err(|_| class_bad_param_err(line))?;
        if defaults.iter().any(Option::is_some) {
            return Err(class_bad_param_err(line));
        }
        let term_idx = close + 1;
        let terminated = rest
            .get(term_idx)
            .is_some_and(|t| ident_eq(&t.tok, KW_ASSIGN) || matches!(t.tok, Tok::End));
        if !terminated {
            return Err(class_missing_period_err(line));
        }
        (Some(params), Some(param_types), &rest[term_idx + 1..])
    } else {
        // Argument-less header: "<name> သည် ..." / "<name>။ ...".
        if rest.is_empty() {
            return Err(class_missing_period_err(line));
        }
        if !(matches!(rest[0].tok, Tok::End) || ident_eq(&rest[0].tok, KW_ASSIGN)) {
            return Err(class_missing_period_err(line));
        }
        (None, None, &rest[1..])
    };

    let body = parse_block(body_tokens)?;

    for s in &body {
        if !matches!(s, Stmt::FuncDef { .. }) {
            return Err(class_body_not_method_err(line));
        }
    }
    if body.is_empty() {
        return Err(class_missing_constructor_err(line, &name));
    }

    Ok(Stmt::ClassDef {
        name,
        params,
        param_types,
        body,
        line,
    })
}

/// Parse an eng enum declaration:
/// `enum Name { Variant, Variant(Type, ...) }`.
pub(crate) fn parse_eng_enum(tokens: &[Token], line: usize) -> Result<Stmt, String> {
    if tokens.len() < 4
        || !ident_eq(&tokens[0].tok, ENG_ENUM)
        || !matches!(tokens[1].tok, Tok::Ident(_))
        || !matches!(tokens[2].tok, Tok::LBrace)
    {
        return Err(eng_block_form_err(line));
    }
    let name = match &tokens[1].tok {
        Tok::Ident(s) => s.clone(),
        _ => unreachable!(),
    };
    let close = find_close(tokens, 2, line).map_err(|_| eng_block_form_err(line))?;
    let mut end = close + 1;
    if matches!(tokens.get(end).map(|t| &t.tok), Some(Tok::Semicolon)) {
        end += 1;
    }
    if end != tokens.len() {
        return Err(eng_block_form_err(line));
    }
    let variants = parse_enum_variants(&tokens[3..close], line)?;
    Ok(Stmt::EnumDef {
        name,
        variants,
        line,
    })
}

/// Parse a Myanmar enum declaration, with the leading `အမျိုးအစား` and
/// trailing `ပြီး` already stripped by the caller:
/// `Name သည် Variant, Variant(Type, ...)`.
pub(crate) fn parse_my_enum_def(inner: &[Token], line: usize) -> Result<Stmt, String> {
    if inner.len() < 2 {
        return Err(generic_syntax_err(line));
    }
    let name = match &inner[0].tok {
        Tok::Ident(s) => s.clone(),
        _ => return Err(generic_syntax_err(line)),
    };
    if !ident_eq(&inner[1].tok, KW_ASSIGN) {
        return Err(generic_syntax_err(line));
    }
    let mut rest = &inner[2..];
    if rest.first().is_some_and(|t| matches!(t.tok, Tok::LBrace))
        && rest.last().is_some_and(|t| matches!(t.tok, Tok::RBrace))
    {
        rest = &rest[1..rest.len() - 1];
    }
    let variants = parse_enum_variants(rest, line)?;
    Ok(Stmt::EnumDef {
        name,
        variants,
        line,
    })
}

/// Comma-separated variants: `Red`, `Circle(float)`, `Rect(float, int)`.
fn parse_enum_variants(tokens: &[Token], line: usize) -> Result<Vec<EnumVariant>, String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }
    let mut variants = Vec::new();
    for part in split_top_level(tokens, |t| matches!(t, Tok::Comma)) {
        let name = match part.first().map(|t| &t.tok) {
            Some(Tok::Ident(s)) => s.clone(),
            _ => return Err(generic_syntax_err(line)),
        };
        let payload = if part.len() == 1 {
            Vec::new()
        } else {
            if !matches!(part.get(1).map(|t| &t.tok), Some(Tok::LParen)) {
                return Err(generic_syntax_err(line));
            }
            let close = find_close(part, 1, line).map_err(|_| generic_syntax_err(line))?;
            if close + 1 != part.len() {
                return Err(generic_syntax_err(line));
            }
            let mut types = Vec::new();
            let inner = &part[2..close];
            if !inner.is_empty() {
                for payload_part in split_top_level(inner, |t| matches!(t, Tok::Comma)) {
                    types.push(parse_type_tokens(payload_part, line)?);
                }
            }
            types
        };
        if variants.iter().any(|v: &EnumVariant| v.name == name) {
            return Err(generic_syntax_err(line));
        }
        variants.push(EnumVariant { name, payload });
    }
    if variants.is_empty() {
        return Err(generic_syntax_err(line));
    }
    Ok(variants)
}
