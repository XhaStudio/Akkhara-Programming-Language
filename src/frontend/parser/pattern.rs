//! Pattern parsing for `match` and the extended Myanmar `ရွေးရန်`.
//!
//! Patterns are literals, `_`, variable bindings, enum variants
//! (`Result.Ok(v)`), list/tuple destructuring (`[a, b]` / `(a, b)`) and
//! or-patterns (`a | b`). Guards are `if <cond>` in English statements and
//! `<pattern> (<cond>) ဖြစ်ရင်` in Myanmar.

use super::*;

/// Collect the names a pattern binds, in source order, without duplicates.
pub(crate) fn pattern_bind_names(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Wildcard | Pattern::Literal(_) => {}
        Pattern::Ident(name) => {
            let text = name.to_string();
            if !out.contains(&text) {
                out.push(text);
            }
        }
        Pattern::Variant { args, .. } => {
            for arg in args {
                pattern_bind_names(arg, out);
            }
        }
        Pattern::Seq(items) => {
            for item in items {
                pattern_bind_names(item, out);
            }
        }
        Pattern::Or(alts) => {
            for alt in alts {
                pattern_bind_names(alt, out);
            }
        }
    }
}

fn is_literal_pattern_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Int(_)
        | Expr::Float(_)
        | Expr::StrLit(_, _)
        | Expr::BoolLit(_)
        | Expr::NullLit
        | Expr::NumLit(_) => true,
        Expr::Neg(inner, _) => is_literal_pattern_expr(inner),
        _ => false,
    }
}

/// Parse one pattern (including top-level `|` alternatives).
pub(crate) fn parse_pattern(tokens: &[Token], line: usize) -> Result<Pattern, String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }
    let parts = split_top_level(tokens, |t| matches!(t, Tok::Pipe));
    if parts.len() > 1 {
        let mut alts = Vec::with_capacity(parts.len());
        for part in parts {
            alts.push(parse_single_pattern(part, line)?);
        }
        return Ok(Pattern::Or(alts));
    }
    parse_single_pattern(tokens, line)
}

fn parse_single_pattern(tokens: &[Token], line: usize) -> Result<Pattern, String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }

    // `(...)`: a tuple pattern, or a grouped pattern.
    if is_single_paren_group(tokens) {
        let inner = &tokens[1..tokens.len() - 1];
        if inner.is_empty() {
            return Err(generic_syntax_err(line));
        }
        let parts = split_top_level(inner, |t| matches!(t, Tok::Comma));
        if parts.len() > 1 {
            let mut items = Vec::with_capacity(parts.len());
            for part in parts {
                items.push(parse_pattern(part, line)?);
            }
            return Ok(Pattern::Seq(items));
        }
        return parse_pattern(inner, line);
    }

    // `[a, b]`: list destructuring.
    if matches!(tokens[0].tok, Tok::LBracket) {
        let close = find_close(tokens, 0, line)?;
        if close + 1 != tokens.len() {
            return Err(generic_syntax_err(line));
        }
        let inner = &tokens[1..close];
        if inner.is_empty() {
            return Ok(Pattern::Seq(Vec::new()));
        }
        let parts = split_top_level(inner, |t| matches!(t, Tok::Comma));
        let mut items = Vec::with_capacity(parts.len());
        for part in parts {
            items.push(parse_pattern(part, line)?);
        }
        return Ok(Pattern::Seq(items));
    }

    // `Enum.Variant` / `Enum.Variant(a, b)`.
    if let Tok::Ident(enum_name) = &tokens[0].tok {
        if tokens.len() >= 3 && matches!(tokens[1].tok, Tok::Dot) {
            if let Tok::Ident(variant) = &tokens[2].tok {
                let mut args = Vec::new();
                let mut index = 3;
                if index < tokens.len() && matches!(tokens[index].tok, Tok::LParen) {
                    let close = find_close(tokens, index, line)?;
                    if close + 1 != tokens.len() {
                        return Err(generic_syntax_err(line));
                    }
                    let inner = &tokens[index + 1..close];
                    if !inner.is_empty() {
                        for part in split_top_level(inner, |t| matches!(t, Tok::Comma)) {
                            args.push(parse_pattern(part, line)?);
                        }
                    }
                    index = close + 1;
                }
                if index == tokens.len() {
                    return Ok(Pattern::Variant {
                        enum_name: enum_name.clone(),
                        variant: variant.clone(),
                        args,
                    });
                }
            }
        }
    }

    // A single word: wildcard, binding, boolean/null literal, or reserved
    // `default` treated as wildcard by callers.
    if tokens.len() == 1 {
        if let Tok::Ident(name) = &tokens[0].tok {
            if name == "_" {
                return Ok(Pattern::Wildcard);
            }
            if matches!(
                name.as_str(),
                "true" | "false" | "True" | "False" | "null" | "မှန်" | "မှား" | "ဗလာ"
            ) {
                let expr = parse_expr(tokens, line)?;
                return Ok(Pattern::Literal(expr));
            }
            return Ok(Pattern::Ident(Sym::new(name.clone())));
        }
    }

    // Anything else that reads as a literal expression.
    let expr = parse_expr(tokens, line)?;
    if is_literal_pattern_expr(&expr) {
        Ok(Pattern::Literal(expr))
    } else {
        Err(generic_syntax_err(line))
    }
}

/// Split an English arm header `pattern [if condition]`.
fn split_eng_header(tokens: &[Token], line: usize) -> Result<(Pattern, Option<Expr>), String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }
    if let Some(if_idx) = find_kw_top_level(tokens, ENG_IF) {
        if if_idx == 0 || if_idx + 1 >= tokens.len() {
            return Err(generic_syntax_err(line));
        }
        let pattern = parse_pattern(&tokens[..if_idx], line)?;
        let guard = parse_expr(&tokens[if_idx + 1..], line)?;
        return Ok((pattern, Some(guard)));
    }
    Ok((parse_pattern(tokens, line)?, None))
}

/// Split a Myanmar arm header `pattern [(condition)]` before `ဖြစ်ရင်`.
fn split_my_header(tokens: &[Token], line: usize) -> Result<(Pattern, Option<Expr>), String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }
    if matches!(tokens.last().map(|t| &t.tok), Some(Tok::RParen)) {
        let mut depth = 0i32;
        let mut open = None;
        for index in (0..tokens.len()).rev() {
            match tokens[index].tok {
                Tok::RParen => depth += 1,
                Tok::LParen => {
                    depth -= 1;
                    if depth == 0 {
                        open = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(open) = open {
            if open > 0 {
                let pattern = parse_pattern(&tokens[..open], line)?;
                let guard = parse_expr(&tokens[open..], line)?;
                return Ok((pattern, Some(guard)));
            }
        }
    }
    Ok((parse_pattern(tokens, line)?, None))
}

/// Parse one English expression arm header: optional `case`, pattern, optional
/// `if condition`. `default` is a wildcard.
fn parse_eng_expr_header(tokens: &[Token], line: usize) -> Result<(Pattern, Option<Expr>), String> {
    let mut rest = tokens;
    if rest.first().map(|t| ident_eq(&t.tok, ENG_CASE)) == Some(true) {
        rest = &rest[1..];
    }
    if rest.is_empty() {
        return Err(generic_syntax_err(line));
    }
    if rest.len() == 1 && ident_eq(&rest[0].tok, ENG_DEFAULT) {
        return Ok((Pattern::Wildcard, None));
    }
    split_eng_header(rest, line)
}

/// Parse one Myanmar expression arm header: pattern, optional `(cond)`, or
/// `မူလ` for a wildcard.
fn parse_my_expr_header(tokens: &[Token], line: usize) -> Result<(Pattern, Option<Expr>), String> {
    if tokens.is_empty() {
        return Err(generic_syntax_err(line));
    }
    if tokens.len() == 1 && ident_eq(&tokens[0].tok, KW_SWITCH_DEFAULT) {
        return Ok((Pattern::Wildcard, None));
    }
    split_my_header(tokens, line)
}

/// `match (<subject>) { case <pattern> [if <cond>]: <statements> ... }`.
pub(crate) fn parse_eng_match(tokens: &[Token], line: usize) -> Result<Stmt, String> {
    if !matches!(tokens.get(1).map(|t| &t.tok), Some(Tok::LParen)) {
        return Err(eng_switch_form_err(line));
    }
    let header_close = find_close(tokens, 1, line).map_err(|_| eng_switch_form_err(line))?;
    let subject =
        parse_expr(&tokens[2..header_close], line).map_err(|_| eng_switch_form_err(line))?;
    let brace = header_close + 1;
    if !matches!(tokens.get(brace).map(|t| &t.tok), Some(Tok::LBrace)) {
        return Err(eng_switch_form_err(line));
    }
    let (body_tokens, after) =
        take_brace_block(tokens, brace, line).map_err(|_| eng_switch_form_err(line))?;
    if after != tokens.len() {
        return Err(eng_switch_form_err(line));
    }

    let mut arms: Vec<MatchArm> = Vec::new();
    let mut seen_default = false;
    for (chunk, chunk_line) in split_statements(body_tokens) {
        let is_case = chunk.first().map(|t| ident_eq(&t.tok, ENG_CASE)) == Some(true);
        let is_default = chunk.first().map(|t| ident_eq(&t.tok, ENG_DEFAULT)) == Some(true);
        if !is_case && !is_default {
            let Some(arm) = arms.last_mut() else {
                return Err(eng_switch_form_err(chunk_line));
            };
            arm.body.push(parse_stmt(&chunk, chunk_line)?);
            continue;
        }
        if is_default && seen_default {
            return Err(eng_switch_form_err(chunk_line));
        }
        seen_default |= is_default;
        let rest = &chunk[1..];
        let Some(colon) = top_level_colon(rest) else {
            return Err(eng_switch_form_err(chunk_line));
        };
        let (pattern, guard) = if is_case {
            if colon == 0 {
                return Err(eng_switch_form_err(chunk_line));
            }
            split_eng_header(&rest[..colon], chunk_line)?
        } else {
            if colon != 0 {
                return Err(eng_switch_form_err(chunk_line));
            }
            (Pattern::Wildcard, None)
        };
        let mut body = Vec::new();
        let tail = &rest[colon + 1..];
        if !tail.is_empty() {
            body.push(parse_stmt(tail, chunk_line)?);
        }
        arms.push(MatchArm {
            pattern,
            guard,
            body,
            line: chunk_line,
        });
    }
    if arms.is_empty() {
        return Err(eng_switch_form_err(line));
    }
    Ok(Stmt::Match {
        subject,
        arms,
        line,
    })
}

/// English match used as a value:
/// `match (<subject>) { <pattern> [if <cond>] => <expr>, ... }`.
pub(crate) fn parse_eng_match_expr(
    tokens: &[Token],
    pos: usize,
    line: usize,
) -> Result<(Expr, usize), String> {
    if !matches!(tokens.get(pos + 1).map(|t| &t.tok), Some(Tok::LParen)) {
        return Err(generic_syntax_err(line));
    }
    let header_close = find_close(tokens, pos + 1, line)?;
    let subject = parse_expr(&tokens[pos + 2..header_close], line)?;
    let brace = header_close + 1;
    if !matches!(tokens.get(brace).map(|t| &t.tok), Some(Tok::LBrace)) {
        return Err(generic_syntax_err(line));
    }
    let (body_tokens, after) = take_brace_block(tokens, brace, line)?;
    let mut arms = Vec::new();
    if !body_tokens.is_empty() {
        for part in split_top_level(body_tokens, |t| matches!(t, Tok::Comma)) {
            if part.is_empty() {
                continue;
            }
            let arrow = find_arrow_top_level(part).ok_or_else(|| generic_syntax_err(line))?;
            if arrow == 0 || arrow + 1 >= part.len() {
                return Err(generic_syntax_err(line));
            }
            let arm_line = part[0].line;
            let (pattern, guard) = parse_eng_expr_header(&part[..arrow], arm_line)?;
            let value = parse_expr(&part[arrow + 1..], arm_line)?;
            arms.push(ExprMatchArm {
                pattern,
                guard,
                value,
                line: arm_line,
            });
        }
    }
    if arms.is_empty() {
        return Err(generic_syntax_err(line));
    }
    Ok((
        Expr::Match {
            subject: Box::new(subject),
            arms,
            line,
        },
        after,
    ))
}

/// Myanmar match used as a value:
/// `(ရွေးရန် (<subject>) <pattern> [(<cond>)] => <expr>, ...)`.
pub(crate) fn parse_my_match_expr(
    inner: &[Token],
    after: usize,
    line: usize,
) -> Result<(Expr, usize), String> {
    if inner.len() < 3
        || !ident_eq(&inner[0].tok, KW_SWITCH)
        || !matches!(inner[1].tok, Tok::LParen)
    {
        return Err(generic_syntax_err(line));
    }
    let close = find_close(inner, 1, line)?;
    let subject = parse_expr(&inner[2..close], line)?;
    let mut arms = Vec::new();
    let rest = &inner[close + 1..];
    if !rest.is_empty() {
        for part in split_top_level(rest, |t| matches!(t, Tok::Comma)) {
            if part.is_empty() {
                continue;
            }
            let arrow = find_arrow_top_level(part).ok_or_else(|| generic_syntax_err(line))?;
            if arrow == 0 || arrow + 1 >= part.len() {
                return Err(generic_syntax_err(line));
            }
            let arm_line = part[0].line;
            let (pattern, guard) = parse_my_expr_header(&part[..arrow], arm_line)?;
            let value = parse_expr(&part[arrow + 1..], arm_line)?;
            arms.push(ExprMatchArm {
                pattern,
                guard,
                value,
                line: arm_line,
            });
        }
    }
    if arms.is_empty() {
        return Err(generic_syntax_err(line));
    }
    Ok((
        Expr::Match {
            subject: Box::new(subject),
            arms,
            line,
        },
        after,
    ))
}

fn find_arrow_top_level(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0i32;
    for (index, token) in tokens.iter().enumerate() {
        if is_open(&token.tok) {
            depth += 1;
        } else if is_close(&token.tok) {
            depth -= 1;
        } else if depth == 0 && matches!(token.tok, Tok::Arrow) {
            return Some(index);
        }
    }
    None
}

/// Parse one Myanmar `ရွေးရန်` arm header (pattern + optional guard). A value
/// that is not a valid pattern keeps the old switch meaning: it is evaluated
/// and compared for equality as a literal pattern.
pub(crate) fn parse_my_pattern_header(
    tokens: &[Token],
    line: usize,
) -> Result<(Pattern, Option<Expr>), String> {
    match split_my_header(tokens, line) {
        Ok(result) => Ok(result),
        Err(_) if tokens.last().map(|t| &t.tok).is_some_and(|t| matches!(t, Tok::RParen)) => {
            // Maybe an old equality arm whose value ends in a call/paren.
            let expr = parse_expr(tokens, line)
                .map_err(|_| myanmar_switch_form_err(line))?;
            Ok((Pattern::Literal(expr), None))
        }
        Err(_) => {
            let expr = parse_expr(tokens, line)
                .map_err(|_| myanmar_switch_form_err(line))?;
            Ok((Pattern::Literal(expr), None))
        }
    }
}

/// English switch used as a value:
/// `switch (<subject>) { case <expr>: <expr>  default: <expr> }`.
/// Each arm yields one expression, like a match expression, but the cases are
/// compared by equality instead of by pattern.
pub(crate) fn parse_eng_switch_expr(
    tokens: &[Token],
    pos: usize,
    line: usize,
) -> Result<(Expr, usize), String> {
    if !matches!(tokens.get(pos + 1).map(|t| &t.tok), Some(Tok::LParen)) {
        return Err(eng_switch_form_err(line));
    }
    let header_close = find_close(tokens, pos + 1, line).map_err(|_| eng_switch_form_err(line))?;
    let subject = parse_expr(&tokens[pos + 2..header_close], line)
        .map_err(|_| eng_switch_form_err(line))?;
    let brace = header_close + 1;
    if !matches!(tokens.get(brace).map(|t| &t.tok), Some(Tok::LBrace)) {
        return Err(eng_switch_form_err(line));
    }
    let (body_tokens, after) = take_brace_block(tokens, brace, line)
        .map_err(|_| eng_switch_form_err(line))?;
    // Arms may be separated by newlines, semicolons or written on one line,
    // so split them by their leading `case`/`default` keyword instead of by
    // statement terminators.
    let mut chunks: Vec<Vec<Token>> = Vec::new();
    let mut current: Vec<Token> = Vec::new();
    let mut depth = 0usize;
    for t in body_tokens {
        let starts_arm = depth == 0
            && (ident_eq(&t.tok, ENG_CASE) || ident_eq(&t.tok, ENG_DEFAULT))
            && !current.is_empty();
        if starts_arm {
            chunks.push(std::mem::take(&mut current));
        }
        match t.tok {
            Tok::LBracket | Tok::LParen | Tok::LBrace => depth += 1,
            Tok::RBracket | Tok::RParen | Tok::RBrace => depth = depth.saturating_sub(1),
            _ => {}
        }
        current.push(t.clone());
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    let mut arms: Vec<ExprMatchArm> = Vec::new();
    let mut seen_default = false;
    for chunk in chunks {
        let chunk_line = chunk[0].line;
        let is_case = chunk.first().map(|t| ident_eq(&t.tok, ENG_CASE)) == Some(true);
        let is_default = chunk.first().map(|t| ident_eq(&t.tok, ENG_DEFAULT)) == Some(true);
        if !is_case && !is_default {
            return Err(eng_switch_form_err(chunk_line));
        }
        if is_default && seen_default {
            return Err(eng_switch_form_err(chunk_line));
        }
        seen_default |= is_default;
        let rest = &chunk[1..];
        let Some(colon) = top_level_colon(rest) else {
            return Err(eng_switch_form_err(chunk_line));
        };
        let (pattern, value_tokens) = if is_case {
            if colon == 0 {
                return Err(eng_switch_form_err(chunk_line));
            }
            let case_expr = parse_expr(&rest[..colon], chunk_line)
                .map_err(|_| eng_switch_form_err(chunk_line))?;
            (Pattern::Literal(case_expr), &rest[colon + 1..])
        } else {
            if colon != 0 {
                return Err(eng_switch_form_err(chunk_line));
            }
            (Pattern::Wildcard, &rest[colon + 1..])
        };
        if value_tokens.is_empty() {
            return Err(eng_switch_form_err(chunk_line));
        }
        let value = parse_expr(value_tokens, chunk_line)
            .map_err(|_| eng_switch_form_err(chunk_line))?;
        arms.push(ExprMatchArm {
            pattern,
            guard: None,
            value,
            line: chunk_line,
        });
    }
    if arms.is_empty() {
        return Err(eng_switch_form_err(line));
    }
    Ok((
        Expr::Match {
            subject: Box::new(subject),
            arms,
            line,
        },
        after,
    ))
}
