//! The Akkhara parser: a token stream becomes `frontend::ast` nodes.
//!
//! The parser works on token slices, not one line at a time: a statement
//! ends at `။` (or `;`), and `split_statements` finds those boundaries at
//! bracket depth 0 before a statement is recognised.

mod class;
mod cond;
mod error;
mod expr;
mod func;
mod pattern;
mod stmt;
mod ty;

pub(crate) use class::*;
pub(crate) use cond::*;
pub(crate) use error::*;
pub(crate) use expr::*;
pub(crate) use func::*;
pub(crate) use pattern::*;
pub(crate) use stmt::*;
pub(crate) use ty::*;

pub(crate) use crate::frontend::ast::*;
pub(crate) use crate::frontend::lexer::keywords_en::*;
pub(crate) use crate::frontend::lexer::keywords_my::*;

use crate::frontend::lexer::{Tok, Token};
use crate::shared::sym::Sym;

/// Is this token the keyword that starts a function definition (`အလုပ်` or
/// its older spelling `လုပ်ငန်း`)?
pub(crate) fn is_func_def_kw(tok: &Tok) -> bool {
    ident_eq(tok, KW_FUNC_DEF) || ident_eq(tok, KW_FUNC_DEF_ALT)
}

/// The self keyword.
pub(crate) fn is_self_kw(tok: &Tok) -> bool {
    ident_eq(tok, KW_SELF)
}

pub(crate) fn math_fn_op(kw: &str) -> Option<char> {
    match kw {
        MATH_FN_INC => Some('+'),
        MATH_FN_DEC => Some('-'),
        MATH_FN_MUL => Some('*'),
        MATH_FN_DIV => Some('/'),
        _ => None,
    }
}

pub(crate) fn loop_fn_op(kw: &str) -> Option<char> {
    match kw {
        LOOP_FN_INC => Some('+'),
        LOOP_FN_DEC => Some('-'),
        LOOP_FN_MUL => Some('*'),
        LOOP_FN_DIV => Some('/'),
        _ => None,
    }
}

/// Is this word one the parser owns as a keyword? A keyword never names a
/// callee, so the reversed call form (`(<args>) <name>`) must not read one as
/// the name: in `x မှာ (1, 2) ဖြစ်၏။` the word after the closing paren ends the
/// declaration, it does not call anything.
pub(crate) fn is_reserved_word(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        KW_ASSIGN,
        KW_ASSIGN_COLLECTION,
        KW_IS,
        KW_PARTICLE,
        KW_DECL,
        KW_PRINT,
        KW_PRINT_ALT,
        KW_INPUT,
        KW_FOR,
        KW_TO,
        KW_CONVERT,
        KW_LOOP_FROM,
        KW_LOOP_EACH,
        KW_LOOP_END,
        KW_BREAK,
        KW_CONTINUE,
        KW_RAISE,
        KW_RAISE_NAME,
        KW_TRY,
        KW_CATCH,
        KW_FINALLY,
        KW_IF,
        KW_ELIF,
        KW_ELIF_ALT,
        KW_ELSE,
        KW_ELSE_ALT,
        KW_THEN_POS,
        KW_THEN_POS_ALT,
        KW_THEN_NEG,
        KW_THEN_NEG_ALT,
        KW_AND,
        KW_OR,
        KW_AND_ALT,
        KW_OR_ALT,
        KW_WHILE,
        KW_WHILE_POS,
        KW_WHILE_POS_ALT,
        KW_WHILE_POS_ALT2,
        KW_WHILE_NEG,
        KW_WHILE_NEG_ALT,
        KW_WHILE_NEG_ALT2,
        KW_FUNC_DEF,
        KW_FUNC_DEF_ALT,
        KW_BY,
        KW_CALL,
        KW_CALL_WITH,
        KW_RETURN,
        KW_CLASS_DEF,
        KW_SELF,
        KW_NEW,
        KW_USE,
        KW_WAIT,
        KW_RANDOM,
        KW_BETWEEN,
        KW_AS,
        KW_OF,
        KW_SEND,
        MATH_FN_INC,
        MATH_FN_DEC,
        MATH_FN_MUL,
        MATH_FN_DIV,
    ];
    RESERVED.iter().any(|kw| *kw == name)
}

/// The conversion functions that replaced the `<value> ကို <type> သို့
/// ပြောင်းပါ။` sentence, keyed by the type that sentence named. Returns both
/// spellings so the removal error can show the one to use instead.
pub(crate) fn convert_hint(type_keyword: &str) -> Option<(&'static str, &'static str)> {
    match type_keyword {
        "ကိန်းပြည့်" | "int" => Some(("ကိန်းပြည့်", "int")),
        "ဒဿမကိန်း" | "ဒဿမ" | "float" => Some(("ဒဿမ", "float")),
        "စာသား" | "စာ" | "str" => Some(("စာ", "str")),
        "ဘူလ်" | "ဘူးလ်" | "bool" => Some(("ဘူးလ်", "bool")),
        "ကိန်း" | "digits" => Some(("ကိန်း", "digits")),
        _ => None,
    }
}

/// Splits a token slice on `,` tokens, but only at paren-nesting depth 0, so
/// a parenthesized group like `(r, random)` stays intact as one part instead
/// of being torn apart by its own inner comma.
pub(crate) fn split_top_level_commas(tokens: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        match t.tok {
            Tok::LParen => depth += 1,
            Tok::RParen => depth -= 1,
            Tok::Comma if depth == 0 => {
                parts.push(&tokens[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&tokens[start..]);
    parts
}

pub(crate) fn ident_eq(tok: &Tok, s: &str) -> bool {
    matches!(tok, Tok::Ident(v) if v == s)
}

/// `ident_eq` for an optional token, for lookahead checks.
pub(crate) fn ident_eq_opt(tok: Option<&Token>, s: &str) -> bool {
    matches!(tok, Some(t) if ident_eq(&t.tok, s))
}

pub(crate) fn is_open(tok: &Tok) -> bool {
    matches!(tok, Tok::LBracket | Tok::LParen | Tok::LBrace)
}

pub(crate) fn is_close(tok: &Tok) -> bool {
    matches!(tok, Tok::RBracket | Tok::RParen | Tok::RBrace)
}

/// Given the index of an opening bracket token, find the index of its
/// matching closing bracket, validating proper nesting along the way.
pub(crate) fn find_close(tokens: &[Token], open_idx: usize, line: usize) -> Result<usize, String> {
    let open_char = match &tokens[open_idx].tok {
        Tok::LBracket => '[',
        Tok::LParen => '(',
        Tok::LBrace => '{',
        _ => unreachable!(),
    };
    let mut stack: Vec<char> = vec![open_char];
    let mut i = open_idx + 1;
    while i < tokens.len() {
        match &tokens[i].tok {
            Tok::LBracket => stack.push('['),
            Tok::LParen => stack.push('('),
            Tok::LBrace => stack.push('{'),
            Tok::RBracket | Tok::RParen | Tok::RBrace => {
                let expected = match &tokens[i].tok {
                    Tok::RBracket => '[',
                    Tok::RParen => '(',
                    Tok::RBrace => '{',
                    _ => unreachable!(),
                };
                match stack.pop() {
                    Some(top) if top == expected => {
                        if stack.is_empty() {
                            return Ok(i);
                        }
                    }
                    _ => return Err(mismatched_bracket_err(tokens[i].line)),
                }
            }
            _ => {}
        }
        i += 1;
    }
    Err(unclosed_bracket_err(line, open_char))
}

/// Split `tokens` at top-level (bracket-depth 0) positions matching `is_delim`.
/// A trailing empty part (from a trailing delimiter, or from a fully-empty
/// input) is dropped so `[]`/`[1,]` behave sensibly.
pub(crate) fn split_top_level<'a>(
    tokens: &'a [Token],
    is_delim: impl Fn(&Tok) -> bool,
) -> Vec<&'a [Token]> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, t) in tokens.iter().enumerate() {
        if is_open(&t.tok) {
            depth += 1;
        } else if is_close(&t.tok) {
            depth -= 1;
        } else if depth == 0 && is_delim(&t.tok) {
            parts.push(&tokens[start..i]);
            start = i + 1;
        }
    }
    parts.push(&tokens[start..]);
    if let Some(last) = parts.last() {
        if last.is_empty() {
            parts.pop();
        }
    }
    parts
}

/// Find the first top-level (bracket-depth 0) index matching `kw`.
/// The index of the first `=` at the statement's own nesting level (not
/// inside `[...]`, `(...)` or `{...}`), or `None`. Recognizes an eng
/// assignment whose left side is an index, e.g. `xs[0] = 1;`.
pub(crate) fn find_top_level_assign(tokens: &[Token]) -> Option<usize> {
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        if is_open(&t.tok) {
            depth += 1;
        } else if is_close(&t.tok) {
            depth -= 1;
        } else if depth == 0 && matches!(t.tok, Tok::Assign) {
            return Some(i);
        }
    }
    None
}

pub(crate) fn find_kw_top_level(tokens: &[Token], kw: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        if is_open(&t.tok) {
            depth += 1;
        } else if is_close(&t.tok) {
            depth -= 1;
        } else if depth == 0 && ident_eq(&t.tok, kw) {
            return Some(i);
        }
    }
    None
}

pub(crate) fn find_kw(tokens: &[Token], kw: &str) -> Option<usize> {
    find_kw_top_level(tokens, kw)
}

/// True if `tokens` is a single balanced `{ ... }` group spanning the whole
/// slice (i.e. the opening brace's matching close is the very last token).
pub(crate) fn is_single_braced_group(tokens: &[Token]) -> bool {
    if tokens.len() < 2 || !matches!(tokens[0].tok, Tok::LBrace) {
        return false;
    }
    if !matches!(tokens.last().unwrap().tok, Tok::RBrace) {
        return false;
    }
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        if is_open(&t.tok) {
            depth += 1;
        } else if is_close(&t.tok) {
            depth -= 1;
            if depth == 0 {
                return i == tokens.len() - 1;
            }
        }
    }
    false
}

/// True if `tokens` is a single balanced `( ... )` group spanning the whole
/// slice (i.e. the opening paren's matching close is the very last token).
pub(crate) fn is_single_paren_group(tokens: &[Token]) -> bool {
    if tokens.len() < 2 || !matches!(tokens[0].tok, Tok::LParen) {
        return false;
    }
    if !matches!(tokens.last().unwrap().tok, Tok::RParen) {
        return false;
    }
    let mut depth = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        if is_open(&t.tok) {
            depth += 1;
        } else if is_close(&t.tok) {
            depth -= 1;
            if depth == 0 {
                return i == tokens.len() - 1;
            }
        }
    }
    false
}

pub(crate) fn has_end(tokens: &[Token]) -> bool {
    matches!(
        tokens.last().map(|t| &t.tok),
        Some(Tok::End) | Some(Tok::LineEnd)
    )
}

/// True when a token cannot end a statement: the next line continues it.
fn continues_line(tok: &Tok) -> bool {
    match tok {
        Tok::Op(_)
        | Tok::Cmp(_)
        | Tok::Assign
        | Tok::Comma
        | Tok::Dot
        | Tok::Colon
        | Tok::Question
        | Tok::Arrow
        | Tok::Pipe
        | Tok::And
        | Tok::Or
        | Tok::Not
        | Tok::LParen
        | Tok::LBracket
        | Tok::LBrace => true,
        Tok::Ident(word) => matches!(
            word.as_str(),
            "သည်"
                | "မှာ"
                | "က"
                | "ကို"
                | "အတွက်"
                | "သို့"
                | "၏"
                | "အဖြစ်"
                | "နှင့်"
                | "ဖြင့်"
                | "အမည်ဖြင့်"
                | "and"
                | "or"
                | "in"
                | "as"
                | "if"
                | "for"
                | "while"
                | "else"
        ),
        _ => false,
    }
}

/// Bookkeeping shared by `split_statements` and `find_first_at_block_level`,
/// so both agree on where a block starts and ends. `depth` counts the nesting
/// levels that a `ပြီး` closes; `pending_header` counts headers whose leading
/// keyword has already opened its level.
///
/// A level is opened by the leading keyword (`အကယ်၍`, `အခြေအနေ`) or, when it
/// is left out, by the header's terminator (`(<cond>) ဖြစ်ရင်`), so exactly
/// one of the two counts it. An else-if / else separator marks the header as
/// pending again, which keeps the next branch's terminator neutral -- every
/// branch belongs to the same level.
pub(crate) fn advance_block_depth(
    tok: &Tok,
    depth: &mut i32,
    pending_header: &mut i32,
    neutral_terminators: bool,
    in_brackets: bool,
) {
    if is_open(tok) {
        *depth += 1;
    } else if is_close(tok) {
        *depth -= 1;
    } else if ident_eq(tok, KW_SWITCH) && !in_brackets {
        // A switch opens its own level, closed by its trailing `ပြီး`;
        // its arms' `ဖြစ်ရင်` terminators are neutral (see below). An
        // expression match `(ရွေးရန် (x) ...)` sits inside brackets and
        // does not open a statement level.
        *depth += 1;
    } else if neutral_terminators && is_cond_terminator(tok) {
        // The `ဖြစ်ရင်` of a parenthesized conditional expression
        // (`(cond ဖြစ်ရင် <then> မဟုတ်ရင် <else>)`) is part of a value, and
        // the `ဖြစ်ရင်` of a switch arm selects a branch -- neither opens a
        // block of its own.
    } else if ident_eq(tok, KW_LOOP_EACH)
        || is_func_def_kw(tok)
        || ident_eq(tok, KW_CLASS_DEF)
        || ident_eq(tok, KW_ENUM_DEF)
        || ident_eq(tok, KW_TRY)
    {
        // for / function / class / try: their headers have no terminator, so
        // the keyword itself opens the level.
        *depth += 1;
    } else if is_cond_opener(tok) {
        *depth += 1;
        *pending_header += 1;
    } else if is_cond_terminator(tok) {
        if *pending_header > 0 {
            *pending_header -= 1;
        } else {
            *depth += 1;
        }
    } else if is_branch_separator(tok) {
        *pending_header += 1;
    } else if ident_eq(tok, KW_LOOP_END) {
        *depth -= 1;
        *pending_header = 0;
    }
}

pub(crate) fn split_statements(tokens: &[Token]) -> Vec<(Vec<Token>, usize)> {
    let mut stmts = Vec::new();
    let mut depth = 0i32;
    let mut pending_header = 0i32;
    let mut start = 0usize;
    // A one-line guard (`(<cond>) ဖြစ်ရင်။ <statement>။`) has no `ပြီး။` of
    // its own: its header opens a level that the guarded statement's own `။`
    // closes. `guard_levels` holds the depth of every open guard, and
    // `guard_headers` says whether that guard's header `။` was consumed.
    let mut guard_levels: Vec<i32> = Vec::new();
    let mut guard_headers: Vec<bool> = Vec::new();
    // Bracket nesting is tracked separately from block nesting: a `ဖြစ်ရင်`
    // inside `( ... )` belongs to a conditional expression, not a block.
    let mut bracket_depth = 0i32;
    // The block depth of every open `ရွေးရန်` switch. Its arms' terminators
    // are neutral, so the level stays open until the switch's own `ပြီး`.
    let mut switch_levels: Vec<i32> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        // A conditional-value declaration (`<name> အတွက် (<cond>) ဖြစ်ရင်
        // <value>။ ...`) holds several `။` but is one statement: take the
        // whole chain as one chunk and step `start` past it.
        if i < start {
            continue;
        }
        if i == start {
            if let Some(chain) = scan_var_if_chain(&tokens[start..]) {
                let end = start + chain.end;
                let line = tokens[start].line;
                stmts.push((tokens[start..=end].to_vec(), line));
                start = end + 1;
                continue;
            }
        }
        // A line break ends a statement when no bracket or block is open and
        // the previous token does not ask for a continuation.
        if i > start
            && t.line > tokens[i - 1].line
            && depth == 0
            && bracket_depth == 0
            && pending_header == 0
            && switch_levels.is_empty()
            && guard_levels.is_empty()
            && !continues_line(&tokens[i - 1].tok)
        {
            let line = tokens[start].line;
            let mut slice = tokens[start..i].to_vec();
            slice.push(Token {
                tok: Tok::LineEnd,
                line: tokens[i - 1].line,
            });
            stmts.push((slice, line));
            start = i;
        }
        let was_close = is_close(&t.tok);
        let neutral_terminators = bracket_depth > 0 || !switch_levels.is_empty();
        // A condition terminator written with its own `။` is a guard header,
        // not a block header: no `ပြီး။` will ever close it.
        if pending_header == 0
            && (is_then_pos(&t.tok) || is_then_neg(&t.tok))
            && matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::End))
        {
            guard_levels.push(depth + 1);
            guard_headers.push(false);
        }
        advance_block_depth(
            &t.tok,
            &mut depth,
            &mut pending_header,
            neutral_terminators,
            bracket_depth > 0,
        );
        if ident_eq(&t.tok, KW_SWITCH) && bracket_depth == 0 {
            switch_levels.push(depth);
        }
        if ident_eq(&t.tok, KW_LOOP_END) {
            while switch_levels.last().is_some_and(|level| *level > depth) {
                switch_levels.pop();
            }
        }
        if is_open(&t.tok) {
            bracket_depth += 1;
        } else if was_close {
            bracket_depth -= 1;
        }
        if was_close {
            // An eng block statement (`if (...) { ... }`, `while (...) {...}`,
            // `fn ... {...}`, `loop {...}`) or a `= loop { ... }` value has no
            // ';' / '။' of its own, so its closing '}' ends the chunk. `else`
            // keeps the same chunk (an if/else chain), and a following ';' is
            // handled by the semicolon rule below.
            if depth == 0
                && matches!(t.tok, Tok::RBrace)
                && (tokens.get(start).map(|t| is_eng_block_keyword(&t.tok)) == Some(true)
                    || chunk_has_loop_block(tokens, start, i))
                && !ident_eq_opt(tokens.get(i + 1), ENG_ELSE)
                && !matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::Semicolon))
                // A '}' immediately followed by '{' cannot end the statement:
                // it closes a set/dict literal in an iterator for loop's
                // header (`for x in {1, 2} { ... }`), and no statement begins
                // with a bare '{'.
                && !matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::LBrace))
            {
                let slice = &tokens[start..=i];
                let line = slice[0].line;
                stmts.push((slice.to_vec(), line));
                start = i + 1;
            }
        } else if matches!(t.tok, Tok::End) {
            if let Some(level) = guard_levels.last().copied() {
                if depth == level {
                    if !guard_headers.last().copied().unwrap_or(true) {
                        // The `။` closing the guard's own header.
                        if let Some(header) = guard_headers.last_mut() {
                            *header = true;
                        }
                    } else {
                        // The guarded statement ends here, and with it the
                        // guard's level -- so its `။` also ends the chunk
                        // when the guard sits at the top level.
                        guard_levels.pop();
                        guard_headers.pop();
                        depth -= 1;
                        if depth == 0 {
                            let slice = &tokens[start..=i];
                            let line = slice[0].line;
                            stmts.push((slice.to_vec(), line));
                            start = i + 1;
                        }
                    }
                    continue;
                }
            }
            if depth == 0 {
                let slice = &tokens[start..=i];
                let line = slice[0].line;
                stmts.push((slice.to_vec(), line));
                start = i + 1;
            }
        } else if depth == 0 && matches!(t.tok, Tok::Semicolon) {
            // The eng library's ';' terminator: ends a statement just like
            // '။' does, so several eng declarations can sit on consecutive
            // lines without merging into one statement chunk.
            let slice = &tokens[start..=i];
            let line = slice[0].line;
            stmts.push((slice.to_vec(), line));
            start = i + 1;
        }
    }
    if start < tokens.len() {
        let slice = &tokens[start..];
        let line = slice[0].line;
        let mut chunk = slice.to_vec();
        if depth == 0 && bracket_depth == 0 && pending_header == 0 {
            chunk.push(Token {
                tok: Tok::LineEnd,
                line: slice.last().map(|t| t.line).unwrap_or(line),
            });
        }
        stmts.push((chunk, line));
    }
    stmts
}

/// True when `tokens[start..=end]` contains an eng `loop {` at bracket depth
/// 0 -- the signature of a `<var> [:<type>] = loop { ... }` declaration, whose
/// closing '}' ends the statement even without a trailing ';'.
pub(crate) fn chunk_has_loop_block(tokens: &[Token], start: usize, end: usize) -> bool {
    let mut depth = 0i32;
    for i in start..=end {
        if is_open(&tokens[i].tok) {
            depth += 1;
        } else if is_close(&tokens[i].tok) {
            depth -= 1;
        } else if depth == 0
            && ident_eq(&tokens[i].tok, ENG_LOOP)
            && matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::LBrace))
        {
            return true;
        }
    }
    false
}

/// Same nesting rules as `split_statements` (brackets + for/if block
/// keywords), but used to locate the first top-level occurrence of one of
/// several target keywords within an if-statement's tokens (branch
/// separators / condition terminators). Returns (index, which kws entry).
pub(crate) fn find_first_at_block_level(tokens: &[Token], kws: &[&str]) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut pending_header = 0i32;
    for (i, t) in tokens.iter().enumerate() {
        if depth == 0 {
            if let Tok::Ident(s) = &t.tok {
                for (ki, kw) in kws.iter().enumerate() {
                    if s == kw {
                        return Some((i, ki));
                    }
                }
            }
        }
        advance_block_depth(&t.tok, &mut depth, &mut pending_header, false, false);
    }
    None
}

/// `မဖြစ်ရင်` / `မဖြစ်လျှင်` written alone on its own line closes an
/// if-chain as the else branch, the same job `မဟုတ်ရင်` does:
///
/// ```text
/// (x > 3) ဖြစ်ရင်
///     "big" ကို ဖော်ပြပါ။
/// မဖြစ်ရင်
///     "small" ကို ဖော်ပြပါ။
/// ပြီး။
/// ```
///
/// The same two words are also the *negative condition terminator* when they
/// close a header (`အခြား (x > 10) မဖြစ်ရင်`), so the rewrite is only made when
/// the word stands first on its line with nothing but the line's `။` after
/// it. Rewriting it to the plain else keyword keeps one branch rule for the
/// statement splitter, the block-level scans and `parse_if_statement`.
pub(crate) fn normalize_bare_else(tokens: &mut [Token]) {
    for i in 0..tokens.len() {
        let (bare, line) = {
            let Token { tok, line } = &tokens[i];
            let Tok::Ident(word) = tok else { continue };
            if word != KW_THEN_NEG && word != KW_THEN_NEG_ALT {
                continue;
            }
            // The bare spelling has no `။` of its own, so "ends the line"
            // means: end of input, the line's own `။`, or the next token is
            // already on a later line.
            let ends_line = match tokens.get(i + 1) {
                None => true,
                Some(next) => matches!(next.tok, Tok::End) || next.line > *line,
            };
            let starts_line = i == 0 || tokens[i - 1].line < *line;
            (ends_line && starts_line, *line)
        };
        if bare {
            tokens[i] = Token {
                tok: Tok::Ident(KW_ELSE_ALT.to_string()),
                line,
            };
        }
    }
}

/// A later `(condition) ဖြစ်ရင်` / `(condition) မဖြစ်ရင်` branch after the
/// first branch of a block if-chain is an else-if even without `အခြား`.
/// Rewrite each such header to the explicit separator form, so the splitter
/// and `parse_if_statement` keep one rule for branches:
///
/// ```text
/// (x > 3) ဖြစ်ရင်
///     "big" ကို ဖော်ပြပါ။
/// (x > 10) ဖြစ်ရင်
///     "huge" ကို ဖော်ပြပါ။
/// မဖြစ်ရင်
///     "small" ကို ဖော်ပြပါ။
/// ပြီး။
/// ```
///
/// Conditional-value chains (`var အတွက် ...`), one-line guards, switch arms,
/// expressions and nested blocks are not block branches of the open chain and
/// are left alone.
/// The first token of the header that `term` closes: the token after the
/// previous statement end or branch header, skipping anything inside brackets.
fn header_start(tokens: &[Token], term: usize) -> usize {
    let mut depth = 0i32;
    for j in (0..term).rev() {
        let tok = &tokens[j].tok;
        if is_close(tok) {
            depth += 1;
        } else if is_open(tok) {
            if depth > 0 {
                depth -= 1;
            }
        } else if depth == 0
            && (matches!(tok, Tok::End | Tok::Semicolon) || is_cond_terminator(tok))
        {
            return j + 1;
        }
    }
    0
}

pub(crate) fn normalize_bare_elif(tokens: &mut Vec<Token>) {
    let mut inserts: Vec<usize> = Vec::new();
    let mut block_depth = 0i32;
    let mut pending_header = 0i32;
    let mut bracket_depth = 0i32;
    let mut switch_levels: Vec<i32> = Vec::new();
    let mut if_levels: Vec<i32> = Vec::new();
    // Each open one-line guard: its block depth and whether its header `။`
    // was already seen.
    let mut guards: Vec<(i32, bool)> = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i].tok.clone();
        if bracket_depth > 0 {
            if is_open(&tok) {
                bracket_depth += 1;
            } else if is_close(&tok) {
                bracket_depth -= 1;
            }
            i += 1;
            continue;
        }
        if is_open(&tok) {
            bracket_depth += 1;
            i += 1;
            continue;
        }
        // A conditional-value chain (`<name> အတွက် ...`) is one statement;
        // step over all of it so its branches are not rewritten.
        if matches!(tok, Tok::Ident(_))
            && tokens
                .get(i + 1)
                .is_some_and(|next| ident_eq(&next.tok, KW_FOR))
        {
            if let Some(chain) = scan_var_if_chain(&tokens[i..]) {
                i += chain.end + 1;
                continue;
            }
        }
        let next_is_end = matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::End));
        if matches!(tok, Tok::End) {
            if let Some((level, header_closed)) = guards.last().copied() {
                if block_depth == level {
                    if header_closed {
                        guards.pop();
                        block_depth -= 1;
                    } else {
                        guards.last_mut().unwrap().1 = true;
                    }
                }
            }
            i += 1;
            continue;
        }
        // A one-line guard `(<cond>) ဖြစ်ရင်။ <statement>။` opens and closes
        // its own level at the guarded statement's `။`; it is not a chain.
        if pending_header == 0
            && (is_then_pos(&tok) || is_then_neg(&tok))
            && next_is_end
        {
            guards.push((block_depth + 1, false));
            block_depth += 1;
            i += 1;
            continue;
        }
        // A bare condition header at the open if-chain's own level is a later
        // branch: insert `အခြား` before its condition tokens.
        if pending_header == 0
            && switch_levels.is_empty()
            && (is_then_pos(&tok) || is_then_neg(&tok))
            && if_levels.last() == Some(&block_depth)
        {
            inserts.push(header_start(tokens, i));
            i += 1;
            continue;
        }
        if ident_eq(&tok, KW_SWITCH) {
            block_depth += 1;
        } else if !switch_levels.is_empty() && is_cond_terminator(&tok) {
        } else if ident_eq(&tok, KW_LOOP_EACH)
            || is_func_def_kw(&tok)
            || ident_eq(&tok, KW_CLASS_DEF)
            || ident_eq(&tok, KW_ENUM_DEF)
            || ident_eq(&tok, KW_TRY)
        {
            block_depth += 1;
        } else if is_cond_opener(&tok) {
            block_depth += 1;
            pending_header += 1;
            if ident_eq(&tok, KW_IF) {
                if_levels.push(block_depth);
            }
        } else if is_cond_terminator(&tok) {
            if pending_header > 0 {
                pending_header -= 1;
            } else {
                block_depth += 1;
                if is_then_pos(&tok) || is_then_neg(&tok) {
                    if_levels.push(block_depth);
                }
            }
        } else if is_branch_separator(&tok) {
            pending_header += 1;
        } else if ident_eq(&tok, KW_LOOP_END) {
            if if_levels.last() == Some(&block_depth) {
                if_levels.pop();
            }
            block_depth -= 1;
            pending_header = 0;
            while switch_levels.last().is_some_and(|level| *level > block_depth) {
                switch_levels.pop();
            }
        }
        if ident_eq(&tok, KW_SWITCH) {
            switch_levels.push(block_depth);
        }
        i += 1;
    }
    if inserts.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(tokens.len() + inserts.len());
    let mut last = 0usize;
    for start in inserts {
        out.extend_from_slice(&tokens[last..start]);
        out.push(Token {
            tok: Tok::Ident(KW_ELIF_ALT.to_string()),
            line: tokens[start].line,
        });
        last = start;
    }
    out.extend_from_slice(&tokens[last..]);
    *tokens = out;
}

/// One problem found in an if-chain by [`check_if_statements`].
struct IfIssue {
    line: usize,
    is_error: bool,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum PendingKind {
    If,
    While,
    Elif,
}

struct PendingHeader {
    kind: PendingKind,
    cond_from: usize,
}

#[derive(Clone)]
struct BranchState {
    line: usize,
    in_body: bool,
    has_command: bool,
}

struct ChainState {
    level: i32,
    seen_cond: bool,
    else_line: Option<usize>,
    else_reported: bool,
    current: BranchState,
}

/// Mark the branch of the innermost open if-chain as having a command when
/// this token belongs to its body at the chain's own block level.
fn mark_branch_command(chains: &mut [ChainState], block_depth: i32) {
    if let Some(chain) = chains.last_mut() {
        if chain.level == block_depth && chain.current.in_body {
            chain.current.has_command = true;
        }
    }
}

fn finalize_branch(issues: &mut Vec<IfIssue>, branch: &BranchState) {
    if branch.in_body && !branch.has_command && branch.line > 0 {
        issues.push(IfIssue {
            line: branch.line,
            is_error: false,
            text: empty_branch_warn(branch.line),
        });
    }
}

/// True when the token before a condition terminator includes a condition:
/// a balanced bracket group or any value token up to the previous statement
/// end, branch separator, opener or closing word.
fn has_condition_before(tokens: &[Token], term: usize) -> bool {
    let mut depth = 0i32;
    let mut found = false;
    let mut j = term;
    while j > 0 {
        j -= 1;
        let tok = &tokens[j].tok;
        if is_close(tok) {
            depth += 1;
            found = true;
        } else if is_open(tok) {
            found = true;
            if depth > 0 {
                depth -= 1;
            } else {
                break;
            }
        } else if depth > 0 {
            found = true;
        } else if matches!(tok, Tok::End | Tok::Semicolon)
            || is_cond_terminator(tok)
            || is_branch_separator(tok)
            || is_cond_opener(tok)
            || ident_eq(tok, KW_LOOP_END)
        {
            break;
        } else {
            found = true;
        }
    }
    found
}

/// Check every block if-chain for the four structural problems:
/// a `ဖြစ်ရင်` with no condition before it (`E097`), an else with no earlier
/// condition branch (`E098`), another branch after an else (`E099`), and a
/// branch with no command (`W009`). Run on the normalised token stream, in
/// source order, so every problem is reported.
fn check_if_statements(tokens: &[Token]) -> Vec<IfIssue> {
    let mut issues: Vec<IfIssue> = Vec::new();
    let mut chains: Vec<ChainState> = Vec::new();
    let mut pending: Vec<PendingHeader> = Vec::new();
    let mut guards: Vec<(i32, bool)> = Vec::new();
    let mut switch_levels: Vec<i32> = Vec::new();
    let mut bracket_depth = 0i32;
    let mut block_depth = 0i32;
    let mut i = 0usize;

    while i < tokens.len() {
        let tok = tokens[i].tok.clone();
        let line = tokens[i].line;
        if bracket_depth > 0 {
            if is_open(&tok) {
                bracket_depth += 1;
            } else if is_close(&tok) {
                bracket_depth -= 1;
            }
            i += 1;
            continue;
        }
        if is_open(&tok) {
            mark_branch_command(&mut chains, block_depth);
            bracket_depth += 1;
            i += 1;
            continue;
        }
        if matches!(tok, Tok::Ident(_))
            && tokens
                .get(i + 1)
                .is_some_and(|next| ident_eq(&next.tok, KW_FOR))
        {
            if let Some(chain) = scan_var_if_chain(&tokens[i..]) {
                mark_branch_command(&mut chains, block_depth);
                i += chain.end + 1;
                continue;
            }
        }
        let next_is_end = matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::End));
        if matches!(tok, Tok::End) {
            if let Some((level, header_closed)) = guards.last().copied() {
                if block_depth == level {
                    if header_closed {
                        guards.pop();
                        block_depth -= 1;
                    } else {
                        guards.last_mut().unwrap().1 = true;
                    }
                }
            }
            i += 1;
            continue;
        }
        // One-line guard: `(<cond>) ဖြစ်ရင်။ <statement>။`
        if pending.is_empty()
            && (is_then_pos(&tok) || is_then_neg(&tok))
            && next_is_end
        {
            if ident_eq(&tok, KW_THEN_POS_ALT) && !has_condition_before(tokens, i) {
                issues.push(IfIssue {
                    line,
                    is_error: true,
                    text: if_no_condition_short_err(line),
                });
            }
            mark_branch_command(&mut chains, block_depth);
            guards.push((block_depth + 1, false));
            block_depth += 1;
            i += 1;
            continue;
        }
        // Branch separator: `သို့မဟုတ်` / `အခြား` (else-if), else keyword.
        if is_elif(&tok) || is_else(&tok) {
            if switch_levels.is_empty() {
                if chains.last().is_some_and(|c| c.level == block_depth) {
                    let prev = chains.last().unwrap().current.clone();
                    finalize_branch(&mut issues, &prev);
                    let chain = chains.last_mut().unwrap();
                    if is_elif(&tok) {
                        if let Some(el) = chain.else_line {
                            if !chain.else_reported {
                                issues.push(IfIssue {
                                    line: el,
                                    is_error: true,
                                    text: branch_after_else_err(el),
                                });
                                chain.else_reported = true;
                            }
                        }
                        chain.current = BranchState {
                            line,
                            in_body: false,
                            has_command: false,
                        };
                        pending.push(PendingHeader {
                            kind: PendingKind::Elif,
                            cond_from: i + 1,
                        });
                    } else {
                        if !chain.seen_cond {
                            issues.push(IfIssue {
                                line,
                                is_error: true,
                                text: else_without_condition_branch_err(line),
                            });
                        }
                        if let Some(el) = chain.else_line {
                            if !chain.else_reported {
                                issues.push(IfIssue {
                                    line: el,
                                    is_error: true,
                                    text: branch_after_else_err(el),
                                });
                                chain.else_reported = true;
                            }
                        } else {
                            chain.else_line = Some(line);
                        }
                        chain.current = BranchState {
                            line,
                            in_body: true,
                            has_command: false,
                        };
                    }
                } else if is_else(&tok) {
                    issues.push(IfIssue {
                        line,
                        is_error: true,
                        text: else_without_condition_branch_err(line),
                    });
                    block_depth += 1;
                    chains.push(ChainState {
                        level: block_depth,
                        seen_cond: false,
                        else_line: Some(line),
                        else_reported: true,
                        current: BranchState {
                            line,
                            in_body: true,
                            has_command: false,
                        },
                    });
                } else {
                    pending.push(PendingHeader {
                        kind: PendingKind::Elif,
                        cond_from: i + 1,
                    });
                }
            }
            i += 1;
            continue;
        }
        // Condition terminators: then/else-if headers and while headers.
        if is_cond_terminator(&tok) {
            if !switch_levels.is_empty() {
                i += 1;
                continue;
            }
            if is_while_terminator(&tok) {
                if pending.pop().is_none() {
                    mark_branch_command(&mut chains, block_depth);
                    block_depth += 1;
                }
                i += 1;
                continue;
            }
            if let Some(p) = pending.pop() {
                match p.kind {
                    PendingKind::While => {}
                    PendingKind::If => {
                        if ident_eq(&tok, KW_THEN_POS_ALT)
                            && tokens[p.cond_from..i].is_empty()
                        {
                            issues.push(IfIssue {
                                line,
                                is_error: true,
                                text: if_no_condition_short_err(line),
                            });
                        }
                        chains.push(ChainState {
                            level: block_depth,
                            seen_cond: true,
                            else_line: None,
                            else_reported: false,
                            current: BranchState {
                                line,
                                in_body: true,
                                has_command: false,
                            },
                        });
                    }
                    PendingKind::Elif => {
                        if ident_eq(&tok, KW_THEN_POS_ALT)
                            && tokens[p.cond_from..i].is_empty()
                        {
                            issues.push(IfIssue {
                                line,
                                is_error: true,
                                text: if_no_condition_short_err(line),
                            });
                        }
                        if chains.last().is_some_and(|c| c.level == block_depth) {
                            let chain = chains.last_mut().unwrap();
                            chain.seen_cond = true;
                            chain.current.in_body = true;
                            chain.current.line = line;
                        }
                    }
                }
                i += 1;
                continue;
            }
            // Bare condition header (short spelling).
            if chains.last().is_some_and(|c| c.level == block_depth) {
                let prev = chains.last().unwrap().current.clone();
                finalize_branch(&mut issues, &prev);
                let chain = chains.last_mut().unwrap();
                if let Some(el) = chain.else_line {
                    if !chain.else_reported {
                        issues.push(IfIssue {
                            line: el,
                            is_error: true,
                            text: branch_after_else_err(el),
                        });
                        chain.else_reported = true;
                    }
                }
                if ident_eq(&tok, KW_THEN_POS_ALT) && !has_condition_before(tokens, i) {
                    issues.push(IfIssue {
                        line,
                        is_error: true,
                        text: if_no_condition_short_err(line),
                    });
                }
                chain.seen_cond = true;
                chain.current = BranchState {
                    line,
                    in_body: true,
                    has_command: false,
                };
            } else {
                if ident_eq(&tok, KW_THEN_POS_ALT) && !has_condition_before(tokens, i) {
                    issues.push(IfIssue {
                        line,
                        is_error: true,
                        text: if_no_condition_short_err(line),
                    });
                }
                mark_branch_command(&mut chains, block_depth);
                block_depth += 1;
                chains.push(ChainState {
                    level: block_depth,
                    seen_cond: true,
                    else_line: None,
                    else_reported: false,
                    current: BranchState {
                        line,
                        in_body: true,
                        has_command: false,
                    },
                });
            }
            i += 1;
            continue;
        }
        if ident_eq(&tok, KW_SWITCH) {
            mark_branch_command(&mut chains, block_depth);
            block_depth += 1;
            switch_levels.push(block_depth);
            i += 1;
            continue;
        }
        if is_cond_opener(&tok) {
            mark_branch_command(&mut chains, block_depth);
            block_depth += 1;
            let kind = if ident_eq(&tok, KW_IF) {
                PendingKind::If
            } else {
                PendingKind::While
            };
            pending.push(PendingHeader {
                kind,
                cond_from: i + 1,
            });
            i += 1;
            continue;
        }
        if ident_eq(&tok, KW_LOOP_EACH)
            || is_func_def_kw(&tok)
            || ident_eq(&tok, KW_CLASS_DEF)
            || ident_eq(&tok, KW_ENUM_DEF)
            || ident_eq(&tok, KW_TRY)
        {
            mark_branch_command(&mut chains, block_depth);
            block_depth += 1;
            i += 1;
            continue;
        }
        if ident_eq(&tok, KW_LOOP_END) {
            if chains.last().is_some_and(|c| c.level == block_depth) {
                let chain = chains.pop().unwrap();
                finalize_branch(&mut issues, &chain.current);
            }
            block_depth -= 1;
            pending.clear();
            while switch_levels.last().is_some_and(|l| *l > block_depth) {
                switch_levels.pop();
            }
            i += 1;
            continue;
        }
        mark_branch_command(&mut chains, block_depth);
        i += 1;
    }
    issues.sort_by_key(|issue| issue.line);
    issues
}

/// Every opening bracket must close with its own kind. Checked before any
/// statement rule sees the tokens, so `(}`, `[)`, `{]` and the like are always
/// reported as `E004` with the line of the closing bracket, whatever construct
/// surrounds them. An opening bracket left without a close is not a mismatch;
/// the rule that reads it reports its own error.
pub(crate) fn check_brackets(tokens: &[Token]) -> Result<(), String> {
    let mut stack: Vec<char> = Vec::new();
    for token in tokens {
        match token.tok {
            Tok::LBracket => stack.push('['),
            Tok::LParen => stack.push('('),
            Tok::LBrace => stack.push('{'),
            Tok::RBracket | Tok::RParen | Tok::RBrace => {
                let wanted = match token.tok {
                    Tok::RBracket => '[',
                    Tok::RParen => '(',
                    _ => '{',
                };
                if stack.pop() != Some(wanted) {
                    return Err(mismatched_bracket_err(token.line));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn parse(tokens: &[Token]) -> Result<Vec<Stmt>, String> {
    check_brackets(tokens)?;
    let mut stmts = Vec::new();
    let mut tokens = tokens.to_vec();
    normalize_bare_else(&mut tokens);
    normalize_bare_elif(&mut tokens);
    let tokens = &tokens[..];
    set_known_types(collect_declared_type_names(tokens));
    let issues = check_if_statements(tokens);
    if issues.iter().any(|issue| issue.is_error) {
        return Err(issues
            .into_iter()
            .map(|issue| issue.text)
            .collect::<Vec<_>>()
            .join("\n"));
    }
    for (stmt_tokens, line) in split_statements(tokens) {
        stmts.push(parse_stmt(&stmt_tokens, line)?);
    }
    Ok(stmts)
}

/// Parse and, when the error names a line that `source` has and a caret can
/// help with, add the source line and the caret under the message (see
/// [`crate::diagnostics::render`]). The CLI compiles through this so the
/// user sees the line the syntax error is on; `parse` stays the source-free
/// form for callers that only need the message.
pub fn parse_source(tokens: &[Token], source: &str) -> Result<Vec<Stmt>, String> {
    parse(tokens).map_err(|message| crate::diagnostics::render::with_snippet(&message, source))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_member_calls_parse_arguments_and_assignment() {
        for (source, arity, assigned) in [
            ("main ၏ print။", 0, false),
            ("main ၏ \"Xhazlan\" ကို print။", 1, false),
            ("main ၏ name ကို print။", 1, false),
            ("main ၏ 1 + 2, len([3, 4]) ကို add။", 2, false),
            ("main ၏ (1, 2) ကို add။", 2, false),
            ("main ၏ {1, 2} ကို add။", 2, false),
            ("main ၏ obj ၏ field ကို print။", 1, false),
            ("result အတွက် lib ၏ 1 ကို work။", 1, true),
            ("result အတွက် lib ၏ now။", 0, true),
            ("\"Xhazlan\" ကို main ၏ print။", 1, false),
            ("result အတွက် 2, 3 ကို main ၏ add။", 2, true),
            ("obj ၏ field ကို lib ၏ show။", 1, false),
            ("result အတွက် (1, 2) ကို lib ၏ work။", 2, true),
        ] {
            let stmts = parse(&crate::frontend::lexer::lex(source).unwrap())
                .unwrap_or_else(|error| panic!("{source}: {error}"));
            let args = match &stmts[0] {
                Stmt::LibCall { args, .. } if !assigned => args,
                Stmt::LibCallAssign { args, name, .. } if assigned && name == "result" => args,
                other => panic!("{source}: unexpected statement {other:?}"),
            };
            assert_eq!(args.len(), arity, "{source}");
        }
    }

    #[test]
    fn short_member_calls_reject_missing_parts() {
        for source in [
            "main ၏",
            "main ၏ ကို print။",
            "main ၏ 1,,2 ကို print။",
            "main ၏ 1 ကို။",
            "main ၏ 1 ကို print extra။",
            "\"x\" ကို main ၏။",
            "\"x\" ကို main ၏ print extra။",
            "result အတွက် ကို main ၏ print။",
        ] {
            assert!(
                parse(&crate::frontend::lexer::lex(source).unwrap()).is_err(),
                "{source}"
            );
        }
    }

    /// `မဖြစ်ရင်` on a line of its own is the chain's else branch, not the
    /// negative terminator of a header.
    #[test]
    fn bare_neg_else_line_closes_an_if_chain() {
        let src = "x သည် 50 ဖြစ်၏။\n\
                   (x > 3) ဖြစ်ရင်\n\
                       \"big\" ကို ဖော်ပြပါ။\n\
                   အခြား (x > 10) မဖြစ်ရင်\n\
                       \"huge\" ကို ဖော်ပြပါ။\n\
                   မဖြစ်ရင်\n\
                       \"small\" ကို ဖော်ပြပါ။\n\
                   ပြီး။\n";
        let stmts =
            parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("the chain parses");
        let Some(Stmt::If { branches }) = stmts.last() else {
            panic!("last statement should be the if chain: {:?}", stmts.last());
        };
        assert_eq!(branches.len(), 3, "positive, else-if and else");
        assert!(branches[0].cond.is_some() && !branches[0].negate);
        assert!(
            branches[1].cond.is_some() && branches[1].negate,
            "the မဖြစ်ရင် header branch"
        );
        assert!(
            branches[2].cond.is_none(),
            "the bare မဖြစ်ရင် line is the else"
        );
        assert_eq!(branches[2].body.len(), 1);
    }

    /// `အဘိဓာန် <name> က <literal>။` declares a dict, and an entry may use
    /// the short `"<key>" က <value>။` spelling inside the braces.
    #[test]
    fn a_typed_dict_declaration_takes_short_entries() {
        let src = "အဘိဓာန် dict က { \"အမည်\" က \"မောင်မောင်\"။ }။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes"))
            .expect("the declaration parses");
        let Some(Stmt::VarDecl { name, value, .. }) = stmts.first() else {
            panic!(
                "first statement should be the dict declaration: {:?}",
                stmts.first()
            );
        };
        assert_eq!(name.to_string(), "dict");
        assert!(
            matches!(value, Expr::DictLit(pairs) if pairs.len() == 1),
            "{value:?}"
        );
    }

    /// The same two words still close a header: `အခြား (c) မဖြစ်ရင်` keeps its
    /// condition and stays a negated branch, and an if-chain without a bare
    /// `မဖြစ်ရင်` line is untouched.
    #[test]
    fn neg_term_inside_a_header_is_not_an_else() {
        let src = "(x > 3) ဖြစ်ရင်\n\
                       \"big\" ကို ဖော်ပြပါ။\n\
                   အခြား (x > 10) မဖြစ်ရင်\n\
                       \"huge\" ကို ဖော်ပြပါ။\n\
                   မဟုတ်ရင်\n\
                       \"small\" ကို ဖော်ပြပါ။\n\
                   ပြီး။\n";
        let stmts =
            parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("the chain parses");
        let Some(Stmt::If { branches }) = stmts.last() else {
            panic!("last statement should be the if chain");
        };
        assert_eq!(branches.len(), 3);
        assert!(branches[1].cond.is_some() && branches[1].negate);
        assert!(branches[2].cond.is_none());
    }

    /// A later `(condition) ဖြစ်ရင်` / `(condition) မဖြစ်ရင်` branch after the
    /// first branch is an else-if even without `အခြား`.
    #[test]
    fn a_later_condition_header_is_an_else_if_without_the_separator() {
        let src = "x သည် 19 ဖြစ်၏။\n\
                   (x >= 18) ဖြစ်ရင်\n\
                       \"adult\" ကို ဖော်ပြပါ။\n\
                   (x <= 0) ဖြစ်ရင်\n\
                       \"wrong\" ကို ဖော်ပြပါ။\n\
                   မဖြစ်ရင်\n\
                       \"young\" ကို ဖော်ပြပါ။\n\
                   ပြီး။\n";
        let stmts =
            parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("the chain parses");
        let Some(Stmt::If { branches }) = stmts.last() else {
            panic!("last statement should be the if chain: {:?}", stmts.last());
        };
        assert_eq!(branches.len(), 3, "positive, else-if and else");
        assert!(branches[0].cond.is_some() && !branches[0].negate);
        assert!(
            branches[1].cond.is_some() && !branches[1].negate,
            "the bare later condition is an else-if"
        );
        assert!(branches[2].cond.is_none(), "the bare မဖြစ်ရင် line is the else");
    }

    /// The same rule keeps a negated later header (`မဖြစ်ရင်`) negated, and a
    /// bare `မဖြစ်ရင်` line after it still means else.
    #[test]
    fn a_negated_later_condition_header_is_an_else_if_not() {
        let src = "x သည် 19 ဖြစ်၏။\n\
                   (x >= 18) မဖြစ်ရင်\n\
                       \"adult\" ကို ဖော်ပြပါ။\n\
                   (x <= 0) မဖြစ်ရင်\n\
                       \"wrong\" ကို ဖော်ပြပါ။\n\
                   မဖြစ်ရင်\n\
                       \"young\" ကို ဖော်ပြပါ။\n\
                   ပြီး။\n";
        let stmts =
            parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("the chain parses");
        let Some(Stmt::If { branches }) = stmts.last() else {
            panic!("last statement should be the if chain: {:?}", stmts.last());
        };
        assert_eq!(branches.len(), 3);
        assert!(branches[0].cond.is_some() && branches[0].negate);
        assert!(
            branches[1].cond.is_some() && branches[1].negate,
            "the later မဖြစ်ရင် header keeps its negation"
        );
        assert!(branches[2].cond.is_none(), "the bare မဖြစ်ရင် line is the else");
    }

    /// `<name> အတွက် (<cond>) ဖြစ်ရင် <value>။ ...` -- a conditional value in a
    /// variable -- parses in every spelling: the plain, the negated, and the
    /// else / else-if chains.
    #[test]
    fn a_conditional_value_in_a_variable_parses_every_spelling() {
        let cases = [
            ("var အတွက် (1 > 0) ဖြစ်ရင် \"a\"။", 1),
            ("var အတွက် (1 > 0) မဖြစ်ရင် \"a\"။", 1),
            ("var အတွက် (1 > 0) ဖြစ်ရင် \"a\"။ မဖြစ်ရင် \"b\"။", 2),
            ("var အတွက် (1 > 0) မဖြစ်ရင် \"a\"။ မဖြစ်ရင် \"b\"။", 2),
            ("var အတွက် (1 > 0) မဖြစ်ရင် \"a\"။ (2 > 0) ဖြစ်ရင် \"b\"။", 2),
            ("var အတွက် (1 > 0) ဖြစ်ရင် \"a\"။(2 > 0) ဖြစ်ရင် \"b\"။", 2),
        ];
        for (src, count) in cases {
            let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes"))
                .unwrap_or_else(|e| panic!("{src} -> {e}"));
            assert_eq!(stmts.len(), 1, "{src}: one statement");
            let Stmt::If { branches } = &stmts[0] else {
                panic!("{src}: not an if chain: {:?}", stmts[0]);
            };
            assert_eq!(branches.len(), count, "{src}");
            for branch in branches {
                let Stmt::VarDecl { name, .. } = &branch.body[0] else {
                    panic!("{src}: a branch does not assign: {:?}", branch.body);
                };
                assert_eq!(name.to_string(), "var", "{src}");
            }
        }
    }

    /// The chain ends at its last `။`; the statement after it is a statement
    /// of its own, not another branch.
    #[test]
    fn a_conditional_value_does_not_swallow_the_next_statement() {
        let src = "var အတွက် (1 > 0) ဖြစ်ရင် \"a\"။\n\
                   \"done\" ကို ဖော်ပြပါ။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        assert_eq!(stmts.len(), 2, "{stmts:?}");
        assert!(matches!(stmts[1], Stmt::Print { .. }), "{:?}", stmts[1]);
    }

    /// The `မဖြစ်ရင်` spelling is the branch's own negation, and the branch
    /// that follows a `။` is an else / else-if of the same chain.
    #[test]
    fn a_negated_branch_keeps_its_condition() {
        let src = "var အတွက် (1 > 0) မဖြစ်ရင် \"a\"။ မဖြစ်ရင် \"b\"။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        let Stmt::If { branches } = &stmts[0] else {
            panic!("expected an if chain: {:?}", stmts[0]);
        };
        assert_eq!(branches.len(), 2);
        assert!(
            branches[0].cond.is_some() && branches[0].negate,
            "မဖြစ်ရင် negates its condition"
        );
        assert!(branches[1].cond.is_none(), "the bare မဖြစ်ရင် is the else");
        assert!(
            matches!(&branches[0].body[0], Stmt::VarDecl { value: Expr::StrLit(..), .. }),
            "{:?}",
            branches[0].body
        );
    }

    /// `<arg>, <arg> ကို <fn>။` calls `<fn>` with the arguments written
    /// before the particle -- the assigning form puts `<var> အတွက်` first.
    #[test]
    fn arguments_before_the_particle_call_a_function() {
        let src = "num က [10, 20]။\n\
                   value အတွက် num[0], num[1] ကို add။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        let Some(Stmt::FuncCallAssign {
            name,
            fn_name,
            args,
            ..
        }) = stmts.last()
        else {
            panic!("last statement should be the call: {:?}", stmts.last());
        };
        assert_eq!(name, "value");
        assert_eq!(fn_name, "add");
        assert_eq!(args.len(), 2);
    }

    /// The call stands on its own too: `num[0], num[1] ကို add။`, and one
    /// argument needs no comma.
    #[test]
    fn an_argument_first_call_stands_on_its_own() {
        let src = "num[0], num[1] ကို add။\nnum[0] ကို add။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        let Some(Stmt::FuncCall { name, args, .. }) = stmts.first() else {
            panic!("first statement should be the call: {:?}", stmts.first());
        };
        assert_eq!(name, "add");
        assert_eq!(args.len(), 2);
        let Some(Stmt::FuncCall { name, args, .. }) = stmts.last() else {
            panic!("last statement should be the call: {:?}", stmts.last());
        };
        assert_eq!(name, "add");
        assert_eq!(args.len(), 1);
    }

    /// The verbs that already end a `... ကို <verb>။` sentence are not
    /// function names: print and input keep their own statements.
    #[test]
    fn the_argument_first_sentence_leaves_print_and_input_alone() {
        let src = "\"hi\" ကို ဖော်ပြပါ။\n\"hi\" ကို ပြပါ။\n\"name\" ကို မေးပါ။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        assert!(matches!(stmts[0], Stmt::Print { .. }));
        assert!(matches!(stmts[1], Stmt::Print { .. }));
        assert!(matches!(stmts[2], Stmt::InputNoAssign { .. }));
    }

    /// A bare `ဖြစ်ရင်` with no condition before it is E097, with the line in
    /// Myanmar digits counted from line 1 including blank lines.
    #[test]
    fn a_short_if_header_without_a_condition_reports_e097() {
        let src = "\"start\" ကို ပြပါ။\n\nဖြစ်ရင်\n\"x\" ကို ပြပါ။\nပြီး။\n";
        let err = parse(&crate::frontend::lexer::lex(src).expect("lexes")).unwrap_err();
        assert_eq!(
            err,
            "E097: လိုင်း ၃ ၌ \"ဖြစ်ရင်\" ရှေ့တွင် condition မရှိပါ။"
        );
    }

    /// An else with no earlier condition branch is E098 and points at the
    /// else line.
    #[test]
    fn an_else_without_a_condition_branch_reports_e098() {
        let src = "\"start\" ကို ပြပါ။\n\nမဖြစ်ရင်\n\"x\" ကို ပြပါ။\nပြီး။\n";
        let err = parse(&crate::frontend::lexer::lex(src).expect("lexes")).unwrap_err();
        assert_eq!(
            err,
            "E098: လိုင်း ၃ ၌ \"မဖြစ်ရင်\" (else) ရှေ့တွင် condition branch မရှိပါ။"
        );
    }

    /// Another branch after the else is E099 and points at the else line, not
    /// the later branch's line.
    #[test]
    fn a_branch_after_else_reports_e099_on_the_else_line() {
        let src = "(၁ > ၀) ဖြစ်ရင်\n\"a\" ကို ပြပါ။\n\nမဖြစ်ရင်\n\"b\" ကို ပြပါ။\n(၁ > ၂) ဖြစ်ရင်\n\"c\" ကို ပြပါ။\nပြီး။\n";
        let err = parse(&crate::frontend::lexer::lex(src).expect("lexes")).unwrap_err();
        assert_eq!(
            err,
            "E099: လိုင်း ၄ ၌ \"မဖြစ်ရင်\" (else) နောက်တွင် branch ထပ်ရှိနေပါသည်။"
        );
    }

    #[test]
    fn typed_annotations_parse_on_variables_functions_and_classes() {
        use crate::types::Type;

        let parse_one = |source: &str| {
            let tokens = crate::frontend::lexer::lex(source).expect("lexes");
            let mut stmts = parse(&tokens).unwrap_or_else(|error| panic!("{source}: {error}"));
            stmts.remove(0)
        };

        // English-style declaration with a generic type.
        let stmt = parse_one("nums : list<int> = [1, 2];\n");
        match stmt {
            Stmt::EngDecl { ty, .. } => {
                assert_eq!(ty, Type::List(Box::new(Type::Int)));
            }
            other => panic!("expected EngDecl, got {other:?}"),
        }

        // Myanmar declaration with a type annotation, and the plain form.
        let stmt = parse_one("xs သည် list<int> [1, 2] ဖြစ်၏။\n");
        match stmt {
            Stmt::VarDecl {
                annotation: Some(ty),
                ..
            } => assert_eq!(ty, Type::List(Box::new(Type::Int))),
            other => panic!("expected annotated VarDecl, got {other:?}"),
        }
        let stmt = parse_one("plain သည် 7 ဖြစ်၏။\n");
        match stmt {
            Stmt::VarDecl { annotation, .. } => assert!(annotation.is_none()),
            other => panic!("expected plain VarDecl, got {other:?}"),
        }

        // English function: typed params, default and a generic return type.
        let stmt = parse_one(
            "fn f(xs : list<int>, sep : str = \"!\") -> dict<str, list<int>> { return 0; }\n",
        );
        match stmt {
            Stmt::FuncDef {
                param_types,
                return_type,
                defaults,
                ..
            } => {
                assert_eq!(
                    param_types,
                    vec![
                        Some(Type::List(Box::new(Type::Int))),
                        Some(Type::Str)
                    ]
                );
                assert_eq!(
                    return_type,
                    Some(Type::Dict(
                        Box::new(Type::Str),
                        Box::new(Type::List(Box::new(Type::Int)))
                    ))
                );
                assert!(defaults[1].is_some());
            }
            other => panic!("expected FuncDef, got {other:?}"),
        }

        // Myanmar function with a Myanmar type name and a return arrow.
        let stmt = parse_one(
            "အလုပ် add(a : ကိန်းပြည့်, b : int) -> int သည်\n    a + b\nပြီး။\n",
        );
        match stmt {
            Stmt::FuncDef {
                param_types,
                return_type,
                ..
            } => {
                assert_eq!(param_types, vec![Some(Type::Int), Some(Type::Int)]);
                assert_eq!(return_type, Some(Type::Int));
            }
            other => panic!("expected FuncDef, got {other:?}"),
        }

        // Class constructor parameters can be annotated too.
        let stmt = parse_one(
            "နည်း Point(x : float, y : int) သည်\n    အလုပ် Point သည်\n        အတု x က x။\n    ပြီး။\nပြီး။\n",
        );
        match stmt {
            Stmt::ClassDef {
                params, param_types, ..
            } => {
                assert_eq!(params, Some(vec!["x".to_string(), "y".to_string()]));
                assert_eq!(
                    param_types,
                    Some(vec![Some(Type::Float), Some(Type::Int)])
                );
            }
            other => panic!("expected ClassDef, got {other:?}"),
        }
    }

    #[test]
    fn enums_parse_in_eng_and_myanmar_spellings() {
        let src = "enum Shape { Circle(float), Rect(float, float) }\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        match &stmts[0] {
            Stmt::EnumDef { name, variants, .. } => {
                assert_eq!(name, "Shape");
                assert_eq!(variants.len(), 2);
                assert_eq!(variants[0].name, "Circle");
                assert_eq!(variants[0].payload, vec![crate::types::Type::Float]);
                assert_eq!(variants[1].name, "Rect");
                assert_eq!(
                    variants[1].payload,
                    vec![crate::types::Type::Float, crate::types::Type::Float]
                );
            }
            other => panic!("expected EnumDef, got {other:?}"),
        }
        let src = "အမျိုးအစားခွဲ Color သည် Red, Green ပြီး။\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        match &stmts[0] {
            Stmt::EnumDef { name, variants, .. } => {
                assert_eq!(name, "Color");
                assert_eq!(variants.len(), 2);
                assert_eq!(variants[0].name, "Red");
                assert!(variants[0].payload.is_empty());
                assert_eq!(variants[1].name, "Green");
            }
            other => panic!("expected EnumDef, got {other:?}"),
        }
    }

    #[test]
    fn match_patterns_parse_in_eng_and_myanmar_spellings() {
        let src = "enum Shape { Circle(float), Rect(float, float) }\n          x = 2;\n          match (x) {\n              case 1 | 2: print(\"few\");\n              case [a, b] if (a > 0): print(a);\n              case Shape.Circle(r): print(r);\n              default: print(\"other\");\n          }\n          y = match (x) { 1 => \"one\", _ => \"other\" };\n";
        let stmts = parse(&crate::frontend::lexer::lex(src).expect("lexes")).expect("parses");
        let match_stmt = stmts
            .iter()
            .find(|stmt| matches!(stmt, Stmt::Match { .. }))
            .expect("a match statement");
        let Stmt::Match { arms, .. } = match_stmt else {
            unreachable!()
        };
        assert_eq!(arms.len(), 4);
        assert!(matches!(arms[0].pattern, Pattern::Or(ref alts) if alts.len() == 2));
        assert!(matches!(arms[1].pattern, Pattern::Seq(ref items) if items.len() == 2));
        assert!(arms[1].guard.is_some());
        assert!(matches!(arms[2].pattern, Pattern::Variant { .. }));
        assert!(matches!(arms[3].pattern, Pattern::Wildcard));
        let expr_match = stmts.iter().find_map(|stmt| match stmt {
            Stmt::EngAssign { value: Expr::Match { arms, .. }, .. } => Some(arms),
            _ => None,
        });
        let expr_match = expr_match.expect("match expression");
        assert_eq!(expr_match.len(), 2);

        let my = "x သည် 2 ဖြစ်၏။\n             ရွေးရန် (x)\n                 1 | 2 ဖြစ်ရင် \"few\" ကို ပြပါ။\n                 Shape.Circle(r) (r > 3.0) ဖြစ်ရင် \"big\" ကို ပြပါ။\n                 မူလ \"other\" ကို ပြပါ။\n             ပြီး။\n";
        let stmts = parse(&crate::frontend::lexer::lex(my).expect("lexes")).expect("parses");
        let Some(Stmt::Match { arms, .. }) = stmts.last() else {
            panic!("expected a Myanmar match: {:?}", stmts);
        };
        assert_eq!(arms.len(), 3);
        assert!(matches!(arms[0].pattern, Pattern::Or(_)));
        assert!(matches!(arms[1].pattern, Pattern::Variant { .. }) && arms[1].guard.is_some());
        assert!(matches!(arms[2].pattern, Pattern::Wildcard));

        let my_expr = "y သည် (ရွေးရန် (x) 1 => \"one\", မူလ => \"other\") ဖြစ်၏။\n";
        let stmts = parse(&crate::frontend::lexer::lex(my_expr).expect("lexes")).expect("parses");
        assert!(matches!(
            &stmts[0],
            Stmt::VarDecl { value: Expr::Match { arms, .. }, .. } if arms.len() == 2
        ));
    }

    #[test]
    fn malformed_or_unknown_type_annotations_are_rejected() {
        for (source, code) in [
            ("x : number = 1;\n", "E101"),
            ("x : list<int, str> = [];\n", "E100"),
            ("x : list<> = [];\n", "E100"),
            ("fn f(x : dict<str>) { return 0; }\n", "E100"),
            ("x : list<int = [];\n", "E100"),
        ] {
            let tokens = crate::frontend::lexer::lex(source).expect("lexes");
            let error = parse(&tokens).expect_err(source);
            assert!(error.contains(code), "{source}: {error}");
        }
    }

    /// All problems are reported, one per line, in line-number order: an
    /// error and an empty-branch warning on the same line, then a later error.
    #[test]
    fn if_structure_problems_are_all_reported_in_line_order() {
        let src = "ဖြစ်ရင်\nပြီး။\n\nမဖြစ်ရင်\n\"x\" ကို ပြပါ။\nပြီး။\n";
        let err = parse(&crate::frontend::lexer::lex(src).expect("lexes")).unwrap_err();
        assert_eq!(
            err,
            "E097: လိုင်း ၁ ၌ \"ဖြစ်ရင်\" ရှေ့တွင် condition မရှိပါ။\n\
             W009: လိုင်း ၁ ၏ if statement တွင် လုပ်ဆောင်ရန် command မရှိပါ။\n\
             E098: လိုင်း ၄ ၌ \"မဖြစ်ရင်\" (else) ရှေ့တွင် condition branch မရှိပါ။"
        );
    }

}
