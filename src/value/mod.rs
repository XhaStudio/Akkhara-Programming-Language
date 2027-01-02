use crate::frontend::parser::Expr;
use indexmap::{IndexMap, IndexSet};
use std::fmt::Write as _;
use std::rc::Rc;

use crate::shared::errors::{
    builtin_error, KIND_BOOL_MM, KIND_FLOAT_MM, KIND_INT_MM, KIND_STR_MM,
};
pub(crate) use crate::shared::errors::{
    extract_error_code, raised_error, raised_identity, raised_payload,
};

#[derive(Debug, Clone)]
pub enum Value {
    Str(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    /// JSON's `null`, and the `null` / `ဗလာ` literals. Printing it writes
    /// `null`, and it is equal only to another `null` (a fast path in
    /// `value_eq`, ahead of the repr comparison the other mixed cases use).
    Null,
    List(Vec<Value>),
    Tuple(Vec<Value>),
    /// Insertion order is preserved (a set keeps the first occurrence of a
    /// value where it first appeared), so printing, iteration and equality
    /// read exactly as before; membership is a hash probe, not a scan. The
    /// `Rc` makes handing a set to a function (a read) a refcount bump, not a
    /// copy of every member.
    Set(Rc<IndexSet<Key>>),
    /// Insertion order is preserved: a repeated key keeps its first position
    /// and takes its last value. Lookup is a hash probe, not a scan, and the
    /// `Rc` makes copies cheap: a write uses `Rc::make_mut` and only copies
    /// the map when another binding still shares it.
    Dict(Rc<IndexMap<Key, Value>>),
    /// A class object: its class name plus its fields, behind an `Rc` (see
    /// `ObjectValue` for why it is not held inline).
    Object(Rc<ObjectValue>),
    /// A library function bound as a value (a first-class library
    /// function) -- e.g. the `Tools.add` in `TOOL = Tools.add;`. Calling
    /// the binding (`TOOL(1, 100)`) forwards to the library function.
    Callable(Rc<Callable>),
}

/// A dict key or set member.
///
/// Hashing has to agree with `value_eq` exactly, or a lookup could miss an
/// entry the old linear scan found: two values that compare equal must hash
/// alike. The scalar cases hash their payload; everything else is equal by
/// its printed form (`value_eq` compares `repr`), so that form is the hash.
/// A collision only costs a comparison, and never changes an answer.
#[derive(Debug, Clone)]
pub struct Key(Value);

impl Key {
    pub(crate) fn new(value: Value) -> Key {
        Key(value)
    }

    pub(crate) fn value(&self) -> &Value {
        &self.0
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        value_eq(&self.0, &other.0)
    }
}

impl Eq for Key {}

impl std::hash::Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match &self.0 {
            Value::Int(i) => {
                0u8.hash(state);
                i.hash(state);
            }
            Value::Str(s) => {
                1u8.hash(state);
                s.hash(state);
            }
            Value::Bool(b) => {
                2u8.hash(state);
                b.hash(state);
            }
            Value::Null => 3u8.hash(state),
            other => repr(other).hash(state),
        }
    }
}

/// A class object's class name and its fields.
///
/// Held behind an `Rc` because a `Value` is copied constantly -- it is what
/// every evaluated expression returns, and what every read hands back -- and
/// inline this pair (a `String` plus a `Vec`) was 48 bytes: wide enough to
/// make `Value` 56 bytes and `Result<Value, _>` 64, so every move of either
/// copied roughly twice what the next-largest variant needs. Objects are
/// built once and only ever read afterwards, so the indirection is free.
#[derive(Debug, Clone)]
pub struct ObjectValue {
    pub class: String,
    pub fields: Vec<(String, Value)>,
}

/// What a `Value::Callable` refers to: a function of the compiled program,
/// addressed by its index in that program's own function table. `label` is the
/// name its error messages use -- the function's name, or `fn(x, y)` for a
/// lambda.
#[derive(Debug, Clone)]
pub enum Callable {
    Compiled { index: usize, label: String },
}

impl Callable {
    pub(crate) fn label(&self) -> String {
        match self {
            Callable::Compiled { label, .. } => label.clone(),
        }
    }
}




const TYPE_INT: &str = "ကိန်းပြည့်";
const TYPE_FLOAT: &str = "ဒဿမကိန်း";
const TYPE_STR: &str = "စာသား";
/// "number" -- int or float, the same family the `<value> သည် ကိန်း`
/// type-check tests for (numeric-looking text included).
const TYPE_NUM: &str = "ကိန်း";
const TYPE_BOOL: &str = "မှန်/မှား";

pub(crate) fn type_name_mm(v: &Value) -> &'static str {
    match v {
        Value::Str(_) => KIND_STR_MM,
        Value::Int(_) => KIND_INT_MM,
        Value::Float(_) => KIND_FLOAT_MM,
        Value::Bool(_) => KIND_BOOL_MM,
        Value::Null => "null",
        Value::List(_) => "စာရင်း",
        Value::Tuple(_) => "အစု",
        Value::Set(_) => "အုပ်စု",
        Value::Dict(_) => "အဘိဓာန်",
        Value::Object(_) => "class object",
        Value::Callable(_) => "function",
    }
}

/// Structural equality used for set de-duplication and dict key matching.
/// Compares by display representation, which is adequate for the primitive
/// element types Akkhara collections are expected to hold.
///
/// The three primitive `same type` cases are answered directly: building the
/// two display strings just to compare them allocated twice per call, which
/// is the bulk of the cost of `a == b` and of every set/dict membership test.
/// Each fast path is exactly equivalent to comparing those reprs:
/// `display` for Int/Bool is `to_string()`, and repr quotes strings at both
/// ends, so equal reprs mean equal contents. Everything else -- including
/// mixed types such as Int(1) vs Float(1.0), which must stay unequal -- still
/// goes through `repr`, so no other result changes.
pub(crate) fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        _ => repr(a) == repr(b),
    }
}

pub(crate) fn op_name_mm(op: char) -> &'static str {
    match op {
        '+' => "ပေါင်း",
        '-' => "နှတ်",
        '*' => "မြှောက်",
        '/' => "စား",
        '%' => "ကြွင်းကိန်းရှာ",
        '^' => "ထပ်ကိန်းတင်",
        '\\' => "အပြည့်ကိန်းစား",
        _ => "?",
    }
}

pub fn display(v: &Value) -> String {
    let mut out = String::new();
    display_into(v, &mut out);
    out
}

/// `display`, aimed at an existing buffer. A value's text is written straight
/// into the caller's string: building one `String` per piece, and then another
/// one to append the newline, made every `print` several allocations where one
/// (reused) buffer will do.
pub fn display_into(v: &Value, out: &mut String) {
    match v {
        Value::Str(s) => out.push_str(s),
        Value::Int(i) => {
            let _ = write!(out, "{}", i);
        }
        Value::Float(f) => {
            if f.fract() == 0.0 {
                let _ = write!(out, "{:.1}", f);
            } else {
                let _ = write!(out, "{}", f);
            }
        }
        Value::Bool(b) => out.push_str(if *b { "True" } else { "False" }),
        Value::Null => out.push_str("null"),
        Value::List(_) | Value::Tuple(_) | Value::Set(_) | Value::Dict(_) | Value::Object(_) => {
            repr_into(v, out)
        }
        Value::Callable(kind) => out.push_str(&kind.label()),
    }
}

/// Element-level representation used inside collections (quotes strings),
/// and as the top-level rendering for collection values themselves.
pub(crate) fn repr(v: &Value) -> String {
    let mut out = String::new();
    repr_into(v, &mut out);
    out
}

/// `repr`, aimed at an existing buffer -- a nested collection no longer builds
/// a `String` (and a `Vec` of them, to join) for every level.
fn repr_into(v: &Value, out: &mut String) {
    match v {
        Value::Str(s) => {
            out.push('"');
            out.push_str(s);
            out.push('"');
        }
        Value::Int(_) | Value::Float(_) | Value::Bool(_) | Value::Null => display_into(v, out),
        Value::List(items) => repr_seq(items, '[', ']', out),
        Value::Tuple(items) => repr_seq(items, '(', ')', out),
        Value::Set(items) => repr_seq_keys(items, '{', '}', out),
        Value::Dict(pairs) => {
            out.push('{');
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                repr_into(k.value(), out);
                out.push_str(": ");
                repr_into(v, out);
            }
            out.push('}');
        }
        Value::Object(o) => {
            out.push_str(&o.class);
            out.push_str(" {");
            for (i, (k, v)) in o.fields.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(k);
                out.push_str(": ");
                repr_into(v, out);
            }
            out.push('}');
        }
        Value::Callable(kind) => out.push_str(&kind.label()),
    }
}

/// `repr_into` for a list/tuple/set: the elements separated by ", " between
/// the given brackets.
fn repr_seq_keys(items: &IndexSet<Key>, open: char, close: char, out: &mut String) {
    out.push(open);
    for (i, k) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        repr_into(k.value(), out);
    }
    out.push(close);
}

fn repr_seq(items: &[Value], open: char, close: char, out: &mut String) {
    out.push(open);
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        repr_into(item, out);
    }
    out.push(close);
}

fn quoted_display(v: &Value) -> String {
    repr(v)
}

// --- "request" library response object ---
//
// A GET/POST call through the "request" library returns a plain
// Value::Object tagged "request-response" with three fields, so it can be
// read with the generic "<expr> ၏ <field>" syntax:
//     အခြေအနေကုဒ်  -- HTTP status code (integer)
//     အကြောင်းအရာ  -- response body text
//     အောင်မြင်မှု   -- true when the status code is below 400
const LIB_REQUEST_NAME: &str = "request";
const RESP_CLASS: &str = "request-response";
const RESP_STATUS: &str = "အခြေအနေကုဒ်";
const RESP_BODY: &str = "အကြောင်းအရာ";
const RESP_OK: &str = "အောင်မြင်မှု";

fn http_response_to_value(r: crate::stdlib::request::HttpResponse) -> Value {
    Value::Object(Rc::new(ObjectValue {
        class: RESP_CLASS.to_string(),
        fields: vec![
            (RESP_STATUS.to_string(), Value::Int(r.status_code)),
            (RESP_BODY.to_string(), Value::Str(r.body)),
            (RESP_OK.to_string(), Value::Bool(r.ok)),
        ],
    }))
}

// --- "server" backend library ---
//
// The one library is importable under two names, `server` (English) and
// `ဆာဗာ` (Myanmar), and every function has a spelling in each language; all of
// them reach the same implementation (`eval_server_call`). A handler is named
// by text -- the same convention the App library uses for callbacks -- and has
// to be a function the program has already defined.
//
// The request a handler is called with is a Value::Object tagged
// "server-request". Each field carries both spellings, so a handler can read
// whichever it writes:
//     method  / နည်းလမ်း    -- "GET", "POST", ...
//     path    / လမ်း         -- the requested path, e.g. "/hello"
//     query   / မေးခွန်း     -- the raw text after "?", or ""
//     body    / ကိုယ်ထည်     -- the request body as text
//     headers / ခေါင်းစီး    -- the header block as received, one per line
//
// A handler answers with `reply(status, body)` (`အဖြေ`), with plain text
// (a 200), or with nothing (an empty 200); anything else becomes its printed
// form at 200.
const LIB_SERVER_NAME: &str = "server";
const LIB_SERVER_NAME_MM: &str = "ဆာဗာ";
const SERVER_REQUEST_CLASS: &str = "server-request";
const SERVER_RESPONSE_CLASS: &str = "server-response";
const SERVER_STATUS: &str = "status";
const SERVER_STATUS_MM: &str = "အခြေအနေကုဒ်";
const SERVER_BODY: &str = "body";
const SERVER_BODY_MM: &str = "အကြောင်းအရာ";
/// The content type a reply carries unless the program passes its own.
const SERVER_DEFAULT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";
const SERVER_CONTENT_TYPE: &str = "content_type";
const SERVER_CONTENT_TYPE_MM: &str = "အမျိုးအစား";
/// Response headers, as a dict of name -> value.
const SERVER_HEADERS: &str = "headers";
const SERVER_HEADERS_MM: &str = "ခေါင်းစီး";
/// The placeholders a route pattern captured (`/users/:id` -> `id`), as a dict.
const SERVER_PATH_PARAMS: &str = "path_params";
const SERVER_PATH_PARAMS_MM: &str = "လမ်းအပိုင်း";
/// The query text after `?` parsed into a dict, so a handler does not have to
/// split and decode it itself. The raw text is still there as `query`.
const SERVER_QUERY_PARAMS: &str = "query_params";
const SERVER_QUERY_PARAMS_MM: &str = "မေးခွန်းအပိုင်း";
/// The methods a 405 answer lists when the path is known but the method is
/// not. `HEAD` rides along with `GET`: a GET route answers a HEAD request.
const SERVER_HEAD_METHOD: &str = "HEAD";

/// One piece of a route path: text that must match a segment exactly, or a
/// `:name` placeholder that matches any one segment and hands it to the
/// handler.
enum PathPart {
    Lit(String),
    Param(String),
}

/// One registered route: a method, the path it was registered with, how that
/// path is matched, the handler function to call, and the line the route was
/// registered on (used for errors that only show up when a request arrives).
struct ServerRoute {
    method: String,
    path: String,
    parts: Vec<PathPart>,
    /// The path with every placeholder written as `:` -- the identity of the
    /// route for the duplicate check, so `/users/:id` and `/users/:name` are
    /// the same route (both match the same requests) while `/users/me` is not.
    shape: String,
    handler: String,
    line: usize,
}

/// Split a route path into parts. Segments are separated by `/`, and a segment
/// starting with `:` names a parameter. The leading `/` is the caller's job to
/// check (an empty piece before it is skipped here).
fn split_route_path(path: &str) -> Vec<PathPart> {
    path.split('/')
        .skip(1)
        .map(|segment| match segment.strip_prefix(':') {
            Some(name) => PathPart::Param(name.to_string()),
            None => PathPart::Lit(segment.to_string()),
        })
        .collect()
}

fn route_shape(parts: &[PathPart]) -> String {
    let mut shape = String::new();
    for part in parts {
        shape.push('/');
        if let PathPart::Lit(text) = part {
            shape.push_str(text);
        }
    }
    shape
}

fn route_is_literal(route: &ServerRoute) -> bool {
    route.parts.iter().all(|p| matches!(p, PathPart::Lit(_)))
}

/// Match a request path against one route. `Some(params)` means it matched,
/// carrying the placeholder values in the order the route declares them;
/// `None` means it did not. A route without placeholders needs the exact path,
/// byte for byte, the way it always did.
fn match_route(route: &ServerRoute, path: &str) -> Option<Vec<(String, String)>> {
    if route_is_literal(route) {
        return if route.path == path {
            Some(Vec::new())
        } else {
            None
        };
    }
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    if segments.len() != route.parts.len() {
        return None;
    }
    let mut params = Vec::new();
    for (part, segment) in route.parts.iter().zip(segments) {
        match part {
            PathPart::Lit(text) => {
                if text != segment {
                    return None;
                }
            }
            PathPart::Param(name) => params.push((
                name.clone(),
                crate::stdlib::server::decode_component(segment, false),
            )),
        }
    }
    Some(params)
}

/// Pairs as a dict, a repeated key keeping its first position and its last
/// value -- the same rule a dict literal and the JSON reader use.
fn pairs_to_dict(pairs: &[(String, String)]) -> Value {
    let mut out: IndexMap<Key, Value> = IndexMap::with_capacity(pairs.len());
    for (k, v) in pairs {
        // A repeated key keeps its first position and its last value, which
        // is what `insert` does for a key that is already there.
        out.insert(Key::new(Value::Str(k.clone())), Value::Str(v.clone()));
    }
    Value::Dict(Rc::new(out))
}

/// The request object an Akkhara handler is handed (see the block above), with
/// the route's placeholders and the parsed query already in it.
fn server_request_value(
    req: &crate::stdlib::server::Request,
    path_params: &[(String, String)],
    query_params: &[(String, String)],
) -> Value {
    let pair = |name: &str, mm: &str, text: &str| -> Vec<(String, Value)> {
        vec![
            (name.to_string(), Value::Str(text.to_string())),
            (mm.to_string(), Value::Str(text.to_string())),
        ]
    };
    let mut fields: Vec<(String, Value)> = Vec::with_capacity(14);
    fields.extend(pair("method", "နည်းလမ်း", &req.method));
    fields.extend(pair("path", "လမ်း", &req.path));
    fields.extend(pair("query", "မေးခွန်း", &req.query));
    fields.extend(pair("body", "ကိုယ်ထည်", &req.body));
    fields.extend(pair("headers", "ခေါင်းစီး", &req.headers));
    for (name, mm) in [
        (SERVER_PATH_PARAMS, SERVER_PATH_PARAMS_MM),
        (SERVER_QUERY_PARAMS, SERVER_QUERY_PARAMS_MM),
    ] {
        let pairs = if name == SERVER_PATH_PARAMS {
            path_params
        } else {
            query_params
        };
        let dict = pairs_to_dict(pairs);
        fields.push((name.to_string(), dict.clone()));
        fields.push((mm.to_string(), dict));
    }
    Value::Object(Rc::new(ObjectValue {
        class: SERVER_REQUEST_CLASS.to_string(),
        fields,
    }))
}

/// The `server-request` object's `repr`, built by the interpreter's own
/// `server_request_value` and `display`. The native runtime's request check
/// compares what a compiled program prints with this, so the object's field
/// order, both spellings, its dicts and its decoded values are held to the
/// engine a program runs on today.
#[cfg(test)]
pub(crate) fn server_request_repr(
    method: &str,
    path: &str,
    query: &str,
    body: &str,
    headers: &str,
    path_params: &[(String, String)],
    query_params: &[(String, String)],
) -> String {
    let request = crate::stdlib::server::Request {
        method: method.to_string(),
        path: path.to_string(),
        query: query.to_string(),
        body: body.to_string(),
        headers: headers.to_string(),
    };
    display(&server_request_value(&request, path_params, query_params))
}

/// The value `reply(status, body[, content_type])` produces, readable the same
/// way the `request` library's response object is (`အခြေအနေကုဒ်` /
/// `အကြောင်းအရာ`), and carrying the headers a program added with `header`.
fn server_reply_value(
    status: i64,
    body: &str,
    content_type: &str,
    headers: Vec<(String, String)>,
) -> Value {
    let header_dict = pairs_to_dict(&headers);
    Value::Object(Rc::new(ObjectValue {
        class: SERVER_RESPONSE_CLASS.to_string(),
        fields: vec![
            (SERVER_STATUS.to_string(), Value::Int(status)),
            (SERVER_STATUS_MM.to_string(), Value::Int(status)),
            (SERVER_BODY.to_string(), Value::Str(body.to_string())),
            (SERVER_BODY_MM.to_string(), Value::Str(body.to_string())),
            (
                SERVER_CONTENT_TYPE.to_string(),
                Value::Str(content_type.to_string()),
            ),
            (
                SERVER_CONTENT_TYPE_MM.to_string(),
                Value::Str(content_type.to_string()),
            ),
            (SERVER_HEADERS.to_string(), header_dict.clone()),
            (SERVER_HEADERS_MM.to_string(), header_dict),
        ],
    }))
}

/// Set one field of a response object, keeping both spellings of that field in
/// step (a response carries `status` and `အခြေအနေကုဒ်`, and so on).
fn server_set_field(fields: &mut Vec<(String, Value)>, name: &str, mm: &str, value: Value) {
    for key in [name, mm] {
        match fields.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value.clone(),
            None => fields.push((key.to_string(), value.clone())),
        }
    }
}

/// One field of a response object by either spelling.
fn server_field<'a>(fields: &'a [(String, Value)], name: &str, mm: &str) -> Option<&'a Value> {
    fields
        .iter()
        .find(|(k, _)| k == name || k == mm)
        .map(|(_, v)| v)
}

/// The header pairs a response object carries, in the order they were added.
fn server_headers_of(fields: &[(String, Value)]) -> Vec<(String, String)> {
    match server_field(fields, SERVER_HEADERS, SERVER_HEADERS_MM) {
        Some(Value::Dict(pairs)) => pairs
            .iter()
            .map(|(k, v)| (display(k.value()), display(v)))
            .collect(),
        _ => Vec::new(),
    }
}

/// What a handler's return value means: status, body, content type and the
/// headers it set. A plain text is 200 with the default type, and anything
/// else is its printed form.
fn server_response_of(value: Option<Value>) -> (u16, String, String, Vec<(String, String)>) {
    match value {
        None => (
            200,
            String::new(),
            SERVER_DEFAULT_CONTENT_TYPE.to_string(),
            Vec::new(),
        ),
        Some(Value::Str(body)) => (
            200,
            body,
            SERVER_DEFAULT_CONTENT_TYPE.to_string(),
            Vec::new(),
        ),
        Some(Value::Object(o)) if o.class == SERVER_RESPONSE_CLASS => {
            let status = server_field(&o.fields, SERVER_STATUS, SERVER_STATUS_MM)
                .and_then(as_i64)
                .filter(|s| (100..=599).contains(s))
                .unwrap_or(500);
            let body = server_field(&o.fields, SERVER_BODY, SERVER_BODY_MM)
                .map(display)
                .unwrap_or_default();
            let content_type = server_field(&o.fields, SERVER_CONTENT_TYPE, SERVER_CONTENT_TYPE_MM)
                .map(display)
                .unwrap_or_else(|| SERVER_DEFAULT_CONTENT_TYPE.to_string());
            (
                status as u16,
                body,
                content_type,
                server_headers_of(&o.fields),
            )
        }
        Some(other) => (
            200,
            display(&other),
            SERVER_DEFAULT_CONTENT_TYPE.to_string(),
            Vec::new(),
        ),
    }
}

// --- Errors for the "server" backend library. ---

fn server_arg_err(fn_name: &str, wants: &str, line: usize) -> String {
    format!(
        "E129 လိုင်း {} တွင် ဆာဗာ၏ \"{}\" အလုပ်သည် {} လိုအပ်ပါသည်။",
        line, fn_name, wants
    )
}

fn server_route_err(msg: &str, line: usize) -> String {
    format!("E130 လိုင်း {} တွင် {}", line, msg)
}

fn server_listen_err(msg: &str, line: usize) -> String {
    format!("E131 လိုင်း {} တွင် ဆာဗာသည် ဆိပ်ကမ်းကို ဖွင့်၍မရပါ - {}", line, msg)
}

/// A text argument of a server function: paths, methods, handler names and
/// bodies are text, never numbers.
fn server_text_arg(v: &Value, fn_name: &str, what: &str, line: usize) -> Result<String, String> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(server_arg_err(
            fn_name,
            &format!("{} ကို စာသားအဖြစ်", what),
            line,
        )),
    }
}

// --- "json" library ---
//
// The format work lives in src/stdlib/json/mod.rs, which has its own tree type
// and no dependency on this module; these two functions are the boundary in
// each direction, and `eval_json_call` is the one entry point every spelling
// reaches. Importing either name (`json`, `ဂျေဆန်`) makes both spellings work,
// the same rule the server library follows.
const LIB_JSON_NAME: &str = "json";
const LIB_JSON_NAME_MM: &str = "ဂျေဆန်";

// --- "file" library ---
//
// The disk work lives in src/stdlib/file/mod.rs, which knows nothing about
// language values; `eval_file_call` is the one entry point every spelling
// reaches. Importing either name (`file`, `ဖိုင်`) makes both work, the same
// rule the server and json libraries follow.
const LIB_FILE_NAME: &str = "file";
const LIB_FILE_NAME_MM: &str = "ဖိုင်";

fn file_read_err(path: &str, detail: &str, line: usize) -> String {
    format!(
        "E140 လိုင်း {} တွင် ဖိုင် \"{}\" ကို ဖတ်၍မရပါ - {}",
        line, path, detail
    )
}

fn file_write_err(path: &str, detail: &str, line: usize) -> String {
    format!(
        "E141 လိုင်း {} တွင် ဖိုင် \"{}\" ကို ရေး၍မရပါ - {}",
        line, path, detail
    )
}

fn file_delete_err(path: &str, detail: &str, line: usize) -> String {
    format!(
        "E142 လိုင်း {} တွင် ဖိုင် \"{}\" ကို ဖျက်၍မရပါ - {}",
        line, path, detail
    )
}

fn file_list_err(path: &str, detail: &str, line: usize) -> String {
    format!(
        "E143 လိုင်း {} တွင် ဖိုဒါ \"{}\" ထဲက စာရင်းကို ဖတ်၍မရပါ - {}",
        line, path, detail
    )
}

fn file_size_err(path: &str, detail: &str, line: usize) -> String {
    format!(
        "E145 လိုင်း {} တွင် ဖိုင် \"{}\" ၏ အရွယ်ကို ဖတ်၍မရပါ - {}",
        line, path, detail
    )
}

fn file_path_arg_err(fn_name: &str, got: &str, line: usize) -> String {
    format!(
        "E144 လိုင်း {} တွင် \"{}\" အလုပ်၏ ဖိုင် လမ်းကြောင်းသည် စာသား ဖြစ်ရပါမည်၊ {} ပေးထားပါသည်။",
        line, fn_name, got
    )
}

/// `E185`: a dict literal whose key is not text. The native runtime's dict
/// keys are text; a non-text key raises this sentence at run time with the
/// literal's line and the key's kind name.
pub(crate) fn dict_key_not_text_err(line: usize, got: &str) -> String {
    format!(
        "E185 လိုင်း {} တွင် အဘိဓာန်၏ သော့သည် စာသား ဖြစ်ရပါမည်၊ {} ပေးထားပါသည်။",
        line, got
    )
}

/// A parsed JSON tree as a language value: object -> dict (string keys),
/// array -> list, `null` -> `Value::Null`, numbers to int or float as the text
/// spelled them.
fn json_tree_to_value(tree: crate::stdlib::json::Json) -> Value {
    use crate::stdlib::json::Json;
    match tree {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(b),
        Json::Int(i) => Value::Int(i),
        Json::Float(f) => Value::Float(f),
        Json::Str(s) => Value::Str(s),
        Json::Arr(items) => Value::List(items.into_iter().map(json_tree_to_value).collect()),
        Json::Obj(members) => {
            let mut out: IndexMap<Key, Value> = IndexMap::with_capacity(members.len());
            for (k, v) in members {
                out.insert(Key::new(Value::Str(k)), json_tree_to_value(v));
            }
            Value::Dict(Rc::new(out))
        }
    }
}

/// The other direction, for `json.stringify` / `json.pretty`. A dict key that
/// is not text uses its printed form (the same rendering a dict prints with);
/// a class instance becomes an object of its fields, which is what makes
/// `json.stringify(some_object)` work; a function has no JSON form at all.
fn value_to_json_tree(v: &Value) -> Result<crate::stdlib::json::Json, String> {
    use crate::stdlib::json::Json;
    Ok(match v {
        Value::Null => Json::Null,
        Value::Bool(b) => Json::Bool(*b),
        Value::Int(i) => Json::Int(*i),
        Value::Float(f) => Json::Float(*f),
        Value::Str(s) => Json::Str(s.clone()),
        Value::List(items) | Value::Tuple(items) => Json::Arr(
            items
                .iter()
                .map(value_to_json_tree)
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Value::Set(items) => Json::Arr(
            items
                .iter()
                .map(|k| value_to_json_tree(k.value()))
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Value::Dict(pairs) => Json::Obj(
            pairs
                .iter()
                .map(|(k, val)| Ok((display(k.value()), value_to_json_tree(val)?)))
                .collect::<Result<Vec<_>, String>>()?,
        ),
        Value::Object(o) => Json::Obj(
            o.fields
                .iter()
                .map(|(k, val)| Ok((k.clone(), value_to_json_tree(val)?)))
                .collect::<Result<Vec<_>, String>>()?,
        ),
        // The error carries no line: the caller adds its own (see
        // `eval_json_call`), which knows the source line.
        Value::Callable(_) => return Err(String::new()),
    })
}

fn json_parse_err(e: crate::stdlib::json::ParseError, line: usize) -> String {
    format!(
        "E132 လိုင်း {} တွင် JSON စာသားကို ဖတ်၍မရပါ - {} (အက္ခရာအမှတ် {})",
        line, e.what, e.at
    )
}

fn json_form_err(v: &Value, line: usize) -> String {
    format!(
        "E133 လိုင်း {} တွင် {} ကို JSON အဖြစ် ရေး၍မရပါ။",
        line,
        type_name_mm(v)
    )
}

// --- "App" GUI library handles ---
//
// Every `App` window/widget function returns a plain Value::Object tagged
// "App-window" or "App-widget", so a handle behaves like any other value:
// it can be stored in a variable, passed back into `App.*`, and read with
// the generic `<expr> ၏ <field>` syntax (`w ၏ id`). Only the numeric id
// crosses into the GUI library, which owns the real window and widget
// objects.
const LIB_APP_NAME: &str = "App";
const APP_WINDOW_CLASS: &str = "App-window";
const APP_WIDGET_CLASS: &str = "App-widget";

fn app_window_handle(id: u64) -> Value {
    Value::Object(Rc::new(ObjectValue {
        class: APP_WINDOW_CLASS.to_string(),
        fields: vec![
            ("id".to_string(), Value::Int(id as i64)),
            ("class".to_string(), Value::Str("window".to_string())),
        ],
    }))
}

fn app_widget_handle(id: u64, kind: &str) -> Value {
    Value::Object(Rc::new(ObjectValue {
        class: APP_WIDGET_CLASS.to_string(),
        fields: vec![
            ("id".to_string(), Value::Int(id as i64)),
            ("class".to_string(), Value::Str("widget".to_string())),
            ("kind".to_string(), Value::Str(kind.to_string())),
        ],
    }))
}

/// Pulls the id out of an App handle, with `E120` when the value is not one
/// (`App.get(42)`, `App.move("x", 0, 0)`, ...).
fn app_handle_id(v: &Value, fn_name: &str, line: usize) -> Result<u64, String> {
    if let Value::Object(o) = v {
        if o.class == APP_WINDOW_CLASS || o.class == APP_WIDGET_CLASS {
            if let Some(Value::Int(id)) = o.fields.iter().find(|(k, _)| k == "id").map(|(_, v)| v) {
                if *id > 0 {
                    return Ok(*id as u64);
                }
            }
        }
    }
    Err(format!(
        "E120 လိုင်း {} တွင် \"App.{}\" သည် App ကိုင်တွယ်မှု တစ်ခု လိုအပ်ပါသည်၊ {} ရရှိပါသည်။",
        line,
        fn_name,
        type_name_mm(v)
    ))
}

/// `App.<fn>`'s argument-count check. A few widget functions accept an
/// optional trailing argument (`button`'s callback, `color`'s background),
/// so a range is allowed as well as an exact count.
fn app_argc(fn_name: &str, got: usize, min: usize, max: usize, line: usize) -> Result<(), String> {
    if (min..=max).contains(&got) {
        return Ok(());
    }
    if min == max {
        Err(format!(
            "E087 လိုင်း {} တွင် \"App\" ၏ \"{}\" အလုပ်သည် အချက် {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
            line, fn_name, min, got
        ))
    } else {
        Err(format!(
            "E087 လိုင်း {} တွင် \"App\" ၏ \"{}\" အလုပ်သည် အချက် {} မှ {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
            line, fn_name, min, max, got
        ))
    }
}

fn app_want_text_err(fn_name: &str, line: usize, want: &str) -> String {
    format!(
        "E126 လိုင်း {} တွင် \"App.{}\" ၏ အချက်သည် {} ဖြစ်ရပါသည်။",
        line, fn_name, want
    )
}

/// A coordinate / size / duration argument: any number.
fn app_num(v: &Value, fn_name: &str, line: usize) -> Result<f32, String> {
    as_f64(v).map(|f| f as f32).ok_or_else(|| {
        format!(
            "E090 လိုင်း {} တွင် \"App.{}\" ၏ အချက် များသည် ကိန်းဂဏန်း ဖြစ်ရပါသည်။",
            line, fn_name
        )
    })
}

/// A callback-name argument: must be text (`"on_save"`), not a bare name.
fn app_func_name(v: &Value, fn_name: &str, line: usize) -> Result<String, String> {
    match v {
        Value::Str(s) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(app_want_text_err(
            fn_name,
            line,
            "ပြန်ခေါ် အလုပ် နာမည် စာသား (ဥပမာ \"on_save\")",
        )),
    }
}

/// A `choice` / `listbox` item list: a list/tuple/set of values (each shown
/// as text), or a single string used as the only item.
fn app_items(v: &Value, fn_name: &str, line: usize) -> Result<Vec<String>, String> {
    match v {
        Value::List(items) | Value::Tuple(items) => Ok(items.iter().map(display).collect()),
        Value::Set(items) => Ok(items.iter().map(|k| display(k.value())).collect()),
        Value::Str(s) => Ok(vec![s.clone()]),
        _ => Err(app_want_text_err(
            fn_name,
            line,
            "ရွေးစရာ အချက် များ ပါသော စာရင်း တစ်ခု",
        )),
    }
}

/// One row of an `App.table`: its cells as text, or a single scalar row.
fn app_row_cells(row: &Value) -> Vec<String> {
    match row {
        Value::List(cells) | Value::Tuple(cells) => cells.iter().map(display).collect(),
        Value::Set(cells) => cells.iter().map(|k| display(k.value())).collect(),
        other => vec![display(other)],
    }
}

/// A `table` row list: a list whose elements are rows. Each row is either a
/// list of cells or a single scalar (a one-cell row).
fn app_rows(v: &Value, fn_name: &str, line: usize) -> Result<Vec<Vec<String>>, String> {
    match v {
        Value::List(items) | Value::Tuple(items) => Ok(items.iter().map(app_row_cells).collect()),
        Value::Set(items) => Ok(items.iter().map(|k| app_row_cells(k.value())).collect()),
        Value::Str(s) => Ok(vec![vec![s.clone()]]),
        _ => Err(app_want_text_err(
            fn_name,
            line,
            "အတန်းများ ပါသော စာရင်း တစ်ခု (အတန်းတစ်ခုစီသည် cell စာသားများ၏ စာရင်း)",
        )),
    }
}

/// The value of `App.set_items`: a list of items, or a list of rows (each a
/// list of cells). A single string becomes a one-item list.
fn app_items_value(
    v: &Value,
    fn_name: &str,
    line: usize,
) -> Result<crate::stdlib::app::AppValue, String> {
    match v {
        Value::List(items) | Value::Tuple(items) => {
            if items
                .iter()
                .any(|e| matches!(e, Value::List(_) | Value::Tuple(_) | Value::Set(_)))
            {
                Ok(crate::stdlib::app::AppValue::Rows(app_rows(
                    v, fn_name, line,
                )?))
            } else {
                Ok(crate::stdlib::app::AppValue::Items(
                    items.iter().map(display).collect(),
                ))
            }
        }
        Value::Set(items) => {
            if items
                .iter()
                .any(|k| matches!(k.value(), Value::List(_) | Value::Tuple(_) | Value::Set(_)))
            {
                Ok(crate::stdlib::app::AppValue::Rows(app_rows(
                    v, fn_name, line,
                )?))
            } else {
                Ok(crate::stdlib::app::AppValue::Items(
                    items.iter().map(|k| display(k.value())).collect(),
                ))
            }
        }
        Value::Str(s) => Ok(crate::stdlib::app::AppValue::Items(vec![s.clone()])),
        _ => Err(app_want_text_err(
            fn_name,
            line,
            "အချက် များ (သို့) အတန်းများ ပါသော စာရင်း တစ်ခု",
        )),
    }
}

/// A row/column index for `App.cell` / `App.set_cell`: a non-negative whole
/// number.
fn app_index(v: &Value, fn_name: &str, line: usize) -> Result<usize, String> {
    let index = match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) if f.fract() == 0.0 => Some(*f as i64),
        _ => None,
    };
    index
        .filter(|i| *i >= 0)
        .map(|i| i as usize)
        .ok_or_else(|| {
            format!(
                "E090 လိုင်း {} တွင် \"App.{}\" ၏ row/column သည် 0 နှင့်အထက် ကိန်းပြည့် ဖြစ်ရပါသည်။",
                line, fn_name
            )
        })
}

/// A value handed to `App.set`: numbers and booleans keep their type (a
/// checkbox needs a boolean), everything else becomes text.
fn app_value_from(v: &Value) -> crate::stdlib::app::AppValue {
    match v {
        Value::Int(i) => crate::stdlib::app::AppValue::Int(*i),
        Value::Float(f) => crate::stdlib::app::AppValue::Float(*f),
        Value::Bool(b) => crate::stdlib::app::AppValue::Bool(*b),
        other => crate::stdlib::app::AppValue::Text(display(other)),
    }
}

fn app_value_to(v: crate::stdlib::app::AppValue) -> Value {
    match v {
        crate::stdlib::app::AppValue::Text(s) => Value::Str(s),
        crate::stdlib::app::AppValue::Int(i) => Value::Int(i),
        crate::stdlib::app::AppValue::Float(f) => Value::Float(f),
        crate::stdlib::app::AppValue::Bool(b) => Value::Bool(b),
        crate::stdlib::app::AppValue::Items(items) => {
            Value::List(items.into_iter().map(Value::Str).collect())
        }
        crate::stdlib::app::AppValue::Rows(rows) => Value::List(
            rows.into_iter()
                .map(|r| Value::List(r.into_iter().map(Value::Str).collect()))
                .collect(),
        ),
    }
}

/// Appends the source line to a library error, which reports only its own
/// `E1xx` code (the same treatment the `request` library gets).
fn app_err(e: String, line: usize) -> String {
    format!("{} (လိုင်း {})", e, line)
}

/// Text -> number for `App.number`, in the language's own number model:
/// an integer-looking text becomes `ကိန်းပြည့်`, anything else with a
/// decimal point / exponent becomes `ဒဿမကိန်း`. Myanmar digits count (a box
/// holding `၅` is five), and an empty box counts as 0. `None` means the
/// text isn't a number at all (`E128`).
fn app_parse_number(text: &str) -> Option<Value> {
    let ascii: String = text
        .trim()
        .chars()
        .map(|c| match c {
            '၀' => '0',
            '၁' => '1',
            '၂' => '2',
            '၃' => '3',
            '၄' => '4',
            '၅' => '5',
            '၆' => '6',
            '၇' => '7',
            '၈' => '8',
            '၉' => '9',
            other => other,
        })
        .collect();

    if ascii.is_empty() {
        return Some(Value::Int(0));
    }
    if let Ok(i) = ascii.parse::<i64>() {
        return Some(Value::Int(i));
    }
    if let Ok(f) = ascii.parse::<f64>() {
        return Some(Value::Float(f));
    }
    None
}

// --- Errors for the `<lib> ၏ <fn>(...) ကို လုပ်ပါ။` library-call syntax. ---

/// Is `lib` one of the libraries whose functions only read their argument
/// values? Those are dispatched by [`lib_value_call`], from both backends.
pub(crate) fn lib_is_value_library(lib: &str) -> bool {
    matches!(lib, "ကျပန်း" | "အချိန်" | "json" | "ဂျေဆန်" | "file" | "ဖိုင်")
}

/// How many arguments the value-only library function `fn_name` takes, or
/// `E086` when the library has no such function. Resolved before the arguments
/// are evaluated, exactly as the arms used to do it.
pub(crate) fn lib_value_arity(lib: &str, fn_name: &str, line: usize) -> Result<usize, String> {
    let want = match (lib, fn_name) {
        ("ကျပန်း", "ကိန်း" | "ကိန်ပြည့်" | "random_int") => {
            2
        }
        ("ကျပန်း", "ဒဿမ" | "random_float") => 2,
        ("ကျပန်း", "တန်ဖိုး" | "value") => 1,
        ("အချိန်", "စောင့်" | "wait") => 1,
        ("အချိန်", "ယခု" | "now") => 0,
        ("json" | "ဂျေဆန်", "parse" | "ဖတ်") => 1,
        ("json" | "ဂျေဆန်", "stringify" | "ရေးပါ") => 1,
        ("json" | "ဂျေဆန်", "pretty" | "လှပစွာ") => 1,
        ("json" | "ဂျေဆန်", "get" | "ရယူ") => 3,
        ("file" | "ဖိုင်", "read" | "ဖတ်") => 1,
        ("file" | "ဖိုင်", "lines" | "လိုင်းများ") => 1,
        ("file" | "ဖိုင်", "write" | "ရေး") => 2,
        ("file" | "ဖိုင်", "append" | "ထပ်") => 2,
        ("file" | "ဖိုင်", "exists" | "ရှိ") => 1,
        ("file" | "ဖိုင်", "list" | "စာရင်း") => 1,
        ("file" | "ဖိုင်", "size" | "အရွယ်") => 1,
        ("file" | "ဖိုင်", "delete" | "ဖျက်") => 1,
        _ => return Err(lib_fn_unknown_err(lib, fn_name, line)),
    };
    Ok(want)
}

/// The value-based calls of the value-only libraries. `အချိန် ၏ စောင့်`
/// answers `None` (it acts, it has no result); everything else is `Some`.
pub(crate) fn lib_value_call(
    lib: &str,
    fn_name: &str,
    args: &[Value],
    line: usize,
) -> Result<Option<Value>, String> {
    match lib {
        "ကျပန်း" => {
            match fn_name {
                "ကိန်း" | "ကိန်ပြည့်" | "random_int" => {
                    let min_v = args[0].clone();
                    let max_v = args[1].clone();
                    let min_i =
                        as_i64(&min_v).ok_or_else(|| lib_fn_argtype_err(lib, fn_name, line))?;
                    let max_i =
                        as_i64(&max_v).ok_or_else(|| lib_fn_argtype_err(lib, fn_name, line))?;
                    Ok(Some(Value::Int(crate::stdlib::random::random_int(
                        min_i, max_i,
                    )?)))
                }
                "ဒဿမ" | "random_float" => {
                    let min_v = args[0].clone();
                    let max_v = args[1].clone();
                    let min_f =
                        as_f64(&min_v).ok_or_else(|| lib_fn_argtype_err(lib, fn_name, line))?;
                    let max_f =
                        as_f64(&max_v).ok_or_else(|| lib_fn_argtype_err(lib, fn_name, line))?;
                    Ok(Some(Value::Float(crate::stdlib::random::random_float(
                        min_f, max_f,
                    )?)))
                }
                // တန်ဖိုး(<collection>) -- pick one element at random from a
                // list / tuple / set / string.
                "တန်ဖိုး" | "value" => {
                    let v = args[0].clone();
                    let items: Vec<Value> = match &v {
                        Value::List(items) => items.clone(),
                        Value::Tuple(items) => items.clone(),
                        Value::Set(items) => items.iter().map(|k| k.value().clone()).collect(),
                        Value::Str(s) => crate::text::clusters(s)
                            .into_iter()
                            .map(|c| Value::Str(c.to_string()))
                            .collect(),
                        _ => return Err(lib_fn_collection_err(lib, fn_name, line)),
                    };
                    let picked = crate::stdlib::random::random_value(&items)
                        .map_err(|e| format!("{} (လိုင်း {})", e, line))?;
                    Ok(Some(picked))
                }
                _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
            }
        }
        "အချိန်" => match fn_name {
            "စောင့်" | "wait" => {
                let amount_v = args[0].clone();
                let secs =
                    as_f64(&amount_v).ok_or_else(|| lib_fn_argtype_err(lib, fn_name, line))?;
                crate::stdlib::time::wait(secs, crate::stdlib::time::WaitUnit::Seconds)?;
                Ok(None)
            }
            "ယခု" | "now" => Ok(Some(Value::Int(crate::stdlib::time::now()))),
            _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
        },
        // ----- json: the same work `eval_json_call` does, on values -----
        "json" | "ဂျေဆန်" => match fn_name {
            "parse" | "ဖတ်" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let text = server_text_arg(&args[0], fn_name, "JSON စာသား", line)?;
                let tree =
                    crate::stdlib::json::parse(&text).map_err(|e| json_parse_err(e, line))?;
                Ok(Some(json_tree_to_value(tree)))
            }
            "stringify" | "ရေးပါ" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let tree =
                    value_to_json_tree(&args[0]).map_err(|_| json_form_err(&args[0], line))?;
                Ok(Some(Value::Str(crate::stdlib::json::write(&tree))))
            }
            "pretty" | "လှပစွာ" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let tree =
                    value_to_json_tree(&args[0]).map_err(|_| json_form_err(&args[0], line))?;
                Ok(Some(Value::Str(crate::stdlib::json::write_pretty(
                    &tree, 2,
                ))))
            }
            "get" | "ရယူ" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 3, line)?;
                let found = match &args[0] {
                    Value::Dict(pairs) => pairs.get(&Key::new(args[1].clone())).cloned(),
                    Value::Object(o) => {
                        let name = display(&args[1]);
                        o.fields
                            .iter()
                            .find(|(k, _)| *k == name)
                            .map(|(_, v)| v.clone())
                    }
                    _ => None,
                };
                Ok(Some(found.unwrap_or_else(|| args[2].clone())))
            }
            _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
        },
        // ----- file: the same calls `eval_file_call` makes, on values -----
        "file" | "ဖိုင်" => match fn_name {
            "read" | "ဖတ်" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let text =
                    crate::stdlib::file::read(&path).map_err(|e| file_read_err(&path, &e, line))?;
                Ok(Some(Value::Str(text)))
            }
            "lines" | "လိုင်းများ" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let lines = crate::stdlib::file::lines(&path)
                    .map_err(|e| file_read_err(&path, &e, line))?;
                Ok(Some(Value::List(
                    lines.into_iter().map(Value::Str).collect(),
                )))
            }
            "write" | "ရေး" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 2, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let text = display(&args[1]);
                crate::stdlib::file::write(&path, &text)
                    .map_err(|e| file_write_err(&path, &e, line))?;
                Ok(None)
            }
            "append" | "ထပ်" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 2, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let text = display(&args[1]);
                crate::stdlib::file::append(&path, &text)
                    .map_err(|e| file_write_err(&path, &e, line))?;
                Ok(None)
            }
            "exists" | "ရှိ" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                Ok(Some(Value::Bool(crate::stdlib::file::exists(&path))))
            }
            "list" | "စာရင်း" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let names =
                    crate::stdlib::file::list(&path).map_err(|e| file_list_err(&path, &e, line))?;
                Ok(Some(Value::List(
                    names.into_iter().map(Value::Str).collect(),
                )))
            }
            "size" | "အရွယ်" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                let size =
                    crate::stdlib::file::size(&path).map_err(|e| file_size_err(&path, &e, line))?;
                Ok(Some(Value::Int(size.min(i64::MAX as u64) as i64)))
            }
            "delete" | "ဖျက်" => {
                lib_fn_argc_count(lib, fn_name, args.len(), 1, line)?;
                let path = path_value(&args[0], fn_name, line)?;
                crate::stdlib::file::delete(&path).map_err(|e| file_delete_err(&path, &e, line))?;
                Ok(None)
            }
            _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
        },
        _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
    }
}

/// A file call's path argument, checked without evaluating an expression.
fn path_value(v: &Value, fn_name: &str, line: usize) -> Result<String, String> {
    match v {
        Value::Str(path) => Ok(path.clone()),
        other => Err(file_path_arg_err(fn_name, &display(other), line)),
    }
}

/// `E087` when `argc` is not the `want` a library function needs.
pub(crate) fn lib_fn_argc_count(
    lib: &str,
    fn_name: &str,
    argc: usize,
    want: usize,
    line: usize,
) -> Result<(), String> {
    if argc == want {
        Ok(())
    } else {
        Err(format!(
            "E087 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် အချက် {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
            line, lib, fn_name, want, argc
        ))
    }
}

/// `E089`: the library has not been imported.
pub(crate) fn lib_not_imported_err(lib: &str, line: usize) -> String {
    format!(
        "E089 လိုင်း {} တွင် \"{}\" ကို သုံးရန် \"{} ကို သုံးပါ။\" ဖြင့် နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
        line, lib, lib
    )
}

/// `E119`: a library import is entered again while it is still loading.
pub(crate) fn lib_cycle_err(name: &str, line: usize) -> String {
    format!(
        "E119 လိုင်း {} တွင် \"{}\" နည်းပညာများကို အပြန်အလှန် သွင်းယူမှု လုပ်နေပါသည်။",
        line, name
    )
}

/// `E062`: the library's source was not found anywhere the loader looks.
pub(crate) fn lib_not_found_err(name: &str, line: usize) -> String {
    format!(
        "E062 လိုင်း {} တွင် \"{}\" ဆိုသော နည်းပညာများကို ရှာမတွေ့ပါ။ \"akk install {}\" ဖြင့် ထည့်သွင်းကြည့်ပါ၊ သို့မဟုတ် program နှင့် တစ်ခုတည်းသော ဖိုဒါတွင် \"{}.akk\" ဖိုင်ကို ထားပါ။",
        line, name, name, name
    )
}

pub(crate) fn lib_unknown_err(lib: &str, line: usize) -> String {
    format!("E085 လိုင်း {} တွင် \"{}\" ဆိုသော နည်းပညာများကို ရှာမတွေ့ပါ။", line, lib)
}

pub(crate) fn lib_fn_unknown_err(lib: &str, fn_name: &str, line: usize) -> String {
    format!(
        "E086 လိုင်း {} တွင် \"{}\" နည်းပညာများတွင် \"{}\" ဆိုသော အလုပ်ကို ရှာမတွေ့ပါ။",
        line, lib, fn_name
    )
}

fn lib_fn_argc(
    lib: &str,
    fn_name: &str,
    args: &[Expr],
    want: usize,
    line: usize,
) -> Result<(), String> {
    if args.len() == want {
        Ok(())
    } else {
        Err(format!(
            "E087 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် အချက် {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
            line,
            lib,
            fn_name,
            want,
            args.len()
        ))
    }
}

/// The same check as `lib_fn_argc`, for a function that takes an optional
/// trailing argument (`server.reply`'s content type, `server.redirect`'s
/// status).
fn lib_fn_argc_range(
    lib: &str,
    fn_name: &str,
    args: &[Expr],
    min: usize,
    max: usize,
    line: usize,
) -> Result<(), String> {
    if (min..=max).contains(&args.len()) {
        return Ok(());
    }
    let wants = if min == max {
        format!("{} ခု", min)
    } else {
        format!("{} မှ {} ခု", min, max)
    };
    Err(format!(
        "E087 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် အချက် {} လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
        line,
        lib,
        fn_name,
        wants,
        args.len()
    ))
}

fn lib_fn_argtype_err(lib: &str, fn_name: &str, line: usize) -> String {
    format!(
        "E090 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် ကိန်းဂဏန်း အချက် များ လိုအပ်ပါသည်။",
        line, lib, fn_name
    )
}

/// "this function wants a collection, not that scalar" -- raised when a
/// value-taking library function (e.g. `ကျပန်း ၏ တန်ဖိုး`) is handed
/// something like an int.
fn lib_fn_collection_err(lib: &str, fn_name: &str, line: usize) -> String {
    format!(
        "E092 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် စာရင်း, အစု, အုပ်စုသို့ စာသား အချက် တစ်ခု လိုအပ်ပါသည်။",
        line, lib, fn_name
    )
}

// --- variable-table hasher ---------------------------------------------------
//
// `env` is hashed on every variable read and every variable write, and its
// keys are very short identifiers -- exactly the case where the default
// SipHash-1-3 costs more than the lookup it is protecting. This is the public
// FxHash mixing step (rotate-xor-multiply per byte), the usual choice for
// compiler/interpreter symbol tables. It is not collision-resistant against
// adversarial keys, which is fine here: variable names come from the program's
// own source. `env` is never iterated, so the changed bucket order is not
// observable; `functions`, `classes` and the library tables keep the default
// hasher because they are looked up once, not per statement.
const FX_SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;




/// The variable table plus the undo log that gives every function call its
/// own scope.
///
/// A function body used to be run against a *copy* of the whole environment
/// (`let outer_env = self.env.clone()`), which meant one deep clone of every
/// variable in the program per call: 100k calls with 200 globals in scope
/// spent 1.4s in that clone alone (see `benchmarks/`). A call is now a
/// *frame* -- a mark into a shared undo log, filled in lazily by the first
/// write to each name and replayed when the frame ends. A call that writes
/// nothing allocates nothing at all, and one that only binds its parameters
/// allocates a couple of small log entries instead of a table.
///
/// Only the first write to a name within a frame is logged, whatever the old
/// value was: replaying that one entry either puts the previous value back or
/// drops the binding the frame created, which is the whole of what the
/// snapshot used to do. Writes made while no frame is active (top-level
/// statements) are not logged and simply stay.







/// Run a pure builtin on already-evaluated arguments.
///
/// One implementation means `len`, `sqrt` and the rest answer the same
/// everywhere, including their `E111` and wrong-argument messages.


/// Run a pure builtin on already-evaluated arguments.
///
/// Split out of `call_builtin` so the backend and the compiled runtime can
/// run the same code on a value: one implementation means `len`, `sqrt` and
/// the rest cannot drift, including their `E111` and wrong-argument
/// messages.
pub(crate) fn builtin_value_result(
    name: &str,
    args: &[Value],
    line: usize,
) -> Result<Value, String> {
    let one_arg = || -> Result<(), String> {
        if args.len() == 1 {
            Ok(())
        } else {
            Err(eng_builtin_err(
                line,
                name,
                &format!("အချက် တစ်ခုတည်း လိုအပ်ပါသည်၊ {} ရပါသည်", args.len()),
            ))
        }
    };
    let bad_arg = |detail: String| eng_builtin_err(line, name, &detail);

    match name {
        "len" => {
            one_arg()?;
            match &args[0] {
                // Characters, not bytes and not scalar values: one
                // Myanmar syllable is one character (src/text/mod.rs).
                Value::Str(s) => Ok(Value::Int(crate::text::len(s))),
                Value::List(items) | Value::Tuple(items) => Ok(Value::Int(items.len() as i64)),
                Value::Set(items) => Ok(Value::Int(items.len() as i64)),
                Value::Dict(pairs) => Ok(Value::Int(pairs.len() as i64)),
                other => Err(bad_arg(format!(
                    "စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်",
                    type_name_mm(other)
                ))),
            }
        }
        "abs" => {
            one_arg()?;
            match &args[0] {
                Value::Int(i) => Ok(Value::Int(i.abs())),
                Value::Float(f) => Ok(Value::Float(f.abs())),
                other => Err(bad_arg(format!(
                    "ကိန်း လိုအပ်ပါသည်၊ {} ရပါသည်",
                    type_name_mm(other)
                ))),
            }
        }
        "min" | "max" => {
            // Either a spread of values (`min(3, 1, 2)`) or one
            // collection to pick the smallest/largest element of.
            let candidates: Vec<Value> = if args.len() == 1 {
                match &args[0] {
                    Value::List(items) | Value::Tuple(items) => items.clone(),
                    Value::Set(items) => items.iter().map(|k| k.value().clone()).collect(),
                    other => vec![other.clone()],
                }
            } else {
                args.to_vec()
            };
            if candidates.is_empty() {
                return Err(bad_arg("အနည်းဆုံး တန်ဖိုး တစ်ခု လိုအပ်ပါသည်".to_string()));
            }
            let mut best = candidates[0].clone();
            for c in &candidates[1..] {
                let ord = value_ordering(&best, c, line, name)?;
                let replace = if name == "min" {
                    ord == std::cmp::Ordering::Greater
                } else {
                    ord == std::cmp::Ordering::Less
                };
                if replace {
                    best = c.clone();
                }
            }
            Ok(best)
        }
        "sqrt" => {
            one_arg()?;
            let f = as_f64(&args[0]).ok_or_else(|| {
                bad_arg(format!("ကိန်း လိုအပ်ပါသည်၊ {} ရပါသည်", type_name_mm(&args[0])))
            })?;
            if f < 0.0 {
                return Err(eng_sqrt_negative_err(line, &args[0]));
            }
            Ok(Value::Float(f.sqrt()))
        }
        "floor" | "ceil" | "round" => {
            one_arg()?;
            let f = as_f64(&args[0]).ok_or_else(|| {
                bad_arg(format!("ကိန်း လိုအပ်ပါသည်၊ {} ရပါသည်", type_name_mm(&args[0])))
            })?;
            let rounded = match name {
                "floor" => f.floor(),
                "ceil" => f.ceil(),
                _ => f.round(),
            };
            Ok(Value::Int(rounded as i64))
        }
        "upper" | "lower" | "trim" => {
            one_arg()?;
            match &args[0] {
                Value::Str(s) => Ok(Value::Str(match name {
                    "upper" => s.to_uppercase(),
                    "lower" => s.to_lowercase(),
                    _ => s.trim().to_string(),
                })),
                other => Err(bad_arg(format!(
                    "စာသား လိုအပ်ပါသည်၊ {} ရပါသည်",
                    type_name_mm(other)
                ))),
            }
        }
        "contains" => {
            if args.len() != 2 {
                return Err(bad_arg(format!("အချက် နှစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            let needle = &args[1];
            let found = match &args[0] {
                Value::Str(s) => match needle {
                    Value::Str(n) => s.contains(n.as_str()),
                    other => {
                        return Err(bad_arg(format!(
                            "ရှာဖွေမည့် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်",
                            type_name_mm(other)
                        )))
                    }
                },
                Value::List(items) | Value::Tuple(items) => {
                    items.iter().any(|v| value_eq(v, needle))
                }
                // Sets and dict keys are hashed now: one probe instead of
                // a scan, with the same equality rule (`Key` compares
                // through `value_eq`).
                Value::Set(items) => items.contains(&Key::new(needle.clone())),
                Value::Dict(pairs) => pairs.contains_key(&Key::new(needle.clone())),
                other => {
                    return Err(bad_arg(format!(
                        "ပထမ အချက်သည် စာသား သို့မဟုတ် စုစည်းမှု ဖြစ်ရပါမည်၊ {} ရပါသည်",
                        type_name_mm(other)
                    )))
                }
            };
            Ok(Value::Bool(found))
        }
        "split" => {
            if args.len() != 2 {
                return Err(bad_arg(format!("အချက် နှစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            match (&args[0], &args[1]) {
                (Value::Str(s), Value::Str(sep)) => {
                    // An empty separator splits into characters -- one
                    // grapheme cluster per item, so a Myanmar syllable is
                    // never cut in half.
                    let parts: Vec<Value> = if sep.is_empty() {
                        crate::text::clusters(s)
                            .into_iter()
                            .map(|c| Value::Str(c.to_string()))
                            .collect()
                    } else {
                        s.split(sep.as_str())
                            .map(|p| Value::Str(p.to_string()))
                            .collect()
                    };
                    Ok(Value::List(parts))
                }
                _ => Err(bad_arg(
                    "ခွဲရမည့် စာသား နှင့် ခွဲခြားမည့် စာသား နှစ်ခု လိုအပ်ပါသည်".to_string(),
                )),
            }
        }
        "join" => {
            if args.len() != 2 {
                return Err(bad_arg(format!("အချက် နှစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            let sep = match &args[1] {
                Value::Str(s) => s.clone(),
                other => {
                    return Err(bad_arg(format!(
                        "ခွဲခြားမည့် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်",
                        type_name_mm(other)
                    )))
                }
            };
            match &args[0] {
                Value::List(items) | Value::Tuple(items) => {
                    let text = items
                        .iter()
                        .map(display)
                        .collect::<Vec<String>>()
                        .join(&sep);
                    Ok(Value::Str(text))
                }
                Value::Set(items) => {
                    let text = items
                        .iter()
                        .map(|k| display(k.value()))
                        .collect::<Vec<String>>()
                        .join(&sep);
                    Ok(Value::Str(text))
                }
                other => Err(bad_arg(format!(
                    "ပထမ အချက်သည် စုစည်းမှု ဖြစ်ရပါမည်၊ {} ရပါသည်",
                    type_name_mm(other)
                ))),
            }
        }
        "replace" => {
            if args.len() != 3 {
                return Err(bad_arg(format!("အချက် သုံးခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            match (&args[0], &args[1], &args[2]) {
                (Value::Str(s), Value::Str(from), Value::Str(to)) => {
                    // An empty `from` would insert `to` between every
                    // character; returning the text unchanged is the
                    // least surprising answer.
                    if from.is_empty() {
                        Ok(Value::Str(s.clone()))
                    } else {
                        Ok(Value::Str(s.replace(from.as_str(), to)))
                    }
                }
                _ => Err(bad_arg(
                    "စာသား သုံးခု လိုအပ်ပါသည် — မူရင်းစာသား၊ ရှာရမည့်စာသား၊ အစားထိုးမည့်စာသား".to_string(),
                )),
            }
        }
        "find" | "index_of" => {
            if args.len() != 2 {
                return Err(bad_arg(format!("အချက် နှစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            match (&args[0], &args[1]) {
                (Value::Str(s), Value::Str(needle)) => {
                    // Character index, not a byte offset: Myanmar text is
                    // multi-byte in UTF-8 and one syllable spans several
                    // scalar values, so `find` counts the same clusters
                    // `len` and `s[i]` do.
                    Ok(Value::Int(crate::text::find(s, needle)))
                }
                _ => Err(bad_arg(
                    "ရှာဖွေမည့် စာသား နှင့် ရှာရမည့် စာသား နှစ်ခု လိုအပ်ပါသည်".to_string(),
                )),
            }
        }
        "starts_with" | "ends_with" => {
            if args.len() != 2 {
                return Err(bad_arg(format!("အချက် နှစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", args.len())));
            }
            match (&args[0], &args[1]) {
                (Value::Str(s), Value::Str(part)) => {
                    Ok(Value::Bool(if name == "starts_with" {
                        s.starts_with(part.as_str())
                    } else {
                        s.ends_with(part.as_str())
                    }))
                }
                _ => Err(bad_arg("စာသား နှင့် ရှာရမည့် စာသား နှစ်ခု လိုအပ်ပါသည်".to_string())),
            }
        }
        "keys" | "values" | "entries" => {
            one_arg()?;
            match &args[0] {
                Value::Dict(pairs) => {
                    let items: Vec<Value> = match name {
                        "keys" => pairs.keys().map(|k| k.value().clone()).collect(),
                        "values" => pairs.values().cloned().collect(),
                        _ => pairs
                            .iter()
                            .map(|(k, v)| Value::Tuple(vec![k.value().clone(), v.clone()]))
                            .collect(),
                    };
                    Ok(Value::List(items))
                }
                other => Err(bad_arg(format!(
                    "အဘိဓာန် လိုအပ်ပါသည်၊ {} ရပါသည်",
                    type_name_mm(other)
                ))),
            }
        }
        "slice" => {
            // `slice(xs, start)` / `slice(xs, start, end)` -- a copy, the
            // end exclusive, and both ends clamped to the length (unlike
            // `xs[i]`, which refuses an out-of-range index).
            if args.len() < 2 || args.len() > 3 {
                return Err(bad_arg(format!(
                    "စုစည်းမှု၊ စတင်ချက် နှင့် ရွေးချယ်နိုင်သော အဆုံးချက် လိုအပ်ပါသည်၊ အချက် {} ခု ရပါသည်",
                    args.len()
                )));
            }
            let len = match &args[0] {
                Value::Str(s) => crate::text::len(s),
                Value::List(items) | Value::Tuple(items) => items.len() as i64,
                Value::Set(items) => items.len() as i64,
                other => {
                    return Err(bad_arg(format!(
                        "စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်",
                        type_name_mm(other)
                    )))
                }
            };
            let start = index_as_int(&args[1], line)?;
            let end = match args.get(2) {
                Some(v) => index_as_int(v, line)?,
                None => len,
            };
            if start < 0 || end < 0 {
                return Err(bad_arg(format!(
                    "အနုတ်မဟုတ်သော အညွှန်းများ လိုအပ်ပါသည်၊ စတင် {} နှင့် အဆုံး {} ရပါသည်",
                    start, end
                )));
            }
            // Both ends are clamped, and a start past the end is an empty
            // result rather than an error -- `slice(xs, 99)` on a short
            // value is a reasonable "nothing there".
            let start = start.min(len) as usize;
            let end = end.min(len) as usize;
            let start = start.min(end);
            match &args[0] {
                Value::Str(s) => Ok(Value::Str(crate::text::slice(s, start, end))),
                Value::List(items) | Value::Tuple(items) => {
                    Ok(Value::List(items[start..end].to_vec()))
                }
                Value::Set(items) => Ok(Value::List(
                    items
                        .iter()
                        .skip(start)
                        .take(end - start)
                        .map(|k| k.value().clone())
                        .collect(),
                )),
                _ => unreachable!("the length match above rejected everything else"),
            }
        }
        "sum" => {
            one_arg()?;
            let items: Vec<&Value> = match &args[0] {
                Value::List(items) | Value::Tuple(items) => items.iter().collect(),
                Value::Set(items) => items.iter().map(|k| k.value()).collect(),
                other => {
                    return Err(bad_arg(format!(
                        "ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်",
                        type_name_mm(other)
                    )))
                }
            };
            let mut total = 0.0f64;
            let mut all_int = true;
            for item in items {
                match item {
                    Value::Int(i) => total += *i as f64,
                    Value::Float(f) => {
                        all_int = false;
                        total += *f;
                    }
                    other => {
                        return Err(bad_arg(format!(
                            "ကိန်းများ လိုအပ်ပါသည်၊ {} ရပါသည်",
                            type_name_mm(other)
                        )))
                    }
                }
            }
            Ok(if all_int {
                Value::Int(total as i64)
            } else {
                Value::Float(total)
            })
        }
        "enumerate" => {
            one_arg()?;
            let items: Vec<Value> = match &args[0] {
                Value::List(items) | Value::Tuple(items) => items.clone(),
                Value::Set(items) => items.iter().map(|k| k.value().clone()).collect(),
                Value::Str(s) => crate::text::clusters(s)
                    .into_iter()
                    .map(|c| Value::Str(c.to_string()))
                    .collect(),
                other => {
                    return Err(bad_arg(format!(
                        "စုစည်းမှု သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်",
                        type_name_mm(other)
                    )))
                }
            };
            Ok(Value::List(
                items
                    .into_iter()
                    .enumerate()
                    .map(|(i, v)| Value::Tuple(vec![Value::Int(i as i64), v]))
                    .collect(),
            ))
        }
        // The conversion builtins: one argument, converted by the same
        // code the rest of the interpreter uses.
        _ => match convert_target(name) {
            Some(target) => {
                one_arg()?;
                convert_value(&args[0], target, line)
            }
            None => Err(eng_unknown_fn_err(line, name)),
        },
    }
}


/// Does a `<name> ကို ဖမ်းပါ` clause with `name` select this error? The
/// built-in codes match exactly; a raised error also answers to its identity.
pub(crate) fn error_matches(msg: &str, name: &str) -> bool {
    extract_error_code(msg) == name || raised_identity(msg) == Some(name)
}

/// What a catch clause binds: a raised error's message, otherwise its code.
pub(crate) fn error_binding(msg: &str) -> String {
    match raised_payload(msg) {
        Some(payload) => payload.to_string(),
        None => extract_error_code(msg),
    }
}

pub(crate) fn index_as_int(v: &Value, line: usize) -> Result<i64, String> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Float(f) if f.fract() == 0.0 => Ok(*f as i64),
        _ => Err(format!("E048 လိုင်း {} တွင် အညွှန်းသည် ကိန်းပြည့် ဖြစ်ရပါမည်။", line)),
    }
}

fn get_seq_item(items: &[Value], idx: i64, line: usize) -> Result<Value, String> {
    if idx < 0 {
        return Err(format!(
            "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
            line, idx
        ));
    }
    items.get(idx as usize).cloned().ok_or_else(|| {
        format!(
            "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
            line, idx
        )
    })
}

fn index_seq(items: &[Value], keys: &[Value], line: usize) -> Result<Value, String> {
    match keys {
        [i] => {
            let idx = index_as_int(i, line)?;
            get_seq_item(items, idx, line)
        }
        [row_k, col_k] => {
            let row = index_as_int(row_k, line)?;
            let col = index_as_int(col_k, line)?;
            match get_seq_item(items, row, line)? {
                Value::List(cols) | Value::Tuple(cols) => get_seq_item(&cols, col, line),
                other => Err(format!(
                    "E054 လိုင်း {} တွင် {} ကို [row, column] ဖြင့် အညွှန်း ယူ၍မရပါ။",
                    line,
                    type_name_mm(&other)
                )),
            }
        }
        _ => Err(format!("E050 လိုင်း {} တွင် အညွှန်း အရေအတွက်မှားနေပါသည်။", line)),
    }
}

/// A position that must already exist (a read, or a write into a table's
/// row). A write to an ordered collection goes through `write_seq_item`
/// instead, which also takes the position just past the end.
pub(crate) fn seq_slot(len: usize, idx: i64, line: usize) -> Result<usize, String> {
    if idx < 0 || idx as usize >= len {
        return Err(format!(
            "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
            line, idx
        ));
    }
    Ok(idx as usize)
}

/// Write `value` at `idx` in an ordered collection, creating the item when it
/// is missing: an index that already holds a value is replaced, and the
/// position just past the end appends. A write never leaves a gap, so an
/// index past the end is `E049`.
fn write_seq_item(
    items: &mut Vec<Value>,
    idx: i64,
    value: Value,
    line: usize,
) -> Result<(), String> {
    if idx < 0 || idx as usize > items.len() {
        return Err(format!(
            "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
            line, idx
        ));
    }
    let slot = idx as usize;
    if slot == items.len() {
        items.push(value);
    } else {
        items[slot] = value;
    }
    Ok(())
}

/// Write `value` into a set at position `idx`, which works like an ordered
/// write -- the position is replaced, and the position just past the end adds
/// a new member -- except that a set never holds a value twice. Writing a
/// value that is already a member elsewhere drops the written position, so
/// the member keeps the position it already had.
fn write_set_item(
    members: &mut Rc<IndexSet<Key>>,
    idx: i64,
    value: Value,
    line: usize,
) -> Result<(), String> {
    if idx < 0 || idx as usize > members.len() {
        return Err(format!(
            "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
            line, idx
        ));
    }
    let slot = idx as usize;
    let key = Key::new(value);
    let set = Rc::make_mut(members);
    if slot < set.len() && set.get_index(slot) == Some(&key) {
        return Ok(());
    }
    match set.get_index_of(&key) {
        // The value is already a member: keep it where it first appeared and
        // drop the written position, so the set stays unique.
        Some(other) if other != slot => {
            set.shift_remove_index(slot);
        }
        _ if slot == set.len() => {
            set.insert(key);
        }
        _ => {
            set.shift_remove_index(slot);
            set.shift_insert(slot, key);
        }
    }
    Ok(())
}

/// Write `value` into `base` at `keys`. A list or tuple takes one index (or a
/// `[row, column]` pair that writes into a table's inner collection), a dict
/// takes a key, and a set takes a position. Every one of them creates the
/// item when it is missing: a list or tuple appends at the position just past
/// its end, a dict adds a new key, and a set adds a new member. Text stays
/// fixed, so writing a character is `E139`.
pub(crate) fn set_index(
    base: &mut Value,
    keys: &[Value],
    value: Value,
    line: usize,
) -> Result<(), String> {
    match base {
        Value::List(items) | Value::Tuple(items) => match keys {
            [only] => write_seq_item(items, index_as_int(only, line)?, value, line),
            [row_key, rest @ ..] => {
                let row = index_as_int(row_key, line)?;
                let slot = seq_slot(items.len(), row, line)?;
                set_index(&mut items[slot], rest, value, line)
            }
            [] => Err(format!("E050 လိုင်း {} တွင် အညွှန်း အရေအတွက်မှားနေပါသည်။", line)),
        },
        Value::Dict(pairs) => {
            if keys.len() != 1 {
                return Err(format!(
                    "E052 လိုင်း {} တွင် အဘိဓာန်ကို သော့ တစ်ခုဖြင့်သာ အညွှန်း ယူရပါမည်။",
                    line
                ));
            }
            // `insert` updates a key where it sits and appends a new one,
            // which is the rule the linear version had. `make_mut` copies the
            // map only when another binding still shares it, so a write to a
            // value nothing else holds stays in place.
            Rc::make_mut(pairs).insert(Key::new(keys[0].clone()), value);
            Ok(())
        }
        Value::Str(_) => Err(format!(
            "E139 လိုင်း {} တွင် စာသား၏ အက္ခရာကို ပြောင်း၍မရပါ။ စာသားအသစ်တစ်ခု ဖန်တီးပါ။",
            line
        )),
        Value::Set(members) => match keys {
            [only] => write_set_item(members, index_as_int(only, line)?, value, line),
            _ => Err(format!("E050 လိုင်း {} တွင် အညွှန်း အရေအတွက်မှားနေပါသည်။", line)),
        },
        other => Err(format!(
            "E051 လိုင်း {} တွင် {} ကို အညွှန်း ယူ၍မရပါ။",
            line,
            type_name_mm(other)
        )),
    }
}

/// Sorts a list in place, in ascending order. `sort_by` cannot return an
/// error, so the first comparison failure is parked and reported after the
/// pass instead of aborting in the middle of it.
pub(crate) fn sort_items(items: &mut [Value], line: usize, name: &str) -> Result<(), String> {
    let mut failure: Option<String> = None;
    items.sort_by(|a, b| {
        if failure.is_some() {
            return std::cmp::Ordering::Equal;
        }
        match value_ordering(a, b, line, name) {
            Ok(ordering) => ordering,
            Err(e) => {
                failure = Some(e);
                std::cmp::Ordering::Equal
            }
        }
    });
    match failure {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn index_target_err(line: usize) -> String {
    format!(
        "E138 လိုင်း {} တွင် ဤနေရာ၌ အညွှန်းကို သတ်မှတ်၍မရပါ။ ပြောင်းလိုသော စာရင်းကို ကိန်းရှင် တစ်ခုတွင် ထားပါ။",
        line
    )
}

pub(crate) fn index_value(base: &Value, keys: &[Value], line: usize) -> Result<Value, String> {
    match base {
        Value::List(items) | Value::Tuple(items) => index_seq(items, keys, line),
        // A set is fixed and unordered for writing, but reading `s[i]` by
        // position still works: the position is the insertion order.
        Value::Set(items) => {
            let items: Vec<Value> = items.iter().map(|k| k.value().clone()).collect();
            index_seq(&items, keys, line)
        }
        // One index picks one character -- a grapheme cluster, so `s[0]` of
        // `မြန်မာ` is `မြ` rather than the consonant alone.
        Value::Str(s) => {
            if keys.len() != 1 {
                return Err(format!("E050 လိုင်း {} တွင် အညွှန်း အရေအတွက်မှားနေပါသည်။", line));
            }
            let idx = index_as_int(&keys[0], line)?;
            if idx < 0 {
                return Err(format!(
                    "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
                    line, idx
                ));
            }
            crate::text::at(s, idx as usize)
                .map(|c| Value::Str(c.to_string()))
                .ok_or_else(|| {
                    format!(
                        "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
                        line, idx
                    )
                })
        }
        Value::Dict(pairs) => {
            if keys.len() != 1 {
                return Err(format!(
                    "E052 လိုင်း {} တွင် အဘိဓာန်ကို သော့ တစ်ခုဖြင့်သာ အညွှန်း ယူရပါမည်။",
                    line
                ));
            }
            let key = &keys[0];
            pairs
                .get(&Key::new(key.clone()))
                .cloned()
                .ok_or_else(|| format!("E053 လိုင်း {} တွင် သော့ {} ကို ရှာမတွေ့ပါ။", line, repr(key)))
        }
        other => Err(format!(
            "E051 လိုင်း {} တွင် {} ကို အညွှန်း ယူ၍မရပါ။",
            line,
            type_name_mm(other)
        )),
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(*f as i64),
        _ => None,
    }
}

fn loop_not_numeric_err(line: usize) -> String {
    format!(
        "E044 လိုင်း {} တွင် for ကွင်း၏ အစ/အဆုံး/အဆင့် တန်ဖိုးများသည် ကိန်းဂဏန်း ဖြစ်ရပါမည်။",
        line
    )
}

fn loop_not_iterable_err(line: usize, type_name: &str) -> String {
    format!(
        "E045 လိုင်း {} တွင် {} ကို for ကွင်းဖြင့် ထပ်ခါထပ်ခါ လည်ပတ်၍မရပါ။",
        line, type_name
    )
}

fn cmp_type_err(line: usize, t1: &str, t2: &str, op: &str) -> String {
    format!(
        "E042 လိုင်း {} တွင် {} နှင့် {} ကို \"{}\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
        line, t1, t2, op
    )
}

/// Read a field off a class object. `<obj> ၏ <field>` and `<obj>.<field>`
/// are the same access; a missing field is E082 and a value that is not an
/// object at all is E083.
pub(crate) fn field_of(v: &Value, field: &str, line: usize) -> Result<Value, String> {
    match v {
        Value::Object(o) => o
            .fields
            .iter()
            .find(|(k, _)| k == field)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| format!("E082 လိုင်း {} တွင် အရာဝတ္ထု ၌ \"{}\" ဆိုသော အကွက် မရှိပါ။", line, field)),
        other => Err(format!(
            "E083 လိုင်း {} တွင် {} အပေါ် \"၏\" / \".\" ဖြင့် အကွက် ဖတ်၍မရပါ (Object တစ်ခု ဖြစ်ရပါမည်)။",
            line,
            type_name_mm(other)
        )),
    }
}

/// One operand of `&&`, `||` or `!`. Only a real bool is accepted: numbers,
/// strings and collections are not implicitly truthy, which is the same rule
/// a bare condition value follows (see `eval_cond_atom`, E043).
#[inline]
fn bool_operand(v: &Value, line: usize) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        other => Err(format!(
            "E043 လိုင်း {} တွင် {} တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။",
            line,
            type_name_mm(other)
        )),
    }
}

/// Evaluate one comparison ("<", ">", "==", "!=", "<=", ">=") between two
/// already-evaluated values. Equality/inequality works for any pair of
/// values (structural comparison); ordering comparisons require both sides
/// to be numeric, or both sides to be strings (lexicographic order).
#[inline]
fn compare_values(lhs: &Value, rhs: &Value, op: &str, line: usize) -> Result<bool, String> {
    match op {
        "==" => return Ok(value_eq(lhs, rhs)),
        "!=" => return Ok(!value_eq(lhs, rhs)),
        _ => {}
    }
    // "<" ">" "<=" ">=": numbers order numerically, strings
    // lexicographically. The number pair is taken apart in one match instead
    // of two `as_f64` calls plus the ordering match, which is what a loop
    // condition does on every iteration.
    match (lhs, rhs) {
        (Value::Int(a), Value::Int(b)) => return Ok(ord(*a as f64, *b as f64, op)),
        (Value::Float(a), Value::Float(b)) => return Ok(ord(*a, *b, op)),
        (Value::Int(a), Value::Float(b)) => return Ok(ord(*a as f64, *b, op)),
        (Value::Float(a), Value::Int(b)) => return Ok(ord(*a, *b as f64, op)),
        (Value::Str(a), Value::Str(b)) => {
            return Ok(match op {
                "<" => a < b,
                ">" => a > b,
                "<=" => a <= b,
                ">=" => a >= b,
                _ => unreachable!(),
            })
        }
        _ => {}
    }
    Err(cmp_type_err(line, type_name_mm(lhs), type_name_mm(rhs), op))
}

/// One ordering comparison on two numbers; the operator was checked by the
/// caller (`compare_values`), which only forwards "<", ">", "<=" and ">=".
#[inline]
fn ord(a: f64, b: f64, op: &str) -> bool {
    match op {
        "<" => a < b,
        ">" => a > b,
        "<=" => a <= b,
        ">=" => a >= b,
        _ => unreachable!(),
    }
}

/// The arithmetic `arith` answers without calling `binary_op`: the `+ - *`
/// of two ints or two floats. Their result is exactly what `binary_op`
/// produces for the same pair (including its release-mode overflow
/// behavior), and `None` sends everything else -- strings, mixed types,
/// division, remainder, powers, floor-division -- to `binary_op`, which owns
/// those cases and their error messages.
#[inline]
fn numeric_fold(lv: &Value, rv: &Value, op: char) -> Option<Value> {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => match op {
            '+' => Some(Value::Int(a + b)),
            '-' => Some(Value::Int(a - b)),
            '*' => Some(Value::Int(a * b)),
            _ => None,
        },
        (Value::Float(a), Value::Float(b)) => match op {
            '+' => Some(Value::Float(a + b)),
            '-' => Some(Value::Float(a - b)),
            '*' => Some(Value::Float(a * b)),
            _ => None,
        },
        _ => None,
    }
}

/// Two-operand arithmetic for the interpreter's hot paths: the common pairs
/// are answered inline, everything else is `binary_op`.
#[inline]
fn arith(
    lv: &Value,
    rv: &Value,
    op: char,
    line: usize,
    var_ctx: Option<&str>,
) -> Result<Value, String> {
    match numeric_fold(lv, rv, op) {
        Some(v) => Ok(v),
        None => binary_op(lv, rv, op, line, var_ctx),
    }
}

fn binary_op(
    lv: &Value,
    rv: &Value,
    op: char,
    line: usize,
    var_ctx: Option<&str>,
) -> Result<Value, String> {
    let type_err = || -> String {
        let (t1, t2) = (type_name_mm(lv), type_name_mm(rv));
        let opn = op_name_mm(op);
        match var_ctx {
            Some(name) => format!(
                "E040 လိုင်း {} ၏ \"{}\"၌ {} နှင့် {} ကို {}၍မရပါ။",
                line, name, t1, t2, opn
            ),
            None => format!("E040 လိုင်း {} တွင် {} နှင့် {} ကို {}၍မရပါ။", line, t1, t2, opn),
        }
    };

    match (lv, rv) {
        (Value::Str(a), Value::Str(b)) => {
            if op == '+' {
                Ok(Value::Str(format!("{}{}", a, b)))
            } else {
                Err(type_err())
            }
        }
        (Value::Int(a), Value::Int(b)) => match op {
            '+' => Ok(Value::Int(a + b)),
            '-' => Ok(Value::Int(a - b)),
            '*' => Ok(Value::Int(a * b)),
            '/' => {
                if *b == 0 {
                    Err(format!("E036 လိုင်း {} တွင် သုညဖြင့် စား၍မရပါ။", line))
                } else {
                    Ok(Value::Float(*a as f64 / *b as f64))
                }
            }
            '%' => {
                if *b == 0 {
                    Err(format!("E038 လိုင်း {} တွင် သုညဖြင့် ကြွင်းကိန်းရှာ၍မရပါ။", line))
                } else {
                    Ok(Value::Int(a.rem_euclid(*b)))
                }
            }
            '^' => {
                if *b >= 0 {
                    match (*a).checked_pow(*b as u32) {
                        Some(v) => Ok(Value::Int(v)),
                        None => Ok(Value::Float((*a as f64).powf(*b as f64))),
                    }
                } else {
                    Ok(Value::Float((*a as f64).powf(*b as f64)))
                }
            }
            '\\' => {
                if *b == 0 {
                    Err(format!("E073 လိုင်း {} တွင် သုညဖြင့် အပြည့်ကိန်းစား၍မရပါ။", line))
                } else {
                    Ok(Value::Int((*a as f64 / *b as f64).floor() as i64))
                }
            }
            _ => Err(type_err()),
        },
        (Value::Int(a), Value::Float(b)) => numeric_op(*a as f64, *b, op, line),
        (Value::Float(a), Value::Int(b)) => numeric_op(*a, *b as f64, op, line),
        (Value::Float(a), Value::Float(b)) => numeric_op(*a, *b, op, line),
        _ => Err(type_err()),
    }
}

fn numeric_op(a: f64, b: f64, op: char, line: usize) -> Result<Value, String> {
    match op {
        '+' => Ok(Value::Float(a + b)),
        '-' => Ok(Value::Float(a - b)),
        '*' => Ok(Value::Float(a * b)),
        '/' => {
            if b == 0.0 {
                Err(format!("E037 လိုင်း {} တွင် သုညဖြင့် စား၍မရပါ။", line))
            } else {
                Ok(Value::Float(a / b))
            }
        }
        '%' => {
            if b == 0.0 {
                Err(format!("E039 လိုင်း {} တွင် သုညဖြင့် ကြွင်းကိန်းရှာ၍မရပါ။", line))
            } else {
                Ok(Value::Float(a.rem_euclid(b)))
            }
        }
        '^' => Ok(Value::Float(a.powf(b))),
        '\\' => {
            if b == 0.0 {
                Err(format!("E074 လိုင်း {} တွင် သုညဖြင့် အပြည့်ကိန်းစား၍မရပါ။", line))
            } else {
                Ok(Value::Float((a / b).floor()))
            }
        }
        _ => unreachable!(),
    }
}

// --- eng library (English-spelled declarations) helpers ---

/// Human-readable type family name for eng error messages: `int` and
/// `float` both accept any number, so they share one phrasing.
pub(crate) fn eng_type_expectation(type_name: &str) -> &'static str {
    match type_name {
        "int" | "float" => "ကိန်း",
        "str" => "စာသား",
        "bool" => "မှန် သို့မဟုတ် မှား",
        _ => "ကြေညာထားသော အမျိုးအစား၏ တန်ဖိုး",
    }
}

/// Error for assigning (or redeclaring) a name that was declared with the
/// eng `pin` form. Raised from any assignment path -- Myanmar sentence
/// forms included -- so `pin` really is immutable for the whole program.
pub(crate) fn eng_const_reassign_err(name: &str, line: usize) -> String {
    format!(
        "E104 လိုင်း {} တွင် \"{}\" ကို 'pin' ဖြင့် ကြေညာထားသဖြင့် ပြန်မသတ်မှတ်နိုင်ပါ။",
        line, name
    )
}

/// Error for console input that doesn't parse as the declared type.
fn eng_input_convert_err(line: usize, text: &str, type_name: &str) -> String {
    format!(
        "E107 လိုင်း {} တွင် ထည့်သွင်းလိုက်သော \"{}\" ကို {} အဖြစ် ပြောင်း၍မရပါ။",
        line,
        text,
        eng_type_expectation(type_name)
    )
}

/// Coerce one line of console input to an eng-declared type. `str` keeps
/// the raw text; `int`/`float` parse numbers; `bool` accepts true/false
/// (any casing) plus the 1/0 spellings.
pub(crate) fn coerce_eng_input(text: &str, type_name: &str, line: usize) -> Result<Value, String> {
    match type_name {
        "str" => Ok(Value::Str(text.to_string())),
        "int" => text
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| eng_input_convert_err(line, text, type_name)),
        "float" => text
            .parse::<f64>()
            .map(Value::Float)
            .map_err(|_| eng_input_convert_err(line, text, type_name)),
        "bool" => match text {
            "true" | "True" | "1" => Ok(Value::Bool(true)),
            "false" | "False" | "0" => Ok(Value::Bool(false)),
            _ => Err(eng_input_convert_err(line, text, type_name)),
        },
        _ => Err(eng_input_convert_err(line, text, type_name)),
    }
}

/// Membership, as the `in` / `ထဲ` operator evaluates it: a string searches
/// for a substring, a list / tuple / set for an equal item, and a dict for a
/// key -- the same rules as the `contains(xs, x)` builtin.
pub(crate) fn value_contains(
    haystack: &Value,
    needle: &Value,
    line: usize,
) -> Result<bool, String> {
    match haystack {
        Value::Str(s) => match needle {
            Value::Str(n) => Ok(s.contains(n.as_str())),
            other => Err(format!(
                "E110 လိုင်း {} တွင် `in` အတွက် ရှာဖွေမည့် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်။",
                line,
                type_name_mm(other)
            )),
        },
        Value::List(items) | Value::Tuple(items) => Ok(items.iter().any(|v| value_eq(v, needle))),
        Value::Set(items) => Ok(items.contains(&Key::new(needle.clone()))),
        Value::Dict(pairs) => Ok(pairs.contains_key(&Key::new(needle.clone()))),
        other => Err(format!(
            "E110 လိုင်း {} တွင် `in` ၏ ဘယ်ဘက်တွင် စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ {} ရပါသည်။",
            line,
            type_name_mm(other)
        )),
    }
}

/// The English builtin that a Myanmar spelling names, or the name itself when
/// it is not a Myanmar builtin alias. Every place that recognises a builtin
/// (the native backend, the type checker, the value model) passes the name
/// through this map, so one spelling cannot work in one place and fail in
/// another.
pub(crate) fn canonical_builtin(name: &str) -> &str {
    match name {
        "အရေအတွက်" => "len",
        "ထည့်" => "push",
        "ထုတ်" => "pop",
        "ဖယ်" => "remove",
        "စဉ်" => "sort",
        "ပြောင်းပြန်" => "reverse",
        "စုစုပေါင်း" => "sum",
        "အငယ်ဆုံး" => "min",
        "အကြီးဆုံး" => "max",
        "ခွဲ" => "split",
        "ပေါင်းစပ်" => "join",
        "အစားထိုး" => "replace",
        "ရှာ" => "find",
        "ပါဝင်" => "contains",
        "ဘေးရှင်း" => "trim",
        "အကြီးစာလုံး" => "upper",
        "အသေးစာလုံး" => "lower",
        other => other,
    }
}

/// The eng library's built-in helpers. They're core syntax, so they work
/// without importing anything.
pub(crate) fn is_eng_builtin(name: &str) -> bool {
    let name = canonical_builtin(name);
    matches!(
        name,
        "len"
            | "abs"
            | "min"
            | "max"
            | "sqrt"
            | "floor"
            | "ceil"
            | "round"
            | "upper"
            | "lower"
            | "trim"
            | "contains"
            | "split"
            | "join"
            | "replace"
            | "find"
            | "index_of"
            | "starts_with"
            | "ends_with"
            | "keys"
            | "values"
            | "entries"
            | "enumerate"
            | "slice"
            | "sum"
            | "map"
            | "filter"
            | "reduce"
            | "push"
            | "append"
            | "pop"
            | "insert"
            | "remove"
            | "sort"
            | "reverse"
    ) || convert_target(name).is_some()
}

/// The builtins that change the list their first argument names, rather than
/// returning a new one. See `call_mutating_builtin`.
pub(crate) fn is_mutating_builtin(name: &str) -> bool {
    let name = canonical_builtin(name);
    matches!(
        name,
        "push" | "append" | "pop" | "insert" | "remove" | "sort"
    )
}

/// The conversion builtins that replaced the `<value> ကို <type> သို့
/// ပြောင်းပါ။` sentence: `<value>` in, the converted value out. Both
/// spellings of a conversion answer to the same target name, and every one
/// of them runs through `convert_value` -- so `str(x)` and `စာ(x)` cannot
/// drift apart, and a failure is always that function's E055.
fn convert_target(name: &str) -> Option<&'static str> {
    match name {
        "ကိန်း" | "digits" => Some(TYPE_NUM),
        "ကိန်းပြည့်" | "int" => Some(TYPE_INT),
        "ဒဿမ" | "ဒဿမကိန်း" | "float" => Some(TYPE_FLOAT),
        "ဘူးလ်" | "ဘူလ်" | "bool" => Some(TYPE_BOOL),
        "စာ" | "စာသား" | "str" => Some(TYPE_STR),
        _ => None,
    }
}

/// The `<value> သည် ကိန်း` test on text: the same rule as `ကိန်း(text)`,
/// so trimmed text that reads as an int or a float (sign, digits or a
/// fraction, an exponent, `inf`/`infinity`/`nan` in any case) is accepted.
pub(crate) fn is_number_text(text: &str) -> bool {
    let t = text.trim();
    t.parse::<i64>().is_ok() || t.parse::<f64>().is_ok()
}

/// Enforce an eng declaration's type rule on a value and coerce an int to
/// float for a `:float` annotation (`pi :float = 3;` holds 3.0). Shared by
/// every eng declaration form, loop-value declarations included.
pub(crate) fn check_eng_value(
    name: &str,
    type_name: &str,
    v: Value,
    line: usize,
) -> Result<Value, String> {
    // A callable (a library function bound to a name) may be declared under
    // any type: the annotation describes the value the function returns,
    // which is enforced when it is actually called.
    if matches!(v, Value::Callable(_)) {
        return Ok(v);
    }
    // int accepts floats the way the rest of Akkhara does: int/float are one
    // numeric family.
    let type_ok = match type_name {
        "int" | "float" => matches!(v, Value::Int(_) | Value::Float(_)),
        "str" => matches!(v, Value::Str(_)),
        "bool" => matches!(v, Value::Bool(_)),
        _ => false,
    };
    if !type_ok {
        return Err(format!(
            "E103 လိုင်း {} တွင် {} ကို \"{}\" သို့ သတ်မှတ်၍မရပါ (:{} ဟု ကြေညာထားသဖြင့် တန်ဖိုးသည် {} ဖြစ်ရပါမည်)။",
            line,
            type_name_mm(&v),
            name,
            type_name,
            eng_type_expectation(type_name)
        ));
    }
    Ok(if type_name == "float" {
        match v {
            Value::Int(i) => Value::Float(i as f64),
            other => other,
        }
    } else {
        v
    })
}

/// The value an eng declaration seeds before its `loop { ... }` runs, so the
/// body has something to accumulate into.
pub(crate) fn eng_type_default(type_name: &str) -> Value {
    match type_name {
        "int" => Value::Int(0),
        "float" => Value::Float(0.0),
        "str" => Value::Str(String::new()),
        _ => Value::Bool(false),
    }
}

/// Error for a `pin` name that would redeclare an existing variable.
pub(crate) fn eng_pin_redeclare_err(name: &str, line: usize) -> String {
    format!(
        "E105 လိုင်း {} တွင် pin \"{}\" သည် ရှိပြီးသား ကိန်းရှင်ကို ထပ်ကြေညာ၍ မရပါ။",
        line, name
    )
}

/// `break` (eng or `ရပ်ပါ`) used where there is no loop to stop.
pub(crate) fn eng_break_outside_loop_err(line: usize) -> String {
    format!("E116 လိုင်း {} တွင် 'break' ကို ကွင်းအပြင်တွင် သုံး၍မရပါ။", line)
}

/// A `continue` with no enclosing loop to restart.
pub(crate) fn eng_continue_outside_loop_err(line: usize) -> String {
    format!("E134 လိုင်း {} တွင် 'continue' ကို ကွင်းအပြင်တွင် သုံး၍မရပါ။", line)
}

/// A recursion deeper than `MAX_CALL_DEPTH`, reported as a catchable error
/// instead of letting the interpreter's own stack overflow.
fn recursion_depth_err(line: usize, limit: usize) -> String {
    format!(
        "E135 လိုင်း {} တွင် အလုပ် ခေါ်ဆိုမှု အနက်သည် ကန့်သတ်ချက် {} ကို ကျော်လွန်သွားပါသည်။ ထပ်ခါထပ်ခါ မခေါ်ဘဲ ပြန်လည်ရေးသားပါ။",
        line, limit
    )
}

/// A range `for` loop whose step is zero would never reach its end.
fn zero_step_err(line: usize) -> String {
    format!(
        "E136 လိုင်း {} တွင် for ကွင်း၏ အဆင့်သည် သုည ဖြစ်၍မရပါ။ သုညဖြင့် လည်ပတ်လျှင် အဆုံးသို့ ရောက်နိုင်မည် မဟုတ်ပါ။",
        line
    )
}

/// A `loop { ... }` used as a value ended with a bare `break`, so it has
/// nothing to assign.
pub(crate) fn eng_loop_no_value_err(line: usize) -> String {
    format!(
        "E115 လိုင်း {} တွင် တန်ဖိုးအဖြစ် သုံးသော ကွင်းသည် 'break' ဖြင့်သာ ဆုံးသွားပါသည် — `break <value>;` ကို သုံးပါ။",
        line
    )
}

/// Error for a builtin called with the wrong number or kind of arguments.
pub(crate) fn eng_builtin_err(line: usize, name: &str, detail: &str) -> String {
    builtin_error(Some(line), name, detail)
}

fn eng_sqrt_negative_err(line: usize, v: &Value) -> String {
    format!(
        "E111 လိုင်း {} တွင် sqrt() သည် အနုတ်မဟုတ်သော ကိန်း လိုအပ်ပါသည်၊ {} ရပါသည်။",
        line,
        display(v)
    )
}

/// Order two `min`/`max` candidates: numbers compare numerically (ints and
/// floats mix freely), strings lexicographically.
fn value_ordering(
    a: &Value,
    b: &Value,
    line: usize,
    name: &str,
) -> Result<std::cmp::Ordering, String> {
    if let (Some(x), Some(y)) = (as_f64(a), as_f64(b)) {
        return Ok(x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal));
    }
    if let (Value::Str(x), Value::Str(y)) = (a, b) {
        return Ok(x.cmp(y));
    }
    Err(eng_builtin_err(
        line,
        name,
        &format!(
            "can only compare numbers or strings, got {} and {}",
            type_name_mm(a),
            type_name_mm(b)
        ),
    ))
}

/// `return` used where there is no enclosing function to return from.
pub(crate) fn eng_return_outside_fn_err(line: usize) -> String {
    format!("E108 လိုင်း {} တွင် 'return' ကို အလုပ်အပြင်တွင် သုံး၍မရပါ။", line)
}

/// A library function used as a value didn't produce one (e.g. the `အချိန်`
/// library's `စောင့်`/wait, which only carries out an action).
pub(crate) fn eng_lib_no_value_err(lib: &str, fn_name: &str, line: usize) -> String {
    format!(
        "E117 လိုင်း {} တွင် {}.{}() သည် တန်ဖိုး ပြန်မပေးပါ။",
        line, lib, fn_name
    )
}

/// A call naming a function that is not defined at all. Raised at run time,
/// before the arguments are evaluated, and catchable by a `try`.
pub(crate) fn eng_missing_function_err(line: usize, name: &str) -> String {
    format!("E031 လိုင်း {} တွင် \"{}\" ဆိုသော အလုပ်ကို ရှာမတွေ့ပါ။", line, name)
}

/// A call that supplies the wrong number of arguments. Also a run-time error
/// raised before the arguments are evaluated.
pub(crate) fn eng_arity_err(
    name: &str,
    argc: usize,
    required: usize,
    total: usize,
    line: usize,
) -> String {
    let expected = if required == total {
        format!("အချက် {} ခု", total)
    } else {
        format!("အချက် {} မှ {} ခု", required, total)
    };
    format!(
        "E033 လိုင်း {} တွင် \"{}\" အလုပ်သည် {} လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
        line, name, expected, argc
    )
}

/// A `name(...)` call naming something that is neither a function nor a builtin.
fn eng_unknown_fn_err(line: usize, name: &str) -> String {
    format!(
        "E113 လိုင်း {} တွင် \"{}\" သည် အလုပ် သို့မဟုတ် builtin မဟုတ်ပါ။",
        line, name
    )
}

/// A user function used as a value didn't return anything.
pub(crate) fn eng_no_return_err(name: &str, line: usize) -> String {
    format!("E114 လိုင်း {} တွင် အလုပ် \"{}\" သည် တန်ဖိုး ပြန်မပေးပါ။", line, name)
}

pub(crate) fn infer_value(s: &str) -> Value {
    if s == "True" || s == "မှန်" {
        return Value::Bool(true);
    }
    if s == "False" || s == "မှား" {
        return Value::Bool(false);
    }
    if let Ok(i) = s.parse::<i64>() {
        return Value::Int(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        return Value::Float(f);
    }
    Value::Str(s.to_string())
}

/// Convert one value into `target_type`. The conversion builtins are thin
/// wrappers over this, which is why `<value> သည် ကိန်း` and `ကိန်း(<value>)`
/// agree: both accept ints, floats and numeric-looking text, and reject
/// everything else.
fn convert_value(v: &Value, target_type: &str, line: usize) -> Result<Value, String> {
    let fail = || -> String {
        format!(
            "E055 လိုင်း {} တွင် {} ကို {} အဖြစ် ပြောင်းလဲ၍ မရပါ။",
            line,
            quoted_display(v),
            target_type
        )
    };

    match target_type {
        TYPE_STR => Ok(Value::Str(display(v))),
        TYPE_NUM => match v {
            Value::Int(_) | Value::Float(_) => Ok(v.clone()),
            Value::Str(s) => {
                let t = s.trim();
                if let Ok(i) = t.parse::<i64>() {
                    Ok(Value::Int(i))
                } else if let Ok(f) = t.parse::<f64>() {
                    Ok(Value::Float(f))
                } else {
                    Err(fail())
                }
            }
            _ => Err(fail()),
        },
        TYPE_INT => match v {
            Value::Int(i) => Ok(Value::Int(*i)),
            Value::Float(f) => Ok(Value::Int(*f as i64)),
            Value::Bool(b) => Ok(Value::Int(if *b { 1 } else { 0 })),
            Value::Str(s) => s.trim().parse::<i64>().map(Value::Int).map_err(|_| fail()),
            _ => Err(fail()),
        },
        TYPE_FLOAT => match v {
            Value::Int(i) => Ok(Value::Float(*i as f64)),
            Value::Float(f) => Ok(Value::Float(*f)),
            Value::Bool(b) => Ok(Value::Float(if *b { 1.0 } else { 0.0 })),
            Value::Str(s) => s
                .trim()
                .parse::<f64>()
                .map(Value::Float)
                .map_err(|_| fail()),
            _ => Err(fail()),
        },
        TYPE_BOOL => match v {
            Value::Bool(b) => Ok(Value::Bool(*b)),
            Value::Str(s) => match s.as_str() {
                "True" | "မှန်" => Ok(Value::Bool(true)),
                "False" | "မှား" => Ok(Value::Bool(false)),
                _ => Err(fail()),
            },
            Value::Int(i) => Ok(Value::Bool(*i != 0)),
            Value::Float(f) => Ok(Value::Bool(*f != 0.0)),
            _ => Err(fail()),
        },
        // Nothing else is a conversion target: the old sentence accepted any
        // type keyword and quietly answered a bool for the ones it did not
        // really handle (`ကို စာရင်း သို့ ပြောင်းပါ။`).
        _ => Err(fail()),
    }
}

/// Does `expr` name `name` anywhere it is sure about? The in-place append
/// takes the target out of the environment and evaluates the operand, so it
/// is only sound when the operand cannot read the target: `x = x + x` must
/// double the old value, which appending to the old value would not express.
/// Only a literal (no names) and a bare different name are recognised; every
/// other shape is treated as a possible read, so it takes the always-correct
/// generic path. That also keeps calls out of the fast path, so nothing can
/// rebind the target while the operand is evaluated.
fn mentions(expr: &Expr, name: &str) -> bool {
    match expr {
        Expr::StrLit(..)
        | Expr::Int(_)
        | Expr::Float(_)
        | Expr::BoolLit(_)
        | Expr::NullLit
        | Expr::NumLit(_) => false,
        Expr::Ident(other) => other == name,
        _ => true,
    }
}

pub(crate) use crate::shared::SELF_PREFIX;

/// A `{name}` placeholder whose name is not a known variable (`E058`), worded
/// once for both backends.
pub(crate) fn interpolate_missing_var_err(name: &str, line: usize) -> String {
    format!(
        "E058 လိုင်း {} တွင် စာသား ထဲက \"{{{}}}\" ၌ \"{}\" ဆိုသော ကိန်းရှင်ကို ရှာမတွေ့ပါ။",
        line, name, name
    )
}

/// The `E060` sentence a `{အတု <field>}` placeholder raises when no class
/// constructor or method is running.
pub(crate) fn self_field_outside_class_err(whole: &str, line: usize) -> String {
    format!(
        "E060 လိုင်း {} တွင် \"{{{}}}\" ကို နည်း လုပ်ဆောင်ချက် အတွင်းမှာသာ သုံးနိုင်ပါသည်။",
        line, whole
    )
}

/// The `{အတု <field>}` half of interpolation, shared by both backends: reads a
/// field off the object currently under construction. `fields` is `None` when
/// there is no constructor running, which is `E060`.
pub(crate) fn self_field_lookup(
    fields: Option<&[(String, Value)]>,
    field_name: &str,
    whole: &str,
    line: usize,
) -> Result<Value, String> {
    let fields = fields.ok_or_else(|| self_field_outside_class_err(whole, line))?;
        fields
        .iter()
        .find(|(k, _)| k == field_name)
        .map(|(_, v)| v.clone())
        .ok_or_else(|| self_field_missing_err(field_name, whole, line))
}

/// The `E059` sentence a `{အတု}` placeholder raises when its field name is
/// missing. `whole` is the placeholder's text without its braces.
pub(crate) fn self_field_no_name_err(whole: &str, line: usize) -> String {
    format!(
        "E059 လိုင်း {} တွင် စာသား ထည့်သွင်းရေးသားမှု \"{{{}}}\" ထဲမှာ အကွက် အမည် လိုအပ်ပါသည်။",
        line, whole
    )
}

/// The `E059` sentence a `{အတု <field>}` placeholder raises when the object
/// under construction has not been given that field yet. `whole` is the
/// placeholder's text without its braces, so the sentence quotes what the
/// program wrote.
pub(crate) fn self_field_missing_err(field_name: &str, whole: &str, line: usize) -> String {
    format!(
        "E059 လိုင်း {} တွင် စာသား ထဲက \"{{{}}}\" ၌ \"{}\" ဆိုသော အကွက် ကို ရှာမတွေ့ပါ။",
        line, whole, field_name
    )
}

pub(crate) fn interpolate_text(
    s: &str,
    line: usize,
    mut lookup: impl FnMut(&str) -> Result<Value, String>,
    mut self_field: impl FnMut(&str, &str) -> Result<Value, String>,
) -> Result<String, String> {
    // The fast path is only for a string with nothing to look at: no
    // placeholder can start without a `{`, and an escaped brace cannot be
    // unescaped without a `\`. Guarding on `{` alone would leave the
    // backslash in `"...\}"` -- the piece that closes a JSON body.
    if !s.contains(['{', '\\']) {
        return Ok(s.to_string());
    }
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        // "\{" and "\}" are literal braces. Without them a string could
        // not carry JSON, CSS, a template or any other brace-carrying text:
        // every "{" would be read as the start of a placeholder (and the
        // lexer keeps the backslash, so this is the last place that can
        // tell the two apart).
        if c == '\\' && matches!(chars.peek(), Some('{') | Some('}')) {
            out.push(chars.next().unwrap());
            continue;
        }
        if c == '{' {
            let mut name = String::new();
            let mut closed = false;
            for nc in chars.by_ref() {
                if nc == '}' {
                    closed = true;
                    break;
                }
                name.push(nc);
            }
            if !closed {
                return Err(format!(
                    "E056 လိုင်း {} တွင် စာသား ထဲက \"{{\" ကိုပိတ်ရန် \"}}\" မရှိပါ။",
                    line
                ));
            }
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(format!(
                    "E057 လိုင်း {} တွင် စာသား ထည့်သွင်းရေးသားမှု \"{{}}\" ထဲမှာ ကိန်းရှင် အမည် လိုအပ်ပါသည်။",
                    line
                ));
            }
            // "{အတု <field>}" reads the given field off the object currently
            // under construction (inside a class method), rather than a plain
            // variable.
            let field_name = trimmed.strip_prefix(crate::value::SELF_PREFIX);
            if let Some(field_name) = field_name {
                let field_name = field_name.trim();
                if field_name.is_empty() {
                    return Err(self_field_no_name_err(trimmed, line));
                }
                let val = self_field(field_name, trimmed)?;
                out.push_str(&display(&val));
                continue;
            }
            let val = lookup(trimmed)?;
            out.push_str(&display(&val));
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

