use super::*;
use crate::types::Type;

/// Parse an optional generic parameter list `<T, U>`. Returns the names and
/// the index just after `>`, or an empty list and `start` when there is none.
pub(crate) fn parse_type_params(
    tokens: &[Token],
    start: usize,
    line: usize,
) -> Result<(Vec<String>, usize), String> {
    let is_lt = matches!(tokens.get(start).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == "<");
    if !is_lt {
        return Ok((Vec::new(), start));
    }
    let mut names = Vec::new();
    let mut i = start + 1;
    while i < tokens.len() {
        match &tokens[i].tok {
            Tok::Ident(s) => {
                names.push(s.clone());
                i += 1;
            }
            Tok::Cmp(s) if s == ">" => {
                if names.is_empty() {
                    return Err(eng_block_form_err(line));
                }
                return Ok((names, i + 1));
            }
            Tok::Comma => {
                i += 1;
            }
            _ => return Err(eng_block_form_err(line)),
        }
    }
    Err(eng_block_form_err(line))
}

/// `fn <name>([<param> [:<type>], ...]) [-> <type> | : <type>] { ... }`
pub(crate) fn parse_eng_fn(tokens: &[Token], line: usize) -> Result<Stmt, String> {
    if tokens.len() < 3 || !matches!(tokens[1].tok, Tok::Ident(_)) {
        return Err(eng_block_form_err(line));
    }
    let name = match &tokens[1].tok {
        Tok::Ident(s) => s.clone(),
        _ => unreachable!(),
    };
    let (type_params, open) = parse_type_params(tokens, 2, line)
        .map_err(|_| eng_block_form_err(line))?;
    let _type_guard = push_type_params(type_params.clone());
    if !matches!(tokens.get(open).map(|t| &t.tok), Some(Tok::LParen)) {
        return Err(eng_block_form_err(line));
    }
    let params_close = find_close(tokens, open, line).map_err(|_| eng_block_form_err(line))?;
    let (params, param_types, defaults) =
        parse_eng_fn_sig(&tokens[open + 1..params_close], line)?;

    let mut cursor = params_close + 1;
    // Optional return-type annotation, spelled `-> <type>` or `:<type>`.
    // TS-1 records the type; the type checker enforces it in TS-2.
    let has_ret_annotation = if cursor < tokens.len() {
        let arrow = matches!(tokens[cursor].tok, Tok::Op('-'))
            && matches!(tokens.get(cursor + 1).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == ">");
        if arrow {
            cursor += 2;
            true
        } else if matches!(tokens[cursor].tok, Tok::Colon) {
            cursor += 1;
            true
        } else {
            false
        }
    } else {
        false
    };
    let mut return_type = None;
    if has_ret_annotation {
        let (ty, next) = parse_type_at(tokens, cursor, line)?;
        return_type = Some(ty);
        cursor = next;
    }

    if !matches!(tokens.get(cursor).map(|t| &t.tok), Some(Tok::LBrace)) {
        return Err(eng_block_form_err(line));
    }
    let (body_tokens, after) = take_brace_block(tokens, cursor, line)?;
    if after != tokens.len() {
        return Err(eng_block_form_err(line));
    }
    Ok(Stmt::FuncDef {
        name,
        type_params,
        params,
        param_types,
        return_type,
        defaults,
        body: parse_block(body_tokens)?,
        line,
    })
}

/// Parse an eng `fn` parameter list with its optional type annotations and
/// defaults: `p1, p2 = 1, p :int, xs :list<int>`.
///
/// A parameter is a name, optionally annotated `: <type>`, optionally given
/// a default value with `=`. Defaults have to be the trailing parameters, so
/// a call may leave them off from the right -- `fn greet(name, punct = "!")`
/// takes one argument or two.
pub(crate) fn parse_eng_fn_sig(
    tokens: &[Token],
    line: usize,
) -> Result<(Vec<String>, Vec<Option<Type>>, Vec<Option<Expr>>), String> {
    if tokens.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    let mut names = Vec::new();
    let mut types = Vec::new();
    let mut defaults: Vec<Option<Expr>> = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let name = match tokens.get(i).map(|t| &t.tok) {
            Some(Tok::Ident(s)) => s.clone(),
            _ => return Err(eng_block_form_err(line)),
        };
        i += 1;

        let mut ty = None;
        if matches!(tokens.get(i).map(|t| &t.tok), Some(Tok::Colon)) {
            i += 1;
            let (parsed, next) = parse_type_at(tokens, i, line)?;
            ty = Some(parsed);
            i = next;
        }

        let mut default = None;
        if matches!(tokens.get(i).map(|t| &t.tok), Some(Tok::Assign)) {
            i += 1;
            let start = i;
            let mut depth = 0i32;
            while i < tokens.len() {
                let at_top = depth == 0;
                match &tokens[i].tok {
                    Tok::LParen | Tok::LBracket | Tok::LBrace => depth += 1,
                    Tok::RParen | Tok::RBracket | Tok::RBrace => depth -= 1,
                    Tok::Comma if at_top => break,
                    _ => {}
                }
                i += 1;
            }
            let expr_tokens = &tokens[start..i];
            if expr_tokens.is_empty() {
                return Err(eng_block_form_err(line));
            }
            default = Some(parse_expr(expr_tokens, line).map_err(|_| eng_block_form_err(line))?);
        }

        // A default before a parameter that has none could never be filled
        // by a positional argument, so it is a syntax error.
        if default.is_none() && defaults.iter().any(|d| d.is_some()) {
            return Err(eng_block_form_err(line));
        }
        names.push(name);
        types.push(ty);
        defaults.push(default);

        if i < tokens.len() {
            if !matches!(tokens[i].tok, Tok::Comma) {
                return Err(eng_block_form_err(line));
            }
            i += 1;
            if i >= tokens.len() {
                return Err(eng_block_form_err(line));
            }
        }
    }
    Ok((names, types, defaults))
}

/// Parse an optional `-> <type>` at the start of a function body's token
/// slice (Myanmar `... ဖြင့် -> int <body>`).
fn parse_leading_return_type<'a>(
    tokens: &'a [Token],
    line: usize,
) -> Result<(Option<Type>, &'a [Token]), String> {
    let arrow = matches!(tokens.first().map(|t| &t.tok), Some(Tok::Op('-')))
        && matches!(tokens.get(1).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == ">");
    if arrow {
        let (ty, next) = parse_type_at(tokens, 2, line)?;
        Ok((Some(ty), &tokens[next..]))
    } else {
        Ok((None, tokens))
    }
}

/// Parse a function definition. `inner` is everything between the leading
/// "အလုပ်" (already stripped by the caller) and the trailing "ပြီး" (also
/// already stripped). Forms:
///   - no-argument short form: "<fn name> သည် <body...>"
///   - with parameters:        "<fn name>(<params>) ဖြင့် <body...>"
///   - with parameters:        "<fn name> အတွက် <params> ဖြင့် <body...>"
/// An optional `-> <type>` after the parameter list is the return type, and a
/// parameter may carry `: <type>`.
pub(crate) fn parse_func_def(inner: &[Token], line: usize) -> Result<Stmt, String> {
    if inner.is_empty() {
        return Err(func_missing_name_err(line));
    }
    let name = match &inner[0].tok {
        Tok::Ident(s) => s.clone(),
        _ => return Err(func_missing_name_err(line)),
    };

    let mut rest = &inner[1..];
    let type_params = if matches!(rest.first().map(|t| &t.tok), Some(Tok::Cmp(s)) if s == "<") {
        let (tp, next) = parse_type_params(rest, 0, line).map_err(|_| func_bad_param_err(line))?;
        rest = &rest[next..];
        tp
    } else {
        Vec::new()
    };
    let _type_guard = push_type_params(type_params.clone());

    // No-argument short form: "<fn name> သည် <body...>"
    if !rest.is_empty() && ident_eq(&rest[0].tok, KW_ASSIGN) {
        let body_tokens = &rest[1..];
        let body = parse_block(body_tokens)?;
        return Ok(Stmt::FuncDef {
            name,
            type_params,
            params: Vec::new(),
            param_types: Vec::new(),
            return_type: None,
            defaults: Vec::new(),
            body,
            line,
        });
    }

    // Parenthesized parameter list:
    //   "<fn name>() သည် <body...>"      -- no parameters
    //   "<fn name>(<p1>, <p2>) ဖြင့် <body...>"
    // The `()`-style list accepts either header terminator ("သည်" or
    // "ဖြင့်").
    if !rest.is_empty() && matches!(rest[0].tok, Tok::LParen) {
        let close = find_close(rest, 0, line).map_err(|_| func_bad_param_err(line))?;
        let (params, param_types, defaults) = parse_eng_fn_sig(&rest[1..close], line)
            .map_err(|_| func_bad_param_err(line))?;
        let mut term_idx = close + 1;
        let mut return_type = None;
        let arrow = matches!(rest.get(term_idx).map(|t| &t.tok), Some(Tok::Op('-')))
            && matches!(rest.get(term_idx + 1).map(|t| &t.tok), Some(Tok::Cmp(s)) if s == ">");
        let colon = matches!(rest.get(term_idx).map(|t| &t.tok), Some(Tok::Colon));
        if arrow || colon {
            let type_start = term_idx + if arrow { 2 } else { 1 };
            let rel = rest[type_start..]
                .iter()
                .position(|t| ident_eq(&t.tok, KW_ASSIGN) || ident_eq(&t.tok, KW_BY))
                .ok_or_else(|| func_missing_by_err(line))?;
            return_type = Some(
                parse_type_tokens(&rest[type_start..type_start + rel], line)
                    .map_err(|_| func_bad_param_err(line))?,
            );
            term_idx = type_start + rel;
        }
        let terminated = matches!(
            rest.get(term_idx).map(|t| &t.tok),
            Some(t) if ident_eq(t, KW_ASSIGN) || ident_eq(t, KW_BY)
        );
        if !terminated {
            return Err(func_missing_by_err(line));
        }
        let body = parse_block(&rest[term_idx + 1..])?;
        return Ok(Stmt::FuncDef {
            name,
            type_params,
            params,
            param_types,
            return_type,
            defaults,
            body,
            line,
        });
    }

    let by_idx = find_kw_top_level(rest, KW_BY).ok_or_else(|| func_missing_by_err(line))?;
    let header_tokens = &rest[..by_idx];

    let (params, param_types, defaults) = if header_tokens.is_empty() {
        (Vec::new(), Vec::new(), Vec::new())
    } else if ident_eq(&header_tokens[0].tok, KW_FOR) {
        let name_tokens = &header_tokens[1..];
        if name_tokens.is_empty() {
            return Err(func_bad_param_err(line));
        }
        parse_eng_fn_sig(name_tokens, line).map_err(|_| func_bad_param_err(line))?
    } else {
        return Err(func_bad_param_err(line));
    };

    let body_tokens = &rest[by_idx + 1..];
    let (return_type, body_tokens) = parse_leading_return_type(body_tokens, line)?;
    let body = parse_block(body_tokens)?;

    Ok(Stmt::FuncDef {
        name,
        type_params,
        params,
        param_types,
        return_type,
        defaults,
        body,
        line,
    })
}
