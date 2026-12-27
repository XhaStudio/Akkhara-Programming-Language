//! `akk lsp` — a minimal Language Server Protocol server over stdio.
//!
//! Supports `initialize`, `initialized`, `textDocument/didOpen`,
//! `textDocument/didChange`, `textDocument/hover`, `textDocument/definition`,
//! `shutdown` and `exit`. It publishes diagnostics produced by the lexer,
//! parser and type checker for each open document.

use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};

use crate::cli::{lexer, parser};
use crate::sema::warnings;
use crate::types::check;

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Str(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        if let Json::Object(pairs) = self {
            for (k, v) in pairs {
                if k == key {
                    return Some(v);
                }
            }
        }
        None
    }

    fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }

    fn to_string(&self) -> String {
        match self {
            Json::Null => "null".to_string(),
            Json::Bool(b) => b.to_string(),
            Json::Number(n) => {
                if n.fract() == 0.0 {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            Json::Str(s) => format!("\"{}\"", escape(s)),
            Json::Array(items) => {
                let parts: Vec<String> = items.iter().map(Json::to_string).collect();
                format!("[{}]", parts.join(","))
            }
            Json::Object(pairs) => {
                let parts: Vec<String> = pairs
                    .iter()
                    .map(|(k, v)| format!("\"{}\":{}", escape(k), v.to_string()))
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

struct Parser {
    bytes: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(s: &str) -> Self {
        Parser {
            bytes: s.chars().collect(),
            pos: 0,
        }
    }

    fn parse(&mut self) -> Option<Json> {
        self.skip_ws();
        let v = self.parse_value()?;
        self.skip_ws();
        Some(v)
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self) -> Option<Json> {
        self.skip_ws();
        if self.pos >= self.bytes.len() {
            return None;
        }
        match self.bytes[self.pos] {
            'n' => {
                if self.consume("null") {
                    Some(Json::Null)
                } else {
                    None
                }
            }
            't' => {
                if self.consume("true") {
                    Some(Json::Bool(true))
                } else {
                    None
                }
            }
            'f' => {
                if self.consume("false") {
                    Some(Json::Bool(false))
                } else {
                    None
                }
            }
            '"' => {
                let s = self.parse_string()?;
                Some(Json::Str(s))
            }
            '[' => self.parse_array(),
            '{' => self.parse_object(),
            _ => self.parse_number(),
        }
    }

    fn consume(&mut self, word: &str) -> bool {
        let chars: Vec<char> = word.chars().collect();
        if self.pos + chars.len() <= self.bytes.len()
            && self.bytes[self.pos..self.pos + chars.len()] == chars
        {
            self.pos += chars.len();
            true
        } else {
            false
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.bytes.get(self.pos) != Some(&'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let c = self.bytes[self.pos];
            self.pos += 1;
            match c {
                '"' => return Some(out),
                '\\' => {
                    if self.pos >= self.bytes.len() {
                        return None;
                    }
                    let e = self.bytes[self.pos];
                    self.pos += 1;
                    match e {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'u' => {
                            if self.pos + 4 > self.bytes.len() {
                                return None;
                            }
                            let hex: String = self.bytes[self.pos..self.pos + 4].iter().collect();
                            self.pos += 4;
                            if let Ok(code) = u32::from_str_radix(&hex, 16) {
                                if let Some(ch) = char::from_u32(code) {
                                    out.push(ch);
                                }
                            } else {
                                return None;
                            }
                        }
                        _ => return None,
                    }
                }
                c => out.push(c),
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<Json> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit()
                || self.bytes[self.pos] == '.'
                || self.bytes[self.pos] == '-'
                || self.bytes[self.pos] == '+'
                || self.bytes[self.pos] == 'e'
                || self.bytes[self.pos] == 'E')
        {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        let text: String = self.bytes[start..self.pos].iter().collect();
        text.parse::<f64>().ok().map(Json::Number)
    }

    fn parse_array(&mut self) -> Option<Json> {
        if self.bytes.get(self.pos) != Some(&'[') {
            return None;
        }
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.bytes.get(self.pos) == Some(&']') {
            self.pos += 1;
            return Some(Json::Array(items));
        }
        loop {
            self.skip_ws();
            let v = self.parse_value()?;
            items.push(v);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&',') => self.pos += 1,
                Some(&']') => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(Json::Array(items))
    }

    fn parse_object(&mut self) -> Option<Json> {
        if self.bytes.get(self.pos) != Some(&'{') {
            return None;
        }
        self.pos += 1;
        self.skip_ws();
        let mut pairs = Vec::new();
        if self.bytes.get(self.pos) == Some(&'}') {
            self.pos += 1;
            return Some(Json::Object(pairs));
        }
        loop {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&'"') {
                return None;
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value()?;
            pairs.push((key, val));
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(&',') => self.pos += 1,
                Some(&'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return None,
            }
        }
        Some(Json::Object(pairs))
    }
}

fn parse_json(s: &str) -> Option<Json> {
    Parser::new(s).parse()
}

fn send_response(stdout: &mut impl Write, id: &Json, result: Json) {
    let body = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id.to_string(),
        result.to_string()
    );
    let _ = write!(stdout, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = stdout.flush();
}

fn send_notification(stdout: &mut impl Write, method: &str, params: Json) {
    let body = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"{}\",\"params\":{}}}",
        method,
        params.to_string()
    );
    let _ = write!(stdout, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = stdout.flush();
}

fn extract_line(msg: &str) -> usize {
    // Akkhara messages contain "လိုင်း <n>".
    if let Some(idx) = msg.find("လိုင်း ") {
        let rest = &msg[idx + "လိုင်း ".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<usize>() {
            if n > 0 {
                return n - 1;
            }
        }
    }
    0
}

fn diagnostics_for(text: &str) -> Vec<Json> {
    let mut out = Vec::new();
    // Lex.
    let tokens = match lexer::lex(text) {
        Ok(t) => t,
        Err(e) => {
            let line = extract_line(&e);
            out.push(Json::Object(vec![
                ("range".to_string(), range_obj(line)),
                ("severity".to_string(), Json::Number(1.0)),
                ("message".to_string(), Json::Str(e)),
            ]));
            return out;
        }
    };
    // Parse.
    let stmts = match parser::parse(&tokens) {
        Ok(s) => s,
        Err(e) => {
            let line = extract_line(&e);
            out.push(Json::Object(vec![
                ("range".to_string(), range_obj(line)),
                ("severity".to_string(), Json::Number(1.0)),
                ("message".to_string(), Json::Str(e)),
            ]));
            return out;
        }
    };
    // Type check.
    let errors = check::check_program(&stmts);
    for e in errors {
        let line = extract_line(&e);
        out.push(Json::Object(vec![
            ("range".to_string(), range_obj(line)),
            ("severity".to_string(), Json::Number(1.0)),
            ("message".to_string(), Json::Str(e)),
        ]));
    }
    // Static warnings.
    let warns = warnings::check_program(&stmts, &|_| None);
    for w in warns {
        let line = extract_line(&w);
        out.push(Json::Object(vec![
            ("range".to_string(), range_obj(line)),
            ("severity".to_string(), Json::Number(2.0)),
            ("message".to_string(), Json::Str(w)),
        ]));
    }
    out
}

fn range_obj(line: usize) -> Json {
    Json::Object(vec![
        (
            "start".to_string(),
            Json::Object(vec![
                ("line".to_string(), Json::Number(line as f64)),
                ("character".to_string(), Json::Number(0.0)),
            ]),
        ),
        (
            "end".to_string(),
            Json::Object(vec![
                ("line".to_string(), Json::Number(line as f64)),
                ("character".to_string(), Json::Number(0.0)),
            ]),
        ),
    ])
}

pub fn cmd_lsp() {
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut docs: HashMap<String, String> = HashMap::new();

    loop {
        // Read headers.
        let mut content_length: usize = 0;
        let mut header_line = String::new();
        // Read until blank line.
        loop {
            header_line.clear();
            match reader.read_line(&mut header_line) {
                Ok(0) => return, // EOF
                Ok(_) => {}
                Err(_) => return,
            }
            let trimmed = header_line.trim_end_matches(['\r', '\n']);
            if trimmed.is_empty() {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
                if let Ok(n) = rest.trim().parse::<usize>() {
                    content_length = n;
                }
            }
        }
        if content_length == 0 {
            continue;
        }
        // Read body.
        let mut buf = vec![0u8; content_length];
        if reader.read_exact(&mut buf).is_err() {
            return;
        }
        let body = String::from_utf8_lossy(&buf);
        let msg = match parse_json(&body) {
            Some(m) => m,
            None => continue, // malformed JSON: ignore, don't crash
        };

        let method = msg.get("method").and_then(Json::as_str).unwrap_or("");
        let id = msg.get("id").cloned().unwrap_or(Json::Null);

        match method {
            "initialize" => {
                let result = Json::Object(vec![
                    (
                        "capabilities".to_string(),
                        Json::Object(vec![
                            (
                                "textDocumentSync".to_string(),
                                Json::Number(1.0),
                            ),
                            ("hoverProvider".to_string(), Json::Bool(true)),
                            ("definitionProvider".to_string(), Json::Bool(true)),
                            (
                                "completionProvider".to_string(),
                                Json::Object(vec![(
                                    "triggerCharacters".to_string(),
                                    Json::Array(vec![Json::Str(".".to_string())]),
                                )]),
                            ),
                        ]),
                    ),
                ]);
                if id != Json::Null {
                    send_response(&mut stdout, &id, result);
                }
            }
            "initialized" => {}
            "textDocument/didOpen" => {
                if let Some(params) = msg.get("params") {
                    if let Some(td) = params.get("textDocument") {
                        let uri = td.get("uri").and_then(Json::as_str).unwrap_or("").to_string();
                        let text = td.get("text").and_then(Json::as_str).unwrap_or("").to_string();
                        docs.insert(uri.clone(), text.clone());
                        publish(&mut stdout, &uri, &text);
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = msg.get("params") {
                    if let Some(td) = params.get("textDocument") {
                        let uri = td.get("uri").and_then(Json::as_str).unwrap_or("").to_string();
                        if let Some(changes) = params.get("contentChanges").and_then(|c| {
                            if let Json::Array(a) = c {
                                Some(a)
                            } else {
                                None
                            }
                        }) {
                            if let Some(last) = changes.last() {
                                if let Some(t) = last.get("text").and_then(Json::as_str) {
                                    docs.insert(uri.clone(), t.to_string());
                                    publish(&mut stdout, &uri, t);
                                }
                            }
                        }
                    }
                }
            }
            "textDocument/hover" => {
                if id != Json::Null {
                    send_response(&mut stdout, &id, Json::Null);
                }
            }
            "textDocument/definition" => {
                if id != Json::Null {
                    send_response(&mut stdout, &id, Json::Null);
                }
            }
            "textDocument/completion" => {
                if id != Json::Null {
                    send_response(&mut stdout, &id, Json::Array(vec![]));
                }
            }
            "shutdown" => {
                if id != Json::Null {
                    send_response(&mut stdout, &id, Json::Null);
                }
            }
            "exit" => {
                return;
            }
            _ => {
                if id != Json::Null {
                    // Method not found.
                    let body = format!(
                        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"method not found\"}}}}",
                        id.to_string()
                    );
                    let _ = write!(stdout, "Content-Length: {}\r\n\r\n{}", body.len(), body);
                    let _ = stdout.flush();
                }
            }
        }
    }
}

fn publish(stdout: &mut impl Write, uri: &str, text: &str) {
    let diags = diagnostics_for(text);
    let params = Json::Object(vec![
        ("uri".to_string(), Json::Str(uri.to_string())),
        ("diagnostics".to_string(), Json::Array(diags)),
    ]);
    send_notification(stdout, "textDocument/publishDiagnostics", params);
}
