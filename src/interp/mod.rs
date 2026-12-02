use crate::frontend::parser::{CondAtom, CondChain, Expr, ForSource, LogicalOp, Stmt, WaitUnit};
use crate::project::library::LibraryLoader;
use indexmap::{IndexMap, IndexSet};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::rc::Rc;

use crate::shared::errors::{
    builtin_error, destructure_count_err, destructure_not_collection_err, KIND_BOOL_MM,
    KIND_FLOAT_MM, KIND_INT_MM, KIND_STR_MM,
};
pub(crate) use crate::shared::errors::{
    extract_error_code, raised_error, raised_identity, raised_payload,
};
use crate::shared::sym::{Sym, NO_SLOT};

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

/// What a `Value::Callable` refers to. Kept as a name pair rather than a
/// closure so values stay `Clone` and comparable.
#[derive(Debug, Clone)]
pub enum Callable {
    /// A function of an imported library: `<lib> ၏ <fn>` / `<lib>.<fn>`.
    Library { lib: String, fn_name: String },
    /// A function the program itself defined, referenced by its name. A name
    /// (rather than a closure) keeps values `Clone`; `map(xs, double)` binds
    /// `double` to this variant.
    User(String),
    /// An anonymous function: `fn(x) { x * 2 }`. It holds the same pair a
    /// named definition does -- parameters and body -- plus the line it was
    /// written on, which its error messages point at.
    Lambda { def: FnDef, line: usize },
    /// A lambda (or a named function used as a value) compiled into a
    /// bytecode program's function table. Only the bytecode VM builds one;
    /// the interpreter has the real body in [`Callable::Lambda`] instead.
    /// `label` is the name its error messages use -- the function's name, or
    /// `fn(x, y)` for a lambda.
    Compiled { index: usize, label: String },
}

impl Callable {
    pub(crate) fn label(&self) -> String {
        match self {
            Callable::Library { lib, fn_name } => format!("{}.{}", lib, fn_name),
            Callable::User(name) => name.clone(),
            Callable::Lambda { def, .. } => format!("fn({})", def.0.join(", ")),
            Callable::Compiled { label, .. } => label.clone(),
        }
    }
}

/// A class registered by `ပုံသေ <name>[(<params>)] သည် ... ပြီး။`.
#[derive(Debug, Clone)]
struct ClassInfo {
    /// Constructor parameters from the class header's `(<params>)` list.
    /// `None` when the header has no list, in which case the first method's
    /// own parameter list supplies the constructor's (the original form).
    ctor_params: Option<Vec<String>>,
    /// The class's methods in source order as `(name, parameters, body)`.
    /// The first one acts as the constructor.
    methods: Vec<(String, Vec<String>, Vec<Stmt>)>,
    /// The source text the class was declared in, for the same reason
    /// [`FnDef`] carries one.
    source: Rc<str>,
}

/// How one run through a loop body ended.
enum LoopFlow {
    /// The body ran to its end.
    Normal,
    /// `continue` was reached: skip the rest of this iteration.
    Continue,
    /// `break` was reached, with its optional value.
    Break(Option<Value>),
}

/// The most function calls that may be in flight at once. The interpreter
/// gets a 64 MB thread stack (`cli::run`), which holds roughly 12,000 of
/// its frames, so this limit stops a runaway recursion with a catchable
/// Akkhara error well before the stack itself runs out.
const MAX_CALL_DEPTH: usize = 5_000;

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

fn op_name_mm(op: char) -> &'static str {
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
        "E089 လိုင်း {} တွင် \"{}\" ကို သုံးရန် \"နည်းပညာများ {} ကို သုံးမည်။\" ဖြင့် နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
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

#[derive(Default)]
struct FxHasher {
    hash: u64,
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u8(byte);
        }
    }

    #[inline]
    fn write_u8(&mut self, byte: u8) {
        self.hash = (self.hash.rotate_left(5) ^ u64::from(byte)).wrapping_mul(FX_SEED);
    }
}

/// The variable table: `FxHasher` instead of the default SipHash, and keys
/// are *interned* `Rc<str>` (see `Env::intern`) so that binding the same
/// name again -- above all a function's parameter on every single call --
/// reuses one shared allocation instead of making a fresh `String` copy.
/// `Rc<str>` hashes as its `str`, so a lookup by `&str` matches `String`
/// keys exactly.
type VarMap = HashMap<Rc<str>, Value, std::hash::BuildHasherDefault<FxHasher>>;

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

struct Env {
    /// The slot table (see `Sym`) is the default. `AKKHARA_ENV=map` switches
    /// the variable table back to the hash map this step started from, so the
    /// old behaviour is one environment variable away if a problem turns up.
    slots_on: bool,
    map: VarMap,
    /// Slot storage: one entry per name, indexed by its `VarId`.
    slots: Vec<Option<Value>>,
    /// Slot id -> name, for error messages and the undo log.
    names: Vec<Rc<str>>,
    /// Name -> slot id. Only the first use of each name probes this.
    ids: HashMap<Rc<str>, u32, std::hash::BuildHasherDefault<FxHasher>>,
    /// Has any binding ever held a `Value::Str`? The in-place append path is
    /// only worth a test when a string can be involved; a program that never
    /// binds one (an arithmetic loop, say) skips it entirely, which keeps the
    /// hot `x = x + 1` assignment at its old cost. Conservative: the flag
    /// stays set once any string is bound.
    has_strings: bool,
    /// Every name the program has ever bound, held *once* as an interned
    /// `Rc<str>`. A frame pop drops the binding but the interned key stays,
    /// so the next call's parameter binding finds it again without
    /// allocating: a name costs one allocation per program, not per call.
    interner: std::collections::HashSet<Rc<str>, std::hash::BuildHasherDefault<FxHasher>>,
    /// Every frame's log entries, oldest first; `marks` says where the
    /// innermost active frame's own entries start. The id is `NO_SLOT` for a
    /// map-mode entry (restored by name), otherwise the slot to restore.
    log: Vec<(u32, Rc<str>, Option<Value>)>,
    /// The log length each active frame started at, outermost first.
    marks: Vec<usize>,
}

impl Env {
    fn new() -> Self {
        Env {
            slots_on: std::env::var("AKKHARA_ENV")
                .map(|v| v != "map")
                .unwrap_or(true),
            map: VarMap::default(),
            slots: Vec::new(),
            names: Vec::new(),
            ids: Default::default(),
            has_strings: false,
            interner: Default::default(),
            log: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// Begins a new scope: every binding this frame creates or overwrites is
    /// recorded until `pop_frame` puts the environment back.
    fn push_frame(&mut self) {
        self.marks.push(self.log.len());
    }

    /// Ends the innermost scope, restoring every binding it touched. The log
    /// itself is only truncated, so its buffer serves the next call.
    fn pop_frame(&mut self) {
        let Some(mark) = self.marks.pop() else {
            return;
        };
        while self.log.len() > mark {
            if let Some((id, name, previous)) = self.log.pop() {
                if id != NO_SLOT {
                    self.slots[id as usize] = previous;
                } else {
                    match previous {
                        Some(value) => {
                            self.map.insert(name, value);
                        }
                        None => {
                            self.map.remove(name.as_ref());
                        }
                    }
                }
            }
        }
    }

    /// The slot for `name`, creating it the first time any use needs it.
    fn slot_of(&mut self, name: &str) -> u32 {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.names.len() as u32;
        let rc: Rc<str> = Rc::from(name);
        self.ids.insert(Rc::clone(&rc), id);
        self.interner.insert(Rc::clone(&rc));
        self.names.push(rc);
        self.slots.push(None);
        id
    }

    /// Records what `name` holds before the innermost frame writes to it, once
    /// per frame. Nothing happens at top level, and a name this frame has
    /// already recorded costs one scan of its own entries and no allocation.
    ///
    /// Deliberately not inlined: this is the branch an assignment *inside a
    /// function* takes, and every assignment site in the interpreter has the
    /// other branch -- the plain write a top-level loop does millions of
    /// times. Folding a map lookup and a log push into all of them costs
    /// instructions and cache lines on the path that never reaches here.
    #[inline(never)]
    fn note(&mut self, name: &str) {
        if self.slots_on {
            let id = self.slot_of(name);
            self.note_slot(id);
            return;
        }
        let Some(&mark) = self.marks.last() else {
            return;
        };
        if self.log[mark..]
            .iter()
            .any(|(id, logged, _)| *id == NO_SLOT && logged.as_ref() == name)
        {
            return;
        }
        let previous = self.map.get(name).cloned();
        let key = self.intern(name);
        self.log.push((NO_SLOT, key, previous));
    }

    /// The slot-mode half of `note`: `id` must already exist.
    #[inline(never)]
    fn note_slot(&mut self, id: u32) {
        let Some(&mark) = self.marks.last() else {
            return;
        };
        if self.log[mark..].iter().any(|(logged, _, _)| *logged == id) {
            return;
        }
        let previous = self.slots[id as usize].clone();
        let name = Rc::clone(&self.names[id as usize]);
        self.log.push((id, name, previous));
    }

    /// The interned key for `name`, creating it once and keeping it for the
    /// rest of the program. Called only on the write path into the table,
    /// so a name that is already bound never reaches here.
    fn intern(&mut self, name: &str) -> Rc<str> {
        if let Some(existing) = self.interner.get(name) {
            return Rc::clone(existing);
        }
        let rc: Rc<str> = Rc::from(name);
        self.interner.insert(Rc::clone(&rc));
        rc
    }

    #[inline]
    fn get(&self, name: &str) -> Option<&Value> {
        if self.slots_on {
            match self.ids.get(name) {
                Some(&id) => self.slots[id as usize].as_ref(),
                None => None,
            }
        } else {
            self.map.get(name)
        }
    }

    #[inline]
    fn contains_key(&self, name: &str) -> bool {
        if self.slots_on {
            match self.ids.get(name) {
                Some(&id) => self.slots[id as usize].is_some(),
                None => false,
            }
        } else {
            self.map.contains_key(name)
        }
    }

    /// Bind `name` to `value`, reusing the key of an existing binding.
    #[inline]
    fn assign(&mut self, name: &str, value: Value) {
        self.has_strings |= matches!(value, Value::Str(_));
        if self.slots_on {
            let id = self.slot_of(name);
            if !self.marks.is_empty() {
                self.note_slot(id);
            }
            self.slots[id as usize] = Some(value);
            return;
        }
        if !self.marks.is_empty() {
            self.note(name);
        }
        if let Some(slot) = self.map.get_mut(name) {
            *slot = value;
        } else {
            let key = self.intern(name);
            self.map.insert(key, value);
        }
    }

    /// Move a string binding out of the table, or `None` when `name` holds
    /// anything else (or nothing). The write is logged first, for the active
    /// frame, so a frame pop puts the old value back. Used by the in-place
    /// append: the `String` is grown and stored back with `assign`.
    fn take_str(&mut self, name: &str) -> Option<String> {
        if !matches!(self.get(name), Some(Value::Str(_))) {
            return None;
        }
        if !self.marks.is_empty() {
            self.note(name);
        }
        if self.slots_on {
            let id = self.slot_of(name) as usize;
            match self.slots[id].take() {
                Some(Value::Str(text)) => Some(text),
                other => {
                    self.slots[id] = other;
                    None
                }
            }
        } else {
            match self.map.remove(name) {
                Some(Value::Str(text)) => Some(text),
                other => {
                    if let Some(value) = other {
                        let key = self.intern(name);
                        self.map.insert(key, value);
                    }
                    None
                }
            }
        }
    }

    /// Whether any binding has ever held a string (see `has_strings`).
    fn has_strings(&self) -> bool {
        self.has_strings
    }

    /// Bind `name` to `value`, reusing an interned key (a fresh declaration
    /// or a parameter binding).
    fn insert(&mut self, name: &str, value: Value) {
        self.assign(name, value);
    }

    /// `insert`, handing back what the name held before -- the class
    /// constructor's parameter save/restore needs the old value.
    fn insert_returning(&mut self, name: &str, value: Value) -> Option<Value> {
        self.has_strings |= matches!(value, Value::Str(_));
        if self.slots_on {
            let id = self.slot_of(name);
            if !self.marks.is_empty() {
                self.note_slot(id);
            }
            self.slots[id as usize].replace(value)
        } else {
            if !self.marks.is_empty() {
                self.note(name);
            }
            let key = self.intern(name);
            self.map.insert(key, value)
        }
    }

    /// Reads `name`'s slot, applies `f` to it, and writes the result back
    /// through the same slot: one probe instead of the read-clone/arith/
    /// store-assign two, and no `Value` copy on the way. A name with no
    /// binding starts from `0`, the undeclared-name rule of both `x += ...;`
    /// spellings.
    fn read_update(
        &mut self,
        name: &str,
        f: impl FnOnce(&Value) -> Result<Value, String>,
    ) -> Result<(), String> {
        if self.slots_on {
            let id = self.slot_of(name);
            if !self.marks.is_empty() {
                self.note_slot(id);
            }
            let slot = &mut self.slots[id as usize];
            let next = match slot {
                Some(value) => f(value)?,
                None => f(&Value::Int(0))?,
            };
            self.has_strings |= matches!(next, Value::Str(_));
            *slot = Some(next);
            return Ok(());
        }
        if !self.marks.is_empty() {
            self.note(name);
        }
        match self.map.get_mut(name) {
            Some(slot) => {
                let next = f(&*slot)?;
                *slot = next;
            }
            None => {
                let next = f(&Value::Int(0))?;
                self.assign(name, next);
            }
        }
        Ok(())
    }

    fn remove(&mut self, name: &str) {
        self.note(name);
        if self.slots_on {
            let id = self.slot_of(name) as usize;
            self.slots[id] = None;
        } else {
            self.map.remove(name);
        }
    }

    /// Bind a function's parameter. The one write every call makes, so this
    /// probes the table once instead of the `note`/`insert` pair's two.
    fn bind_param(&mut self, name: &str, value: Value) {
        self.has_strings |= matches!(value, Value::Str(_));
        if self.slots_on {
            let id = self.slot_of(name);
            if self.slots[id as usize].is_some() && !self.marks.is_empty() {
                self.note_slot(id);
            }
            self.slots[id as usize] = Some(value);
            return;
        }
        match self.map.get_mut(name) {
            Some(slot) => {
                let previous = std::mem::replace(slot, value);
                if !self.marks.is_empty() {
                    let mark = *self.marks.last().unwrap();
                    if !self.log[mark..]
                        .iter()
                        .any(|(id, logged, _)| *id == NO_SLOT && logged.as_ref() == name)
                    {
                        let key = self.intern(name);
                        self.log.push((NO_SLOT, key, Some(previous)));
                    }
                }
            }
            None => {
                let key = self.intern(name);
                self.map.insert(key, value);
            }
        }
    }

    /// The slot for `sym`, cached in the node itself: only the first run of
    /// this occurrence of the name probes the name table.
    #[inline]
    fn slot_id(&mut self, sym: &Sym) -> u32 {
        let cached = sym.slot.get();
        if cached != NO_SLOT {
            return cached;
        }
        let id = self.slot_of(sym.as_str());
        sym.slot.set(id);
        id
    }

    /// `get` for a resolved name (slot mode only; map mode hashes as before).
    #[inline]
    fn get_sym(&mut self, sym: &Sym) -> Option<&Value> {
        if self.slots_on {
            let id = self.slot_id(sym);
            self.slots[id as usize].as_ref()
        } else {
            self.map.get(sym.as_str())
        }
    }

    #[inline]
    fn contains_sym(&mut self, sym: &Sym) -> bool {
        if self.slots_on {
            let id = self.slot_id(sym);
            self.slots[id as usize].is_some()
        } else {
            self.map.contains_key(sym.as_str())
        }
    }

    #[inline]
    fn assign_sym(&mut self, sym: &Sym, value: Value) {
        if !self.slots_on {
            self.assign(sym.as_str(), value);
            return;
        }
        self.has_strings |= matches!(value, Value::Str(_));
        let id = self.slot_id(sym);
        if !self.marks.is_empty() {
            self.note_slot(id);
        }
        self.slots[id as usize] = Some(value);
    }

    #[inline]
    fn insert_sym(&mut self, sym: &Sym, value: Value) {
        self.assign_sym(sym, value);
    }

    fn read_update_sym(
        &mut self,
        sym: &Sym,
        f: impl FnOnce(&Value) -> Result<Value, String>,
    ) -> Result<(), String> {
        if !self.slots_on {
            return self.read_update(sym.as_str(), f);
        }
        let id = self.slot_id(sym);
        if !self.marks.is_empty() {
            self.note_slot(id);
        }
        let slot = &mut self.slots[id as usize];
        let next = match slot {
            Some(value) => f(value)?,
            None => f(&Value::Int(0))?,
        };
        self.has_strings |= matches!(next, Value::Str(_));
        *slot = Some(next);
        Ok(())
    }

    fn take_str_sym(&mut self, sym: &Sym) -> Option<String> {
        if !self.slots_on {
            return self.take_str(sym.as_str());
        }
        let id = self.slot_id(sym);
        if !matches!(self.slots[id as usize], Some(Value::Str(_))) {
            return None;
        }
        if !self.marks.is_empty() {
            self.note_slot(id);
        }
        match self.slots[id as usize].take() {
            Some(Value::Str(text)) => Some(text),
            other => {
                self.slots[id as usize] = other;
                None
            }
        }
    }
}

/// A user function: its parameter names, its body, one default per parameter
/// (`None` for a parameter the caller must supply), and the source text the
/// body was written in. The source is carried so a runtime error points at the
/// file it came from, even when the function is called from somewhere else --
/// a library function called by the entry script, for instance.
type FnDef = (Vec<String>, Vec<Stmt>, Vec<Option<Expr>>, Rc<str>);
/// Functions are stored behind an `Rc` so calling one bumps a refcount
/// instead of deep-cloning its whole body (the body was cloned on every
/// single call before, which is what made a call cost ~2us).
/// `FxHasher` here too: `calls` showed the *callee name is hashed on every
/// single call*, not once per program, so the SipHash cost the comment
/// above assumed away was on the hot path.
type FnMap = HashMap<String, Rc<FnDef>, std::hash::BuildHasherDefault<FxHasher>>;

pub struct Interpreter {
    env: Env,
    /// Names declared with the eng library's `pin` form (`pin name :bool =
    /// true;`). Assigning to a name here -- through either syntax family --
    /// is an error; `pin` values are immutable for the rest of the program.
    consts: std::collections::HashSet<String>,
    functions: FnMap,
    /// Type-checked on every call-shaped statement too, so it takes the
    /// same fast hasher as `functions`.
    classes: HashMap<String, ClassInfo, std::hash::BuildHasherDefault<FxHasher>>,
    /// Stack of in-progress object constructions. While non-empty, an
    /// "အတု <field> သည် <value> ဖြစ်၏။" statement writes into the field
    /// list on top of this stack instead of the global environment.
    self_stack: Vec<Vec<(String, Value)>>,
    /// Loader that resolves and activates libraries imported with
    /// `နည်းပညာများ <name> ကို သုံးမည်။`. Only loaded libraries may use
    /// their builtins (e.g. စောင့်ပါ).
    libraries: LibraryLoader,
    /// Aliases registered by `<lib> အဖြစ် <alias>။` (and by the
    /// `နည်းပညာများ <lib> အဖြစ် <alias> ကို သုံးမည်။` import form):
    /// alias -> canonical library name. Every `<lib> ၏ ...` reference is
    /// resolved through this before dispatch.
    lib_aliases: HashMap<String, String>,
    /// Function names each imported script/package library defined, keyed
    /// by canonical library name. Set when the library's source is run, so
    /// `<lib> ၏ <fn>` / `<lib>.<fn>` only reaches the functions that came
    /// from that library -- a plain function name registered elsewhere
    /// isn't reachable through an unrelated library.
    lib_functions: HashMap<String, Vec<String>>,
    /// Pending `return` from inside a function body: `Some(None)` is a bare
    /// `return;`, `Some(Some(v))` returns `v`, and `None` means no return is
    /// in flight. Set by `Stmt::EngReturn`, consumed by `call_function`.
    return_signal: Option<Option<Value>>,
    /// How many function bodies are currently executing. A `return` while
    /// this is 0 escaped to the top level (E108).
    call_depth: usize,
    /// Pending `break` from inside a loop body, with the same shape as
    /// `return_signal`: `Some(None)` is a bare `break`, `Some(Some(v))` is
    /// `break <value>`. Consumed by the innermost enclosing loop.
    break_signal: Option<Option<Value>>,
    /// A pending `continue`: the rest of the current loop iteration is
    /// skipped and the loop goes on to its next one. Consumed by the
    /// innermost enclosing loop.
    continue_signal: bool,
    /// How many loops are currently running (eng `loop`, `while`, `for`). A
    /// `break` while this is 0 has no loop to stop (E116).
    loop_depth: usize,
    /// When `Some`, everything the program prints is collected here as well
    /// as shown on stdout, so `akk` can save the run's output next to the
    /// program as a `<file_name>.akop` file. `None` disables the capture.
    output_log: Option<String>,
    /// Routes registered by the "server" library, in registration order.
    /// Matched exactly (method + path); only the interpreter can call the
    /// handler functions they name, so the table lives here rather than in
    /// the library's own module.
    routes: Vec<ServerRoute>,
    /// Program output, held as std's stdout lock rather than re-locking on
    /// every `print`.
    ///
    /// This deliberately stays line-flushed: `io::Stdout` is a `LineWriter`,
    /// so a newline reaching it is written out immediately -- to a terminal,
    /// a pipe, a redirected file, everything. A `BufWriter` here would be much
    /// faster for output-heavy programs (7x on 100k printed lines to a file),
    /// but it also means a program that prints and then keeps working shows
    /// nothing for seconds, and loses that output entirely if it is killed or
    /// its consumer is tailing the stream. Log lines, progress output and
    /// prompts are only useful if they appear when they are produced, so that
    /// speedup is declined -- see `benchmarks/README.md`.
    out: io::StdoutLock<'static>,
    /// Scratch buffer for the value a `print` or an input prompt shows. It
    /// keeps its capacity between statements, so only the first line of a
    /// printing loop allocates.
    line_buf: String,
    /// Recycled argument buffers for function calls: `invoke_looked_up`
    /// takes one, `invoke_function` empties it and hands it back, so the
    /// usual call builds its argument values without allocating. Bounded,
    /// so a recursion that never returns cannot retain buffers without
    /// limit.
    arg_bufs: Vec<Vec<Value>>,
    /// When set, program output and warnings go into the transcript only,
    /// never to the terminal. `akk report` turns this on so it can print each
    /// program's output under its own heading.
    silent: bool,
    /// When set, warnings the run would print are dropped entirely. That is
    /// `akk --no-warn`, which turns off the static pass *and* runtime
    /// warnings such as a loop that crossed the iteration cap (E046).
    warnings_off: bool,
    /// The source text definitions are being read from right now: the entry
    /// program, or a library being loaded. A function or class copies it when
    /// it is defined (see [`FnDef`]), so an error raised in its body can be
    /// shown against the file that body came from.
    current_source: Rc<str>,
}

impl Interpreter {
    /// `libraries_dir` is where `akk install <name>` places downloaded
    /// packages (normally the `libraries/` folder next to the akk binary).
    /// It's used to resolve `နည်းပညာများ <name> ကို သုံးမည်။` for any
    /// name that isn't one of the built-in libraries compiled into akk.
    pub fn new(libraries_dir: std::path::PathBuf) -> Self {
        Interpreter {
            env: Env::new(),
            consts: std::collections::HashSet::new(),
            functions: Default::default(),
            classes: Default::default(),
            self_stack: Vec::new(),
            libraries: LibraryLoader::new(libraries_dir),
            lib_aliases: HashMap::new(),
            lib_functions: HashMap::new(),
            return_signal: None,
            call_depth: 0,
            break_signal: None,
            continue_signal: false,
            loop_depth: 0,
            output_log: None,
            routes: Vec::new(),
            line_buf: String::new(),
            arg_bufs: Vec::new(),
            out: io::stdout().lock(),
            silent: false,
            warnings_off: false,
            current_source: Rc::from(""),
        }
    }

    /// Starts collecting the program's output (see `output_log`).
    pub fn capture_output(&mut self) {
        self.output_log = Some(String::new());
    }

    /// Collect the program's output without showing it (see `silent`). The
    /// caller is expected to have called `capture_output` too, since the
    /// transcript is the only place the output is kept.
    pub fn silence_output(&mut self) {
        self.silent = true;
    }

    /// Drop every warning this run would print (see `warnings_off`).
    pub fn suppress_warnings(&mut self) {
        self.warnings_off = true;
    }

    /// Returns the output collected so far, and stops capturing.
    pub fn take_output(&mut self) -> Option<String> {
        self.output_log.take()
    }

    /// Bind `value` to `name` (see `Env::assign`, which reuses the key of an
    /// existing binding and logs the write for the active function frame).
    fn store(&mut self, name: &str, value: Value) {
        self.env.assign(name, value);
    }

    /// `store` for a statement whose name already carries its slot.
    fn store_sym(&mut self, name: &Sym, value: Value) {
        self.env.assign_sym(name, value);
    }

    /// The string half of `name = name + <rhs>`. `Some` means this handled
    /// the statement (including reporting the `E040` the generic path would);
    /// `None` means `name` is not a string, and the caller runs the normal
    /// assignment. Out of line: the branch is rare, and folding it into
    /// `exec` slowed the plain `x = x + 1` dispatch down.
    #[inline(never)]
    fn append_string(
        &mut self,
        name: &Sym,
        rhs: &Expr,
        line: usize,
        op_line: usize,
    ) -> Option<Result<(), String>> {
        let mut text = self.env.take_str_sym(name)?;
        let appended = match self.eval(rhs, line, Some(name)) {
            Ok(value) => value,
            Err(e) => {
                // The operand failed: `s` must still hold what it did.
                self.store_sym(name, Value::Str(text));
                return Some(Err(e));
            }
        };
        match appended {
            Value::Str(extra) => {
                text.push_str(&extra);
                self.store_sym(name, Value::Str(text));
                Some(Ok(()))
            }
            other => {
                let previous = Value::Str(text);
                let result = binary_op(&previous, &other, '+', op_line, Some(name));
                self.store_sym(name, previous);
                Some(result.map(|value| {
                    self.store_sym(name, value);
                }))
            }
        }
    }

    /// The string half of `name += <amount>`: `Some` when both sides are
    /// strings and the append happened. A non-string amount returns before
    /// touching the environment, so an integer `+=` costs nothing here.
    #[inline(never)]
    fn append_amount(&mut self, name: &Sym, amount: &Value) -> Option<Result<(), String>> {
        let Value::Str(extra) = amount else {
            return None;
        };
        let mut text = self.env.take_str_sym(name)?;
        text.push_str(extra);
        self.store_sym(name, Value::Str(text));
        Some(Ok(()))
    }

    /// Write `value` through an index target (`xs[0]`, `table[1, 2]`,
    /// `d["k"]`) into the variable that holds the collection. Lists, lists of
    /// lists and dicts are writable; tuples and sets are refused, because
    /// being fixed is their point.
    fn assign_index(&mut self, target: &Expr, value: Value, line: usize) -> Result<(), String> {
        let (base, indices) = match target {
            Expr::Index(base, indices) => (base, indices),
            _ => return Err(index_target_err(line)),
        };
        let name = match &**base {
            Expr::Ident(name) => name.clone(),
            _ => return Err(index_target_err(line)),
        };
        // `pin` freezes the binding, contents included: the write below is a
        // store through the name, so it is refused like any other E104.
        if self.is_pinned(&name) {
            return Err(eng_const_reassign_err(&name, line));
        }
        let mut keys = Vec::with_capacity(indices.len());
        for e in indices {
            keys.push(self.eval(e, line, None)?);
        }
        let mut current = match self.env.get(&name) {
            Some(v) => v.clone(),
            None => {
                return Err(format!(
                    "E030 လိုင်း {} တွင် \"{}\" ဆိုသော ကိန်းရှင်ကို ရှာမတွေ့ပါ။",
                    line, name
                ))
            }
        };
        set_index(&mut current, &keys, value, line)?;
        self.store(&name, current);
        Ok(())
    }

    /// Whether `name` is pinned (`pin` / a constant): assigning to one is an
    /// error. `consts` is empty for programs that never use `pin`, and an
    /// empty `HashSet` still hashes the key on every `contains`, so the
    /// empty check short-circuits the hash on every assignment.
    fn is_pinned(&self, name: &str) -> bool {
        !self.consts.is_empty() && self.consts.contains(name)
    }

    /// Program output: shown on stdout, and appended to the capture buffer
    /// when one is active. A write error panics with the same message `print!`
    /// produces (that is what std's own print macro does), so a closed stdout
    /// still fails loudly.
    fn emit(&mut self, text: &str) {
        if !self.silent {
            if let Err(e) = self.out.write_all(text.as_bytes()) {
                panic!("failed printing to stdout: {}", e);
            }
        }
        if let Some(log) = self.output_log.as_mut() {
            log.push_str(text);
        }
    }

    fn emit_line(&mut self, text: &str) {
        self.emit(&format!("{}\n", text));
    }

    /// A non-fatal diagnostic -- today, a loop that crossed the iteration
    /// cap (E046). It is written the way an error message is (stderr, so it
    /// stays out of the program's own output), but the run carries on.
    ///
    /// Anything the program printed without a trailing newline is flushed
    /// first, so the warning lands after it rather than in front of it, and
    /// the line joins the transcript as well, so the `.akop` file left behind
    /// keeps everything the terminal showed -- not just stdout. In silent
    /// mode (`akk report`) only the transcript gets it.
    fn warn(&mut self, text: &str) {
        if self.warnings_off {
            return;
        }
        if !self.silent {
            let _ = self.out.flush();
            eprintln!("{}", text);
        }
        if let Some(log) = self.output_log.as_mut() {
            log.push_str(text);
            log.push('\n');
        }
    }

    /// Write a value to the program's output -- with a newline for `print`,
    /// without one for a prompt. The text is built in `line_buf`, which keeps
    /// its capacity, so a program printing in a loop allocates for the first
    /// line only instead of once for the display and again for the newline.
    fn emit_value(&mut self, v: &Value, newline: bool) {
        let mut text = std::mem::take(&mut self.line_buf);
        text.clear();
        display_into(v, &mut text);
        if newline {
            text.push('\n');
        }
        self.emit(&text);
        self.line_buf = text;
    }

    /// Prompts are written without a trailing newline, so flush them
    /// explicitly before the program blocks on input.
    fn flush_stdout(&mut self) {
        let _ = self.out.flush();
    }

    /// Flushes the output that is not newline-terminated yet (the last line
    /// of a program that ends without one). `akk` calls this once the run is
    /// over, before printing an error, so the program's output is never
    /// misplaced behind it.
    pub fn flush_output(&mut self) {
        let _ = self.out.flush();
    }

    /// Adds a folder to search for plain `<name>.akk` libraries, on top of
    /// the program's own folder. `akk` calls this with the directory of the
    /// file being run, so `နည်းပညာများ Tools ကို သုံးမည်။` can pull in a
    /// neighboring `Tools.akk`.
    pub fn add_library_search_dir(&mut self, dir: std::path::PathBuf) {
        self.libraries.add_script_dir(dir);
    }

    /// Registers a `[dependencies]` entry whose source is a `path` from
    /// `akk.toml` (see `LibraryLoader::add_dependency`).
    pub fn add_manifest_dependency(&mut self, name: &str, path: std::path::PathBuf) {
        self.libraries.add_dependency(name, path);
    }

    pub fn run(&mut self, stmts: &[Stmt]) -> Result<(), String> {
        for stmt in stmts {
            // A `return` is unwinding out of the enclosing function (and a
            // `break` is heading for the innermost loop): stop running
            // statements here -- the try/catch and library bodies use this
            // same entry point.
            if self.return_signal.is_some() || self.break_signal.is_some() || self.continue_signal {
                break;
            }
            self.exec(stmt)?;
        }
        Ok(())
    }

    /// [`Self::run`], with a runtime error pointed at the line it names in
    /// `source`: the program's own source at the top level, and a library's
    /// when its body is being loaded. `run` stays source-free for callers that
    /// only need the message.
    pub fn run_with_source(&mut self, stmts: &[Stmt], source: &str) -> Result<(), String> {
        let previous = std::mem::replace(&mut self.current_source, Rc::from(source));
        let result = self.run(stmts);
        self.current_source = previous;
        result.map_err(|message| crate::diagnostics::render::with_snippet(&message, source))
    }

    /// Run one loop body. Returns what ended it: a `Break` with its optional
    /// value, a `Continue`, or `Normal` when the body ran to completion. A
    /// pending `return` is left in place so the enclosing function call can
    /// unwind.
    fn run_loop_body(&mut self, body: &[Stmt]) -> Result<LoopFlow, String> {
        for s in body {
            self.exec(s)?;
            if self.return_signal.is_some() || self.break_signal.is_some() || self.continue_signal {
                break;
            }
        }
        if self.return_signal.is_some() {
            return Ok(LoopFlow::Normal);
        }
        if let Some(value) = self.break_signal.take() {
            return Ok(LoopFlow::Break(value));
        }
        if self.continue_signal {
            self.continue_signal = false;
            return Ok(LoopFlow::Continue);
        }
        Ok(LoopFlow::Normal)
    }

    fn exec(&mut self, stmt: &Stmt) -> Result<(), String> {
        // Once a `return` or `break` is in flight nothing else runs until the
        // enclosing function/loop consumes it -- this keeps `return` inside
        // if/while/for and try bodies from executing the statements that
        // follow it.
        if self.return_signal.is_some() || self.break_signal.is_some() || self.continue_signal {
            return Ok(());
        }
        match stmt {
            Stmt::VarDecl { name, value, line } => {
                if self.is_pinned(name) {
                    return Err(eng_const_reassign_err(name, *line));
                }
                let v = self.eval(value, *line, Some(name))?;
                self.store_sym(name, v);
                Ok(())
            }
            Stmt::EngDecl {
                name,
                type_name,
                value,
                is_const,
                line,
            } => {
                let v = self.eval(value, *line, Some(name))?;
                let v = check_eng_value(name, type_name, v, *line)?;
                if *is_const {
                    if self.env.contains_sym(name) {
                        return Err(eng_pin_redeclare_err(name, *line));
                    }
                    self.consts.insert(name.to_string());
                }
                self.env.insert_sym(name, v);
                Ok(())
            }
            Stmt::EngPrint { value, line } => {
                let v = self.eval(value, *line, None)?;
                self.emit_value(&v, true);
                Ok(())
            }
            Stmt::EngInput { prompt, line } => {
                let p = self.eval(prompt, *line, None)?;
                self.emit_value(&p, false);
                self.flush_stdout();
                let mut buf = String::new();
                io::stdin().read_line(&mut buf).ok();
                Ok(())
            }
            Stmt::EngInputAssign {
                name,
                type_name,
                prompt,
                line,
            } => {
                let p = self.eval(prompt, *line, None)?;
                self.emit_value(&p, false);
                self.flush_stdout();
                let mut buf = String::new();
                io::stdin().read_line(&mut buf).ok();
                let trimmed = buf.trim().to_string();
                let v = coerce_eng_input(&trimmed, type_name, *line)?;
                self.env.insert(name, v);
                Ok(())
            }
            Stmt::EngReturn { value, line } => {
                if self.call_depth == 0 {
                    return Err(eng_return_outside_fn_err(*line));
                }
                let v = match value {
                    Some(e) => Some(self.eval(e, *line, None)?),
                    None => None,
                };
                self.return_signal = Some(v);
                Ok(())
            }
            Stmt::EngExprCall { name, args, line } => {
                // A class name builds an object here too, so a bare call
                // statement means the same thing in both orders: `Point(3, 4)။`
                // and `(3, 4) Point။`. Anything else keeps this statement's own
                // resolution (a function, then a builtin, then a variable bound
                // to a callable), which tolerates a function that returns
                // nothing -- `greet();` must not need a return value.
                // No classes defined: skip the table hash entirely.
                if !self.classes.is_empty() && self.classes.contains_key(name) {
                    let _ = self.construct_object(name, args, *line)?;
                } else {
                    self.call_named(name, args, *line)?;
                }
                Ok(())
            }
            Stmt::EngAssign { name, value, line } => {
                if self.is_pinned(name) {
                    return Err(eng_const_reassign_err(name, *line));
                }
                // `s = s + <expr>`: append into the string `s` already
                // holds instead of copying it twice. Gated on a program that
                // has strings at all (see `Env::has_strings`), and kept out
                // of line so the common `x = x + 1` assignment does not grow
                // the dispatch.
                if let Expr::Binary(lhs, '+', rhs, op_line) = value {
                    if let Expr::Ident(lhs_name) = &**lhs {
                        // The flag first: a program with no strings (an
                        // arithmetic loop) leaves after one predictable
                        // test, without even comparing the names.
                        if self.env.has_strings()
                            && lhs_name.as_str() == name.as_str()
                            && !mentions(rhs, name)
                        {
                            if let Some(result) = self.append_string(name, rhs, *line, *op_line) {
                                return result;
                            }
                        }
                    }
                }
                // A first `name = <value>;` declares the variable, so an eng
                // assignment needs no separate typed declaration.
                let v = self.eval(value, *line, Some(name))?;
                self.store_sym(name, v);
                Ok(())
            }
            Stmt::EngMathAssign {
                name,
                op,
                amount,
                line,
            } => {
                if self.is_pinned(name) {
                    return Err(eng_const_reassign_err(name, *line));
                }
                // The amount is evaluated first, against the unchanged
                // value `name` holds (the slot is only written inside
                // `read_update`), then read and updated in a single probe.
                let amt = self.eval(amount, *line, Some(name))?;
                // `s += <expr>` on strings appends in place, like
                // `s = s + x`. Out of line and gated like the assignment.
                if *op == '+' && self.env.has_strings() {
                    if let Some(result) = self.append_amount(name, &amt) {
                        return result;
                    }
                }
                self.env
                    .read_update_sym(name, |current| arith(current, &amt, *op, *line, Some(name)))
            }
            // `[a, b] = <list>;` -- one name per item, in order. The value
            // is evaluated once, so a call on the right runs once.
            Stmt::Destructure { names, value, line } => {
                let v = self.eval(value, *line, None)?;
                let items = match &v {
                    Value::List(items) | Value::Tuple(items) => items.clone(),
                    other => {
                        return Err(destructure_not_collection_err(*line, type_name_mm(other)))
                    }
                };
                if items.len() != names.len() {
                    return Err(destructure_count_err(*line, names.len(), items.len()));
                }
                for (name, item) in names.iter().zip(items.into_iter()) {
                    if self.is_pinned(name) {
                        return Err(eng_const_reassign_err(name, *line));
                    }
                    self.store(name, item);
                }
                Ok(())
            }
            // `switch (<value>) { case ... default ... }`: the first matching
            // arm only. The arm body is a `break` target of its own, so a
            // `break` in it stops the switch instead of an enclosing loop.
            Stmt::Switch {
                subject,
                arms,
                line,
            } => {
                let subject_value = self.eval(subject, *line, None)?;
                let mut chosen: Option<usize> = None;
                for (i, arm) in arms.iter().enumerate() {
                    let Some(case) = &arm.case else { continue };
                    let case_value = self.eval(case, arm.line, None)?;
                    if value_eq(&subject_value, &case_value) {
                        chosen = Some(i);
                        break;
                    }
                }
                let picked = chosen.or_else(|| arms.iter().position(|a| a.case.is_none()));
                let Some(index) = picked else {
                    return Ok(());
                };
                let outer_loop_depth = self.loop_depth;
                self.loop_depth += 1;
                let mut failure = None;
                for s in &arms[index].body {
                    if self.break_signal.is_some() || self.return_signal.is_some() {
                        break;
                    }
                    if let Err(e) = self.exec(s) {
                        failure = Some(e);
                        break;
                    }
                }
                self.break_signal = None;
                self.loop_depth = outer_loop_depth;
                if let Some(e) = failure {
                    return Err(e);
                }
                Ok(())
            }
            Stmt::EngBreak { value, line } => {
                if self.loop_depth == 0 {
                    return Err(eng_break_outside_loop_err(*line));
                }
                let v = match value {
                    Some(e) => Some(self.eval(e, *line, None)?),
                    None => None,
                };
                self.break_signal = Some(v);
                Ok(())
            }
            Stmt::Continue { line } => {
                if self.loop_depth == 0 {
                    return Err(eng_continue_outside_loop_err(*line));
                }
                self.continue_signal = true;
                Ok(())
            }
            Stmt::EngLoop { body } => {
                self.loop_depth += 1;
                let result = (|| -> Result<(), String> {
                    loop {
                        let flow = self.run_loop_body(body)?;
                        if matches!(flow, LoopFlow::Break(_)) || self.return_signal.is_some() {
                            return Ok(());
                        }
                    }
                })();
                self.loop_depth -= 1;
                result
            }
            Stmt::EngLoopAssign {
                name,
                type_name,
                is_const,
                body,
                line,
            } => {
                // `<name> :<type> = loop { ... }` / `<name> = loop { ... }`.
                if self.consts.contains(name) {
                    return Err(eng_const_reassign_err(name, *line));
                }
                if *is_const && self.env.contains_key(name) {
                    return Err(eng_pin_redeclare_err(name, *line));
                }
                // The declared name is seeded with its type's default before
                // the loop runs, so the body can accumulate into it
                // (`x :int = loop { x += 1; ... }` starts at 0).
                if let Some(t) = type_name {
                    self.env.insert(name, eng_type_default(t));
                }
                self.loop_depth += 1;
                let outcome = (|| -> Result<Option<Option<Value>>, String> {
                    loop {
                        match self.run_loop_body(body)? {
                            LoopFlow::Break(value) => return Ok(Some(value)),
                            LoopFlow::Continue | LoopFlow::Normal => {}
                        }
                        if self.return_signal.is_some() {
                            // A `return` inside the loop abandons the
                            // declaration and unwinds to the caller.
                            return Ok(None);
                        }
                    }
                })();
                self.loop_depth -= 1;
                if self.return_signal.is_some() {
                    return Ok(());
                }
                let value = match outcome? {
                    Some(Some(v)) => v,
                    Some(None) => return Err(eng_loop_no_value_err(*line)),
                    None => return Ok(()),
                };
                let value = match type_name {
                    Some(t) => check_eng_value(name, t, value, *line)?,
                    None => value,
                };
                if *is_const {
                    self.consts.insert(name.clone());
                }
                self.env.insert(name, value);
                Ok(())
            }
            Stmt::Print { value, line } => {
                let v = self.eval(value, *line, None)?;
                self.emit_value(&v, true);
                Ok(())
            }
            Stmt::InputNoAssign { value, line } => {
                let prompt = self.eval(value, *line, None)?;
                self.emit_value(&prompt, false);
                self.flush_stdout();
                let mut buf = String::new();
                io::stdin().read_line(&mut buf).ok();
                Ok(())
            }
            Stmt::InputAssign { name, value, line } => {
                let prompt = self.eval(value, *line, None)?;
                self.emit_value(&prompt, false);
                self.flush_stdout();
                let mut buf = String::new();
                io::stdin().read_line(&mut buf).ok();
                let trimmed = buf.trim().to_string();
                let inferred = infer_value(&trimmed);
                self.env.insert(name, inferred);
                Ok(())
            }
            Stmt::ExprStmt { value, line } => {
                self.eval(value, *line, None)?;
                Ok(())
            }
            Stmt::MathAssign {
                target,
                op,
                amount,
                line,
            } => {
                // One hash probe: the slot's current value is fed straight
                // into the arithmetic and the result written back through it.
                let amt = self.eval(amount, *line, None)?;
                match target {
                    Expr::Ident(name) => {
                        if self.is_pinned(name) {
                            return Err(eng_const_reassign_err(name, *line));
                        }
                        self.env.read_update(name, |current| {
                            arith(current, &amt, *op, *line, Some(name))
                        })
                    }
                    other => {
                        let current = self.eval(other, *line, None)?;
                        let next = binary_op(&current, &amt, *op, *line, None)?;
                        self.assign_index(other, next, *line)
                    }
                }
            }
            Stmt::IndexAssign {
                target,
                value,
                line,
            } => {
                let v = self.eval(value, *line, None)?;
                self.assign_index(target, v, *line)
            }
            Stmt::ForLoop {
                var_name,
                source,
                body,
                line,
            } => self.exec_for_loop(var_name, source, body, *line),
            Stmt::If { branches, .. } => {
                for branch in branches {
                    let take = match &branch.cond {
                        None => true, // the final, unconditional "else" branch
                        Some(chain) => {
                            let c = self.eval_cond_chain(chain)?;
                            if branch.negate {
                                !c
                            } else {
                                c
                            }
                        }
                    };
                    if take {
                        for s in &branch.body {
                            self.exec(s)?;
                            if self.return_signal.is_some() || self.break_signal.is_some() {
                                break;
                            }
                        }
                        break;
                    }
                }
                Ok(())
            }
            Stmt::While {
                cond,
                negate,
                body,
                line,
            } => self.exec_condition_loop(cond, *negate, body, None, *line, "while loop"),
            Stmt::EngFor {
                init,
                cond,
                step,
                body,
                line,
            } => {
                // `init` runs once, before the loop; the `step` becomes the
                // loop body's last statement, so `break` and `return` inside
                // the body leave the loop without running it.
                self.exec(init)?;
                self.exec_condition_loop(cond, false, body, Some(step), *line, "for loop")
            }
            Stmt::FuncDef {
                name,
                params,
                defaults,
                body,
                ..
            } => {
                self.functions.insert(
                    name.clone(),
                    Rc::new((
                        params.clone(),
                        body.clone(),
                        defaults.clone(),
                        Rc::clone(&self.current_source),
                    )),
                );
                Ok(())
            }
            Stmt::FuncCall { name, args, line } => {
                // A class name counts as callable wherever a callee does, the
                // same as it does in `Expr::NewObj`: `<class> ကို လုပ်ပါ။`
                // builds the object (and discards it) instead of reporting a
                // missing function.
                // No classes defined: skip the table hash entirely.
                if !self.classes.is_empty() && self.classes.contains_key(name) {
                    let _ = self.construct_object(name, args, *line)?;
                    return Ok(());
                }
                // A user function wins; otherwise a builtin, then a variable
                // bound to a first-class library function (`TOOL`), so the
                // Myanmar form `<name> ကို လုပ်ရန် <args> ဖြင့်။` works for
                // all three. The function is looked up once and handed over,
                // so the usual call hashes the name once, not twice.
                match self.functions.get(name).cloned() {
                    Some(function) => {
                        self.invoke_looked_up(name, &function, args, *line)?;
                    }
                    None => {
                        if is_eng_builtin(name) {
                            self.call_builtin(name, args, *line)?;
                        } else if let Some(Value::Callable(kind)) = self.env.get(name).cloned() {
                            self.invoke_callable(&kind, args, *line)?;
                        } else {
                            // Nothing callable by that name: report the
                            // missing-function error.
                            self.call_function(name, args, *line)?;
                        }
                    }
                }
                Ok(())
            }
            Stmt::FuncCallAssign {
                name,
                fn_name,
                args,
                line,
            } => {
                // A class name resolves here as well, so the assigning
                // sentence holds an object in either order:
                // `<var> အတွက် Point(3, 4) ကို လုပ်ပါ။` and
                // `<var> အတွက် (3, 4) Point ကို လုပ်ပါ။`.
                let result = if !self.classes.is_empty() && self.classes.contains_key(fn_name) {
                    Some(self.construct_object(fn_name, args, *line)?)
                } else {
                    match self.functions.get(fn_name).cloned() {
                        // The function was already found, so its argument count
                        // is checked and its body runs without a second lookup.
                        Some(function) => self.invoke_looked_up(fn_name, &function, args, *line)?,
                        None => {
                            if is_eng_builtin(fn_name) {
                                Some(self.call_builtin(fn_name, args, *line)?)
                            } else {
                                match self.env.get(fn_name).cloned() {
                                    Some(Value::Callable(kind)) => {
                                        Some(self.invoke_callable(&kind, args, *line)?)
                                    }
                                    _ => self.call_function(fn_name, args, *line)?,
                                }
                            }
                        }
                    }
                };
                let value = result.ok_or_else(|| {
                    format!(
                        "E071 လိုင်း {} တွင် \"{}\" အလုပ်သည် တန်ဖိုး ပြန်မပေးသဖြင့် \"{}\" ကို သိမ်းဆည်း၍မရပါ။ အလုပ်၏ နောက်ဆုံး ညွှန်ကြားချက်သည် တန်ဖိုး တစ်ခု ဖြစ်ရပါမည်။",
                        line, fn_name, name
                    )
                })?;
                self.env.insert(name, value);
                Ok(())
            }
            Stmt::LibCall {
                lib,
                fn_name,
                args,
                line,
            } => {
                self.eval_lib_call(lib, fn_name, args, *line)?;
                Ok(())
            }
            Stmt::LibCallAssign {
                name,
                lib,
                fn_name,
                args,
                line,
            } => {
                let result = self.eval_lib_call(lib, fn_name, args, *line)?;
                let value = result.ok_or_else(|| {
                    format!(
                        "E088 လိုင်း {} တွင် \"{}\" ၏ \"{}\" အလုပ်သည် တန်ဖိုး ပြန်မပေးသဖြင့် \"{}\" ကို သိမ်းဆည်း၍မရပါ။",
                        line, lib, fn_name, name
                    )
                })?;
                self.env.insert(name, value);
                Ok(())
            }
            Stmt::FuncAlias {
                original,
                aliases,
                line,
            } => {
                // `<lib> အဖြစ် <alias>။` -- aliasing a library rather than a
                // function. It also imports the library, so the alias is
                // usable on the very next line.
                if !self.functions.contains_key(original) && self.is_known_library(original) {
                    for alias in aliases {
                        self.lib_aliases.insert(alias.clone(), original.clone());
                    }
                    if !self.libraries.is_loaded(original) {
                        self.import_library(original, *line)?;
                    }
                    return Ok(());
                }
                let def = self.functions.get(original).cloned().ok_or_else(|| {
                    format!("E031 လိုင်း {} တွင် \"{}\" ဆိုသော အလုပ်ကို ရှာမတွေ့ပါ။", line, original)
                })?;
                for alias in aliases {
                    self.functions.insert(alias.clone(), Rc::clone(&def));
                }
                Ok(())
            }
            Stmt::ClassDef {
                name,
                params,
                body,
                line,
            } => {
                let mut methods: Vec<(String, Vec<String>, Vec<Stmt>)> = Vec::new();
                for s in body {
                    match s {
                        Stmt::FuncDef {
                            name: mname,
                            params: mparams,
                            body: mbody,
                            ..
                        } => {
                            methods.push((mname.clone(), mparams.clone(), mbody.clone()));
                        }
                        _ => {
                            return Err(format!(
                                "E027 လိုင်း {} တွင် \"{}\" ပုံသေ အတွင်း လုပ်ဆောင်ချက် များသာ ပါဝင်နိုင်ပါသည်။",
                                line, name
                            ));
                        }
                    }
                }
                if methods.is_empty() {
                    return Err(format!(
                        "E028 လိုင်း {} တွင် \"{}\" ပုံသေသည် တည်ဆောက်သူ လုပ်ဆောင်ချက် အနည်းဆုံး တစ်ခု လိုအပ်ပါသည်။",
                        line, name
                    ));
                }
                // A header parameter list already names the constructor's
                // parameters, so the first (constructor) method must be
                // written without a parameter list of its own.
                if params.is_some() && !methods[0].1.is_empty() {
                    return Err(format!(
                        "E096 လိုင်း {} တွင် \"{}\" ပုံသေ၏ ခေါင်းစီးတွင် တည်ဆောက်သူ အချက် များ ရေးထားပြီးဖြစ်၍ ပထမ လုပ်ဆောင်ချက်သည် အချက် များ ထပ်မံမရေးရပါ။",
                        line, name
                    ));
                }
                self.classes.insert(
                    name.clone(),
                    ClassInfo {
                        ctor_params: params.clone(),
                        methods,
                        source: Rc::clone(&self.current_source),
                    },
                );
                Ok(())
            }
            Stmt::SelfFieldSet { field, value, line } => {
                let v = self.eval(value, *line, None)?;
                match self.self_stack.last_mut() {
                    Some(fields) => {
                        if let Some(slot) = fields.iter_mut().find(|(k, _)| k == field) {
                            slot.1 = v;
                        } else {
                            fields.push((field.clone(), v));
                        }
                        Ok(())
                    }
                    None => Err(format!(
                        "E035 လိုင်း {} တွင် \"အတု\" ကို ပုံသေ တည်ဆောက်သူ အတွင်းမှာသာ သုံးနိုင်ပါသည်။",
                        line
                    )),
                }
            }
            // `<value> ကို <name> အမည်ဖြင့် ပစ်ပါ။` / `throw <value> as
            // <name>;` -- a failure raised by the program itself. It travels
            // the same `Err(String)` path as every runtime error, so the
            // enclosing `try` sees it unchanged.
            Stmt::Raise {
                identity,
                value,
                line,
            } => {
                let v = self.eval(value, *line, None)?;
                Err(raised_error(*line, identity, &display(&v)))
            }
            Stmt::TryCatch {
                try_body,
                catch_err,
                catch_var,
                catch_body,
                finally_body,
            } => {
                let try_result = self.run(try_body);
                match try_result {
                    Ok(()) => {
                        if let Some(fb) = finally_body {
                            self.run(fb)?;
                        }
                        Ok(())
                    }
                    Err(err_msg) => {
                        let matched = match (catch_err, catch_body) {
                            (Some(name), Some(cb)) => {
                                // "E" matches any error; otherwise the code or
                                // a raised error's identity must match exactly.
                                if name == "E" || error_matches(&err_msg, name) {
                                    if let Some(cv) = catch_var {
                                        self.env.insert(&cv, Value::Str(error_binding(&err_msg)));
                                    }
                                    self.run(cb)
                                } else {
                                    Err(err_msg.clone())
                                }
                            }
                            _ => Err(err_msg.clone()),
                        };
                        if let Some(fb) = finally_body {
                            self.run(fb)?;
                        }
                        matched
                    }
                }
            }
            Stmt::UseLibrary { libs, line } => {
                for (name, alias) in libs {
                    self.import_library(name, *line)?;
                    if let Some(alias) = alias {
                        self.lib_aliases.insert(alias.clone(), name.clone());
                    }
                }
                Ok(())
            }
            Stmt::RandomDecl {
                name,
                min,
                max,
                line,
            } => {
                if !self.libraries.is_loaded("ကျပန်း") {
                    return Err(format!(
                        "E064 လိုင်း {} တွင် \"ကျပန်းကိန်း\" ကို သုံးရန် \"နည်းပညာများ ကျပန်းကို သုံးမည်။\" ဖြင့် ကျပန်းနည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
                        line
                    ));
                }
                let min_v = self.eval(min, *line, None)?;
                let max_v = self.eval(max, *line, None)?;

                let min_i = as_i64(&min_v).ok_or_else(|| {
                    format!(
                        "E065 လိုင်း {} တွင် ကျပန်းကိန်း အပိုင်းအခြား၏ အစသည် ကိန်းဂဏန်း ဖြစ်ရပါမည်။",
                        line
                    )
                })?;
                let max_i = as_i64(&max_v).ok_or_else(|| {
                    format!(
                        "E065 လိုင်း {} တွင် ကျပန်းကိန်း အပိုင်းအခြား၏ အဆုံးသည် ကိန်းဂဏန်း ဖြစ်ရပါမည်။",
                        line
                    )
                })?;

                let val = crate::stdlib::random::random_int(min_i, max_i)?;
                self.env.insert(name, Value::Int(val));
                Ok(())
            }
            Stmt::Wait { amount, unit, line } => {
                if !self.libraries.is_loaded("အချိန်") {
                    return Err(format!(
                        "E063 လိုင်း {} တွင် \"စောင့်ပါ\" ကို သုံးရန် \"နည်းပညာများ အချိန်ကို သုံးမည်။\" ဖြင့် အချိန်နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
                        line
                    ));
                }
                let v = self.eval(amount, *line, None)?;
                let secs = as_f64(&v).ok_or_else(|| {
                    format!("E061 လိုင်း {} တွင် စောင့်ရန် အချိန်တန်ဖိုးသည် ကိန်းဂဏန်း ဖြစ်ရပါမည်။", line)
                })?;
                let unit = match unit {
                    WaitUnit::Seconds => crate::stdlib::time::WaitUnit::Seconds,
                    WaitUnit::Minutes => crate::stdlib::time::WaitUnit::Minutes,
                    WaitUnit::Hours => crate::stdlib::time::WaitUnit::Hours,
                };
                crate::stdlib::time::wait(secs, unit)
            }
            Stmt::HttpSend {
                name,
                lib,
                url,
                data,
                line,
            } => {
                let resolved = self.resolve_lib(lib);
                if resolved != "request" {
                    return Err(format!(
                        "E062 လိုင်း {} တွင် \"{}\" ဆိုသော နည်းပညာများကို ရှာမတွေ့ပါ။",
                        line, resolved
                    ));
                }
                if !self.libraries.is_loaded("request") {
                    return Err(format!(
                        "E078 လိုင်း {} တွင် \"request\" ကို သုံးရန် \"နည်းပညာများ request ကို သုံးမည်။\" ဖြင့် request နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
                        line
                    ));
                }
                let url_v = self.eval(url, *line, None)?;
                let data_v = self.eval(data, *line, None)?;
                let url_s = display(&url_v);
                let data_s = display(&data_v);
                let resp = crate::stdlib::request::post(&url_s, &data_s)
                    .map_err(|e| format!("{} (လိုင်း {})", e, line))?;
                self.env.insert(name, http_response_to_value(resp));
                Ok(())
            }
        }
    }

    /// Substitute "{VarName}" placeholders inside a string literal with the
    /// current value of that variable, e.g. "Hello!, {Name}".
    fn interpolate(&self, s: &str, line: usize) -> Result<String, String> {
        interpolate_text(
            s,
            line,
            |name| {
                self.env
                    .get(name)
                    .cloned()
                    .ok_or_else(|| interpolate_missing_var_err(name, line))
            },
            |field_name, whole| self.self_field_value(field_name, whole, line),
        )
    }

    /// The `{အတု <field>}` half of interpolation: reads a field off the object
    /// currently under construction (inside a class method).
    fn self_field_value(
        &self,
        field_name: &str,
        whole: &str,
        line: usize,
    ) -> Result<Value, String> {
        self_field_lookup(
            self.self_stack.last().map(|fields| fields.as_slice()),
            field_name,
            whole,
            line,
        )
    }

    /// Type-check for the "<var/val> သည် <type>" condition form.
    /// Type-check for the "<var/val> သည် <type>" condition form.
    /// "ကိန်း" (num) and "ဒဿမကိန်း" (float) also accept numeric-looking strings,
    /// per spec: `"10" သည် ကိန်း` must be true.
    fn check_type(v: &Value, type_name: &str) -> bool {
        match type_name {
            "စာသား" => matches!(v, Value::Str(_)),
            "ကိန်း" => match v {
                Value::Int(_) | Value::Float(_) => true,
                Value::Str(s) => {
                    let t = s.trim();
                    t.parse::<i64>().is_ok() || t.parse::<f64>().is_ok()
                }
                _ => false,
            },
            "ဒဿမကိန်း" => match v {
                Value::Float(_) => true,
                Value::Str(s) => {
                    let t = s.trim();
                    t.contains('.') && t.parse::<f64>().is_ok()
                }
                _ => false,
            },
            "မှန်/မှား" => matches!(v, Value::Bool(_)),
            _ => false,
        }
    }

    #[inline]
    fn eval_cond_atom(&mut self, atom: &CondAtom) -> Result<bool, String> {
        let lv = self.eval(&atom.lhs, atom.line, None)?;
        let result = if let Some(type_name) = &atom.type_check {
            Self::check_type(&lv, type_name)
        } else {
            match (&atom.op, &atom.rhs) {
                (Some(op), Some(rhs_expr)) => {
                    let rv = self.eval(rhs_expr, atom.line, None)?;
                    compare_values(&lv, &rv, op, atom.line)?
                }
                _ => match lv {
                    Value::Bool(b) => b,
                    other => {
                        return Err(format!(
                            "E043 လိုင်း {} တွင် {} တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။",
                            atom.line,
                            type_name_mm(&other)
                        ))
                    }
                },
            }
        };
        // The eng library's `!` (and any negative-form condition) flips the
        // atom's truth value.
        Ok(if atom.negate { !result } else { result })
    }

    #[inline]
    fn eval_cond_chain(&mut self, chain: &CondChain) -> Result<bool, String> {
        let mut result = self.eval_cond_atom(&chain.first)?;
        for (op, atom) in &chain.rest {
            // Every atom is always evaluated (no short-circuiting), so a
            // type error anywhere in the condition chain always surfaces
            // rather than silently being skipped.
            let v = self.eval_cond_atom(atom)?;
            result = match op {
                LogicalOp::And => result && v,
                LogicalOp::Or => result || v,
            };
        }
        Ok(result)
    }

    /// Run a `for` loop. The loop wrapper exists so `loop_depth` (which gates
    /// `break`) is restored even when the body errors out and the error is
    /// caught by an enclosing try/catch.
    fn exec_for_loop(
        &mut self,
        var_name: &str,
        source: &ForSource,
        body: &[Stmt],
        line: usize,
    ) -> Result<(), String> {
        self.loop_depth += 1;
        let result = self.exec_for_loop_inner(var_name, source, body, line);
        self.loop_depth -= 1;
        result
    }

    fn exec_for_loop_inner(
        &mut self,
        var_name: &str,
        source: &ForSource,
        body: &[Stmt],
        line: usize,
    ) -> Result<(), String> {
        match source {
            ForSource::Range {
                start,
                end,
                step,
                op,
            } => {
                let start_v = match start {
                    Some(e) => self.eval(e, line, None)?,
                    None => Value::Int(0),
                };
                let end_v = self.eval(end, line, None)?;
                let step_v = self.eval(step, line, None)?;
                if matches!(op, '+' | '-' | '*')
                    && as_f64(&step_v).map(|f| f == 0.0).unwrap_or(false)
                {
                    return Err(zero_step_err(line));
                }

                // The end is loop-invariant, so its numeric check happens
                // once instead of on every iteration.
                let end_f = as_f64(&end_v).ok_or_else(|| loop_not_numeric_err(line))?;
                let mut current = start_v;
                loop {
                    let cur_f = as_f64(&current).ok_or_else(|| loop_not_numeric_err(line))?;
                    let keep_going = match op {
                        '+' | '*' => cur_f < end_f,
                        '-' | '/' => cur_f > end_f,
                        _ => false,
                    };
                    if !keep_going {
                        break;
                    }
                    self.env.assign(var_name, current.clone());
                    if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                        || self.return_signal.is_some()
                    {
                        break;
                    }
                    current = arith(&current, &step_v, *op, line, Some(var_name))?;
                }
                Ok(())
            }
            ForSource::RangeSigned { start, end, step } => {
                let mut current = self.eval(start, line, None)?;
                let end_f = as_f64(&self.eval(end, line, None)?)
                    .ok_or_else(|| loop_not_numeric_err(line))?;
                let step_v = self.eval(step, line, None)?;
                let step_f = as_f64(&step_v).ok_or_else(|| loop_not_numeric_err(line))?;
                if step_f == 0.0 {
                    return Err(zero_step_err(line));
                }
                loop {
                    let cur_f = as_f64(&current).ok_or_else(|| loop_not_numeric_err(line))?;
                    // The step's sign picks the direction, and neither it nor
                    // the end moves, so the test stays loop-invariant.
                    let keep_going = if step_f >= 0.0 {
                        cur_f < end_f
                    } else {
                        cur_f > end_f
                    };
                    if !keep_going {
                        break;
                    }
                    self.env.assign(var_name, current.clone());
                    if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                        || self.return_signal.is_some()
                    {
                        break;
                    }
                    current = arith(&current, &step_v, '+', line, Some(var_name))?;
                }
                Ok(())
            }
            ForSource::Auto(src) => {
                let src_v = self.eval(src, line, None)?;
                match src_v {
                    Value::Int(_) | Value::Float(_) => {
                        // Bare numeric source with no step clause: auto-range
                        // from 0, incrementing by 1, matching the source value
                        // as an exclusive upper bound (so "10" loops 10 times).
                        let end_f = as_f64(&src_v).ok_or_else(|| loop_not_numeric_err(line))?;
                        let mut current = Value::Int(0);
                        loop {
                            let cur_f =
                                as_f64(&current).ok_or_else(|| loop_not_numeric_err(line))?;
                            if cur_f >= end_f {
                                break;
                            }
                            self.env.assign(var_name, current.clone());
                            if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                                || self.return_signal.is_some()
                            {
                                break;
                            }
                            current = arith(&current, &Value::Int(1), '+', line, Some(var_name))?;
                        }
                        Ok(())
                    }
                    Value::List(items) | Value::Tuple(items) => {
                        for item in items {
                            self.env.assign(var_name, item);
                            if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                                || self.return_signal.is_some()
                            {
                                break;
                            }
                        }
                        Ok(())
                    }
                    // A set yields its members and a dict its keys, in the
                    // order they were first put there.
                    Value::Set(items) => {
                        for key in items.iter() {
                            self.env.assign(var_name, key.value().clone());
                            if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                                || self.return_signal.is_some()
                            {
                                break;
                            }
                        }
                        Ok(())
                    }
                    Value::Dict(pairs) => {
                        for (k, _) in pairs.iter() {
                            self.env.assign(var_name, k.value().clone());
                            if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                                || self.return_signal.is_some()
                            {
                                break;
                            }
                        }
                        Ok(())
                    }
                    // A for loop over text visits one character per turn,
                    // the same unit `len` and `s[i]` use.
                    Value::Str(s) => {
                        for cluster in crate::text::clusters(&s) {
                            self.env.assign(var_name, Value::Str(cluster.to_string()));
                            if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                                || self.return_signal.is_some()
                            {
                                break;
                            }
                        }
                        Ok(())
                    }
                    other => Err(loop_not_iterable_err(line, type_name_mm(&other))),
                }
            }
        }
    }

    /// Call a built-in library function reached through the
    /// `<lib> ၏ <fn>(<args>) ကို လုပ်ပါ။` family of forms
    /// (`Stmt::LibCall` / `Stmt::LibCallAssign`).
    ///
    /// The library must already have been imported with
    /// `နည်းပညာများ <lib> ကို သုံးမည်။`, and `<fn>` must be one of the
    /// native functions that library exposes:
    ///
    ///   request   get(<url>) -> response, post(<url>, <data>) -> response
    ///   server    get/ရယူ(<path>, <handler>), post/ပို့(<path>, <handler>),
    ///             route/လမ်းကြောင်း(<method>, <path>, <handler>),
    ///             reply/အဖြေ(<status>, <body>) -> response,
    ///             serve/ဆောင်ရွက်(<port>) -> no value (blocks)
    ///   ကျပန်း     ကိန်း/ကိန်ပြည့်(<min>, <max>) -> int, ဒဿမ(<min>, <max>) -> float,
    ///             တန်ဖိုး(<collection>) -> a random element of it
    ///   အချိန်     စောင့်(<seconds>) -> no value
    ///
    /// `lib` may be an alias registered with `<lib> အဖြစ် <alias>။`.
    ///
    /// Returns the function's value, or `None` for the ones (like စောင့်)
    /// that only carry out an action.
    fn eval_lib_call(
        &mut self,
        lib: &str,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        let resolved = self.resolve_lib(lib);
        let lib = resolved.as_str();
        // Libraries whose functions look only at their argument *values*
        // (`ကျပန်း`, `အချိန်`) run through one value-based function, so the
        // bytecode VM can call exactly the same code. The argument count is
        // still checked before the arguments are evaluated, as it was.
        if lib_is_value_library(lib) {
            self.require_library_loaded(lib, line)?;
            let want = lib_value_arity(lib, fn_name, line)?;
            lib_fn_argc_count(lib, fn_name, args.len(), want, line)?;
            let mut values: Vec<Value> = Vec::with_capacity(args.len());
            for a in args {
                values.push(self.eval(a, line, None)?);
            }
            return lib_value_call(lib, fn_name, &values, line);
        }
        match lib {
            "request" => {
                self.require_library_loaded(LIB_REQUEST_NAME, line)?;
                match fn_name {
                    "get" => {
                        lib_fn_argc(lib, fn_name, args, 1, line)?;
                        let url_v = self.eval(&args[0], line, None)?;
                        let resp = crate::stdlib::request::get(&display(&url_v))
                            .map_err(|e| format!("{} (လိုင်း {})", e, line))?;
                        Ok(Some(http_response_to_value(resp)))
                    }
                    "post" => {
                        lib_fn_argc(lib, fn_name, args, 2, line)?;
                        let url_v = self.eval(&args[0], line, None)?;
                        let data_v = self.eval(&args[1], line, None)?;
                        let resp =
                            crate::stdlib::request::post(&display(&url_v), &display(&data_v))
                                .map_err(|e| format!("{} (လိုင်း {})", e, line))?;
                        Ok(Some(http_response_to_value(resp)))
                    }
                    _ => Err(lib_fn_unknown_err(lib, fn_name, line)),
                }
            }
            "App" => {
                self.require_library_loaded(LIB_APP_NAME, line)?;
                self.eval_app_call(fn_name, args, line)
            }
            LIB_SERVER_NAME | LIB_SERVER_NAME_MM => self.eval_server_call(fn_name, args, line),
            LIB_JSON_NAME | LIB_JSON_NAME_MM => self.eval_json_call(fn_name, args, line),
            LIB_FILE_NAME | LIB_FILE_NAME_MM => self.eval_file_call(fn_name, args, line),
            // Not a built-in: a script/package imported with
            // `နည်းပညာများ <name> ကို သုံးမည်။` registers its functions
            // globally, so `<lib> ၏ <fn>` / `<lib>.<fn>` reaches the one
            // that library defined. Functions defined outside that library
            // aren't reachable through it.
            _ => {
                let owns_fn = self
                    .lib_functions
                    .get(lib)
                    .map(|fns| fns.iter().any(|f| f == fn_name))
                    .unwrap_or(false);
                if owns_fn {
                    return self.call_function(fn_name, args, line);
                }
                if self.lib_functions.contains_key(lib) {
                    return Err(lib_fn_unknown_err(lib, fn_name, line));
                }
                Err(lib_unknown_err(lib, line))
            }
        }
    }

    /// Call one of the "server" library's functions
    /// (`Stmt::LibCall` / `Stmt::LibCallAssign` / `Expr::LibCall`).
    ///
    /// Both spellings of every function arrive here, so `server.get(...)` and
    /// `ဆာဗာ ၏ ရယူ(...)` are the same call. `serve` blocks on the accept loop
    /// and dispatches each request back into `invoke_function` -- the
    /// interpreter stays the only thing that runs Akkhara code.
    fn eval_server_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        self.require_library_loaded(LIB_SERVER_NAME, line)?;
        match fn_name {
            "get" | "ရယူ" => self.register_server_route("GET", fn_name, args, line),
            "post" | "ပို့" => self.register_server_route("POST", fn_name, args, line),
            "put" | "အစားထိုး" => {
                self.register_server_route("PUT", fn_name, args, line)
            }
            "delete" | "ဖျက်" => self.register_server_route("DELETE", fn_name, args, line),
            "patch" | "ပြင်ဆင်" => {
                self.register_server_route("PATCH", fn_name, args, line)
            }
            "route" | "လမ်းကြောင်း" => {
                lib_fn_argc(LIB_SERVER_NAME, fn_name, args, 3, line)?;
                let method_v = self.eval(&args[0], line, None)?;
                let path_v = self.eval(&args[1], line, None)?;
                let handler_v = self.eval(&args[2], line, None)?;
                let method = server_text_arg(&method_v, fn_name, "method", line)?;
                let path = server_text_arg(&path_v, fn_name, "path", line)?;
                let handler = server_text_arg(&handler_v, fn_name, "ကိုင်တွယ်သူ အမည်", line)?;
                self.add_server_route(&method, &path, &handler, line)?;
                Ok(None)
            }
            // `reply(status, body)` or `reply(status, body, content_type)`: the
            // third argument is how a handler answers with HTML or JSON instead
            // of plain text (`json.stringify` writes the body).
            "reply" | "အဖြေ" => {
                lib_fn_argc_range(LIB_SERVER_NAME, fn_name, args, 2, 3, line)?;
                let status_v = self.eval(&args[0], line, None)?;
                let body_v = self.eval(&args[1], line, None)?;
                let status = as_i64(&status_v)
                    .ok_or_else(|| server_arg_err(fn_name, "အခြေအနေကို ကိန်းပြည့်အဖြစ်", line))?;
                if !(100..=599).contains(&status) {
                    return Err(server_arg_err(
                        fn_name,
                        "100 မှ 599 အတွင်း HTTP အခြေအနေ ကုဒ်",
                        line,
                    ));
                }
                let content_type = match args.get(2) {
                    Some(expr) => {
                        let v = self.eval(expr, line, None)?;
                        server_text_arg(&v, fn_name, "content type", line)?
                    }
                    None => SERVER_DEFAULT_CONTENT_TYPE.to_string(),
                };
                Ok(Some(server_reply_value(
                    status,
                    &display(&body_v),
                    &content_type,
                    Vec::new(),
                )))
            }
            // `header(response, name, value)`: the same response with one more
            // header, so a handler can build one up before returning it.
            "header" | "ခေါင်းစီးထည့်" => {
                lib_fn_argc(LIB_SERVER_NAME, fn_name, args, 3, line)?;
                let response_v = self.eval(&args[0], line, None)?;
                let name_v = self.eval(&args[1], line, None)?;
                let value_v = self.eval(&args[2], line, None)?;
                let name = server_text_arg(&name_v, fn_name, "ခေါင်းစီး အမည်", line)?;
                match response_v {
                    Value::Object(o) if o.class == SERVER_RESPONSE_CLASS => {
                        let mut headers = server_headers_of(&o.fields);
                        headers.push((name, display(&value_v)));
                        let dict = pairs_to_dict(&headers);
                        // The fields are copied before the header is added, so
                        // the response value the program still holds keeps the
                        // headers it already had.
                        let mut fields = o.fields.clone();
                        server_set_field(&mut fields, SERVER_HEADERS, SERVER_HEADERS_MM, dict);
                        Ok(Some(Value::Object(Rc::new(ObjectValue {
                            class: o.class.clone(),
                            fields,
                        }))))
                    }
                    _ => Err(server_arg_err(
                        fn_name,
                        "\"အဖြေ\" မှ ရသော response တန်ဖိုးတစ်ခုကို ပထမ အချက်အဖြစ်",
                        line,
                    )),
                }
            }
            // `redirect(url)` / `redirect(url, status)`: a 302 (or 301, 303,
            // 307, 308) with a `Location` header and no body.
            "redirect" | "ပြန်ညွှန်း" => {
                lib_fn_argc_range(LIB_SERVER_NAME, fn_name, args, 1, 2, line)?;
                let url_v = self.eval(&args[0], line, None)?;
                let url = server_text_arg(&url_v, fn_name, "URL", line)?;
                let status = match args.get(1) {
                    Some(expr) => {
                        let v = self.eval(expr, line, None)?;
                        let code = as_i64(&v)
                            .ok_or_else(|| server_arg_err(fn_name, "အခြေအနေကို ကိန်းပြည့်အဖြစ်", line))?;
                        if !(300..=399).contains(&code) {
                            return Err(server_arg_err(
                                fn_name,
                                "300 မှ 399 အတွင်း redirect အခြေအနေ",
                                line,
                            ));
                        }
                        code
                    }
                    None => 302,
                };
                Ok(Some(server_reply_value(
                    status,
                    "",
                    "",
                    vec![("Location".to_string(), url)],
                )))
            }
            "serve" | "ဆောင်ရွက်" => {
                lib_fn_argc(LIB_SERVER_NAME, fn_name, args, 1, line)?;
                let port_v = self.eval(&args[0], line, None)?;
                let port = as_i64(&port_v)
                    .ok_or_else(|| server_arg_err(fn_name, "ဆိပ်ကမ်းကို ကိန်းပြည့်အဖြစ်", line))?;
                if !(1..=65535).contains(&port) {
                    return Err(server_arg_err(fn_name, "1 မှ 65535 အတွင်း ဆိပ်ကမ်း", line));
                }
                self.serve_server(port as u16, line)?;
                Ok(None)
            }
            _ => Err(lib_fn_unknown_err(LIB_SERVER_NAME, fn_name, line)),
        }
    }

    /// `server.get(path, handler)` / `server.post(path, handler)`: the two
    /// argument shorthands for `route(<METHOD>, path, handler)`.
    fn register_server_route(
        &mut self,
        method: &str,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        lib_fn_argc(LIB_SERVER_NAME, fn_name, args, 2, line)?;
        let path_v = self.eval(&args[0], line, None)?;
        let handler_v = self.eval(&args[1], line, None)?;
        let path = server_text_arg(&path_v, fn_name, "path", line)?;
        let handler = server_text_arg(&handler_v, fn_name, "ကိုင်တွယ်သူ အမည်", line)?;
        self.add_server_route(method, &path, &handler, line)?;
        Ok(None)
    }

    /// Register one exact method + path -> handler route.
    ///
    /// The handler has to be a function the program has already defined: a
    /// typo would otherwise only surface as a 500 on the first matching
    /// request, which is much harder to notice than a startup error. The same
    /// method + path twice is an error rather than a silent override.
    fn add_server_route(
        &mut self,
        method: &str,
        path: &str,
        handler: &str,
        line: usize,
    ) -> Result<(), String> {
        if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(server_route_err(
                &format!(
                    "\"{}\" သည် HTTP လုပ်ဆောင်ချက် မဟုတ်ပါ - \"GET\", \"POST\" စသည်ဖြင့် စာလုံးကြီးဖြင့် ရေးပါ။",
                    method
                ),
                line,
            ));
        }
        if !path.starts_with('/') {
            return Err(server_route_err(
                &format!("လမ်းကြောင်း လမ်းကြောင်း \"{}\" သည် \"/\" ဖြင့် စရပါမည်။", path),
                line,
            ));
        }
        if !self.functions.contains_key(handler) {
            return Err(server_route_err(
                &format!(
                    "\"{}\" ဆိုသော ကိုင်တွယ်သူ အလုပ်ကို ရှာမတွေ့ပါ။ လမ်းကြောင်း မမှတ်ခင် အလုပ်ကို အရင်ရေးပါ။",
                    handler
                ),
                line,
            ));
        }
        let parts = split_route_path(path);
        // A placeholder needs a name, and one name per route: two `:id` in the
        // same path would leave the handler's dict with one of them.
        let mut names: Vec<&str> = Vec::new();
        for part in &parts {
            if let PathPart::Param(name) = part {
                if name.is_empty() {
                    return Err(server_route_err(
                        &format!(
                            "လမ်းကြောင်း လမ်းကြောင်း \"{}\" တွင် \":\" နောက်၌ အချက် အမည် လိုအပ်ပါသည်။",
                            path
                        ),
                        line,
                    ));
                }
                if names.contains(&name.as_str()) {
                    return Err(server_route_err(
                        &format!(
                            "လမ်းကြောင်း လမ်းကြောင်း \"{}\" တွင် \":{}\" ကို နှစ်ခါ ရေးထားပါသည်။",
                            path, name
                        ),
                        line,
                    ));
                }
                names.push(name.as_str());
            }
        }
        let shape = route_shape(&parts);
        // Two routes that match the same requests are a mistake, so the check
        // is on the shape: `/users/:id` and `/users/:name` are one route, while
        // `/users/me` is a different one (and wins over the placeholder).
        if self
            .routes
            .iter()
            .any(|r| r.method == method && r.shape == shape)
        {
            return Err(server_route_err(
                &format!("{} {} လမ်းကြောင်းကို နှစ်ခါ မှတ်ထားပါသည် ({})။", method, path, shape),
                line,
            ));
        }
        self.routes.push(ServerRoute {
            method: method.to_string(),
            path: path.to_string(),
            parts,
            shape,
            handler: handler.to_string(),
            line,
        });
        Ok(())
    }

    /// Which route answers this request, and what the pattern captured.
    ///
    /// A registered exact path beats a pattern that would also match it
    /// (`/users/me` before `/users/:id`), and patterns are tried in the order
    /// they were registered. `None` means no route took the request.
    fn find_server_route(
        &self,
        method: &str,
        path: &str,
    ) -> Option<(usize, Vec<(String, String)>)> {
        for (i, route) in self.routes.iter().enumerate() {
            if route.method == method && route_is_literal(route) && route.path == path {
                return Some((i, Vec::new()));
            }
        }
        for (i, route) in self.routes.iter().enumerate() {
            if route.method != method || route_is_literal(route) {
                continue;
            }
            if let Some(params) = match_route(route, path) {
                return Some((i, params));
            }
        }
        None
    }

    /// The methods that could answer this path, for the `Allow` header of a
    /// 405. Sorted and de-duplicated; `HEAD` is listed next to `GET`, since a
    /// GET route is what answers a HEAD request.
    fn allowed_methods(&self, path: &str) -> Vec<String> {
        let mut methods: Vec<String> = Vec::new();
        for route in self.routes.iter() {
            if match_route(route, path).is_some() && !methods.contains(&route.method) {
                methods.push(route.method.clone());
            }
        }
        if methods.iter().any(|m| m == "GET") && !methods.iter().any(|m| m == SERVER_HEAD_METHOD) {
            methods.push(SERVER_HEAD_METHOD.to_string());
        }
        methods.sort();
        methods
    }

    /// `server.serve(port)`: bind, then answer requests until the process
    /// ends (there is no stop function yet -- a test harness ends the process,
    /// exactly like any other long-running program).
    ///
    /// What reaches a handler: the request object described next to
    /// `LIB_SERVER_NAME`, including the route's placeholders and the parsed
    /// query. What comes back: the handler's value as a response, a 404 for an
    /// unrouted path, a 405 with an `Allow` header for a known path with the
    /// wrong method, a 400/413 from the library for a request it could not
    /// read, and a 500 with the error text when a handler itself fails -- one
    /// failed request never stops the server. A `HEAD` request is answered from
    /// the `GET` route with its body left off, which is what the method asks
    /// for. Every request logs one line, so a running server leaves a trail on
    /// stdout and in the `.akop` file.
    fn serve_server(&mut self, port: u16, line: usize) -> Result<(), String> {
        let listener =
            crate::stdlib::server::Listener::bind(port).map_err(|e| server_listen_err(&e, line))?;
        self.emit_line(&format!("server listening on port {}", port));
        loop {
            let mut pending = listener.accept().map_err(|e| server_listen_err(&e, line))?;
            // A request that could not be read never reaches a handler: the
            // library's own status is the answer.
            if let Some((status, body)) = pending.problem.take() {
                self.emit_line(&format!("bad request -> {}", status));
                if let Err(e) =
                    pending.respond(status, &body, SERVER_DEFAULT_CONTENT_TYPE, &[], false)
                {
                    self.emit_line(&format!("could not answer: {}", e));
                }
                continue;
            }
            let request = match pending.request.take() {
                Some(request) => request,
                None => continue,
            };

            // A HEAD request is a GET without a body: match the GET routes
            // when there is no HEAD route of its own, and drop the body below.
            let mut head_only = false;
            let mut found = self.find_server_route(&request.method, &request.path);
            if found.is_none() && request.method == SERVER_HEAD_METHOD {
                head_only = true;
                found = self.find_server_route("GET", &request.path);
            }

            let query_params = crate::stdlib::server::split_query(&request.query);
            let default_type = || SERVER_DEFAULT_CONTENT_TYPE.to_string();
            let (status, body, content_type, response_headers) = match found {
                None => {
                    let allowed = self.allowed_methods(&request.path);
                    if allowed.is_empty() {
                        (
                            404,
                            format!("no route: {} {}", request.method, request.path),
                            default_type(),
                            Vec::new(),
                        )
                    } else {
                        (
                            405,
                            format!(
                                "method not allowed: {} {} (allowed: {})",
                                request.method,
                                request.path,
                                allowed.join(", ")
                            ),
                            default_type(),
                            vec![("Allow".to_string(), allowed.join(", "))],
                        )
                    }
                }
                Some((index, path_params)) => {
                    let (handler, route_line) = {
                        let route = &self.routes[index];
                        (route.handler.clone(), route.line)
                    };
                    match self.lookup_function(&handler, 1, route_line) {
                        Err(e) => (500, e, default_type(), Vec::new()),
                        Ok(function) => {
                            let args =
                                vec![server_request_value(&request, &path_params, &query_params)];
                            match self.invoke_function(&function, args, route_line) {
                                Ok(value) => server_response_of(value),
                                Err(e) => {
                                    self.emit_line(&format!("handler error: {}", e));
                                    (500, e, default_type(), Vec::new())
                                }
                            }
                        }
                    }
                }
            };
            self.emit_line(&format!(
                "{} {} -> {}",
                request.method, request.path, status
            ));
            if let Err(e) =
                pending.respond(status, &body, &content_type, &response_headers, head_only)
            {
                self.emit_line(&format!("could not answer: {}", e));
            }
        }
    }

    /// Call one of the "json" library's functions, in either spelling:
    /// `json.parse(text)` / `ဂျေဆန် ၏ ဖတ်(text)` and the rest.
    ///
    /// The library is the only place that knows JSON syntax; this only moves
    /// values across the boundary and turns the library's own errors into an
    /// `E132`/`E133` carrying the source line.
    fn eval_json_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        self.require_library_loaded(LIB_JSON_NAME, line)?;
        match fn_name {
            "parse" | "ဖတ်" => {
                lib_fn_argc(LIB_JSON_NAME, fn_name, args, 1, line)?;
                let text_v = self.eval(&args[0], line, None)?;
                let text = server_text_arg(&text_v, fn_name, "JSON စာသား", line)?;
                let tree =
                    crate::stdlib::json::parse(&text).map_err(|e| json_parse_err(e, line))?;
                Ok(Some(json_tree_to_value(tree)))
            }
            "stringify" | "ရေးပါ" => {
                lib_fn_argc(LIB_JSON_NAME, fn_name, args, 1, line)?;
                let v = self.eval(&args[0], line, None)?;
                let tree = value_to_json_tree(&v).map_err(|_| json_form_err(&v, line))?;
                Ok(Some(Value::Str(crate::stdlib::json::write(&tree))))
            }
            "pretty" | "လှပစွာ" => {
                lib_fn_argc(LIB_JSON_NAME, fn_name, args, 1, line)?;
                let v = self.eval(&args[0], line, None)?;
                let tree = value_to_json_tree(&v).map_err(|_| json_form_err(&v, line))?;
                Ok(Some(Value::Str(crate::stdlib::json::write_pretty(
                    &tree, 2,
                ))))
            }
            // `json.get(value, key, default)`: the lenient member read a
            // backend needs most -- a missing key, or a value that has no
            // members at all, gives the default instead of failing.
            "get" | "ရယူ" => {
                lib_fn_argc(LIB_JSON_NAME, fn_name, args, 3, line)?;
                let container = self.eval(&args[0], line, None)?;
                let key = self.eval(&args[1], line, None)?;
                let default = self.eval(&args[2], line, None)?;
                let found = match &container {
                    Value::Dict(pairs) => pairs.get(&Key::new(key.clone())).cloned(),
                    Value::Object(o) => {
                        let name = display(&key);
                        o.fields
                            .iter()
                            .find(|(k, _)| *k == name)
                            .map(|(_, v)| v.clone())
                    }
                    _ => None,
                };
                Ok(Some(found.unwrap_or(default)))
            }
            _ => Err(lib_fn_unknown_err(LIB_JSON_NAME, fn_name, line)),
        }
    }

    /// One entry point for every spelling of the file library: `file.read`,
    /// `ဖိုင်.ဖတ်`, and the Myanmar call sentences all arrive here. The disk
    /// work lives in `src/stdlib/file/mod.rs`; this is where a language value
    /// crosses over and where a failure becomes a catchable error.
    fn eval_file_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        self.require_library_loaded(LIB_FILE_NAME, line)?;
        match fn_name {
            "read" | "ဖတ်" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let text =
                    crate::stdlib::file::read(&path).map_err(|e| file_read_err(&path, &e, line))?;
                Ok(Some(Value::Str(text)))
            }
            "lines" | "လိုင်းများ" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let lines = crate::stdlib::file::lines(&path)
                    .map_err(|e| file_read_err(&path, &e, line))?;
                Ok(Some(Value::List(
                    lines.into_iter().map(Value::Str).collect(),
                )))
            }
            "write" | "ရေး" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 2, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let text = display(&self.eval(&args[1], line, None)?);
                crate::stdlib::file::write(&path, &text)
                    .map_err(|e| file_write_err(&path, &e, line))?;
                Ok(None)
            }
            "append" | "ထပ်" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 2, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let text = display(&self.eval(&args[1], line, None)?);
                crate::stdlib::file::append(&path, &text)
                    .map_err(|e| file_write_err(&path, &e, line))?;
                Ok(None)
            }
            "exists" | "ရှိ" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                Ok(Some(Value::Bool(crate::stdlib::file::exists(&path))))
            }
            "list" | "စာရင်း" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let names =
                    crate::stdlib::file::list(&path).map_err(|e| file_list_err(&path, &e, line))?;
                Ok(Some(Value::List(
                    names.into_iter().map(Value::Str).collect(),
                )))
            }
            "size" | "အရွယ်" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                let size =
                    crate::stdlib::file::size(&path).map_err(|e| file_size_err(&path, &e, line))?;
                Ok(Some(Value::Int(size.min(i64::MAX as u64) as i64)))
            }
            "delete" | "ဖျက်" => {
                lib_fn_argc(LIB_FILE_NAME, fn_name, args, 1, line)?;
                let path = self.file_path_arg(&args[0], fn_name, line)?;
                crate::stdlib::file::delete(&path).map_err(|e| file_delete_err(&path, &e, line))?;
                Ok(None)
            }
            _ => Err(lib_fn_unknown_err(LIB_FILE_NAME, fn_name, line)),
        }
    }

    /// The path argument of a file call: a plain string, as written on disk.
    fn file_path_arg(&mut self, e: &Expr, fn_name: &str, line: usize) -> Result<String, String> {
        match self.eval(e, line, None)? {
            Value::Str(path) => Ok(path),
            other => Err(file_path_arg_err(fn_name, &display(&other), line)),
        }
    }

    /// Call one of the `App` GUI library's functions
    /// (`Stmt::LibCall` / `Stmt::LibCallAssign` / `Expr::LibCall`).
    ///
    /// Everything the GUI needs is a plain value here: handles are objects
    /// carrying an id, callbacks are function *names* as text, and the
    /// windows/widgets themselves live in the library's own model. `run`
    /// blocks until its window closes, and every callback the GUI sends is
    /// dispatched back into `call_function` by name.
    fn eval_app_call(
        &mut self,
        fn_name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        let mut vals: Vec<Value> = Vec::with_capacity(args.len());
        for arg in args {
            vals.push(self.eval(arg, line, None)?);
        }
        let count = vals.len();
        let num = |i: usize| app_num(&vals[i], fn_name, line);
        let handle = |i: usize| app_handle_id(&vals[i], fn_name, line);
        let text = |i: usize| display(&vals[i]);

        match fn_name {
            // ----- window -----
            "screen" => {
                app_argc(fn_name, count, 2, 2, line)?;
                Ok(Some(app_window_handle(crate::stdlib::app::screen(
                    num(0)?,
                    num(1)?,
                ))))
            }
            "title" => {
                app_argc(fn_name, count, 2, 2, line)?;
                let win = handle(0)?;
                crate::stdlib::app::title(win, &text(1)).map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "run" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let win = handle(0)?;
                // The callback the GUI hands back is a function name; the
                // interpreter is the only side that can call it.
                let mut on_callback = |name: &str| -> Result<(), String> {
                    if !self.functions.contains_key(name) {
                        return Err(app_err(
                            crate::stdlib::app::err_missing_callback(name),
                            line,
                        ));
                    }
                    self.call_function(name, &[], line).map(|_| ())
                };
                crate::stdlib::app::run(win, &mut on_callback).map_err(|e| {
                    // Errors out of a callback already carry their own line.
                    if e.contains("လိုင်း ") {
                        e
                    } else {
                        app_err(e, line)
                    }
                })?;
                Ok(None)
            }
            "close" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let win = handle(0)?;
                crate::stdlib::app::close(win).map_err(|e| app_err(e, line))?;
                Ok(None)
            }

            // ----- widgets -----
            "label" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let win = handle(0)?;
                let id = crate::stdlib::app::label(win, &text(1), num(2)?, num(3)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "label")))
            }
            "button" => {
                app_argc(fn_name, count, 4, 5, line)?;
                let win = handle(0)?;
                let callback = if count >= 5 {
                    Some(app_func_name(&vals[4], fn_name, line)?)
                } else {
                    None
                };
                let id = crate::stdlib::app::button(
                    win,
                    &text(1),
                    num(2)?,
                    num(3)?,
                    callback.as_deref(),
                )
                .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "button")))
            }
            "input" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let win = handle(0)?;
                let id = crate::stdlib::app::input(win, num(1)?, num(2)?, num(3)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "input")))
            }
            "textarea" => {
                app_argc(fn_name, count, 5, 5, line)?;
                let win = handle(0)?;
                let id = crate::stdlib::app::textarea(win, num(1)?, num(2)?, num(3)?, num(4)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "textarea")))
            }
            "checkbox" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let win = handle(0)?;
                let id = crate::stdlib::app::checkbox(win, &text(1), num(2)?, num(3)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "checkbox")))
            }
            "choice" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let win = handle(0)?;
                let items = app_items(&vals[1], fn_name, line)?;
                let id = crate::stdlib::app::choice(win, items, num(2)?, num(3)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "choice")))
            }
            "listbox" => {
                app_argc(fn_name, count, 6, 6, line)?;
                let win = handle(0)?;
                let items = app_items(&vals[1], fn_name, line)?;
                let id =
                    crate::stdlib::app::listbox(win, items, num(2)?, num(3)?, num(4)?, num(5)?)
                        .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "listbox")))
            }
            "table" => {
                app_argc(fn_name, count, 7, 7, line)?;
                let win = handle(0)?;
                let headers = app_items(&vals[1], fn_name, line)?;
                let rows = app_rows(&vals[2], fn_name, line)?;
                let id = crate::stdlib::app::table(
                    win,
                    headers,
                    rows,
                    num(3)?,
                    num(4)?,
                    num(5)?,
                    num(6)?,
                )
                .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "table")))
            }
            "image" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let win = handle(0)?;
                let path = app_func_name(&vals[1], fn_name, line)
                    .map_err(|_| app_want_text_err(fn_name, line, "ပုံဖိုင် လမ်းကြောင်း စာသား"))?;
                let id = crate::stdlib::app::image(win, &path, num(2)?, num(3)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "image")))
            }
            "canvas" => {
                app_argc(fn_name, count, 5, 5, line)?;
                let win = handle(0)?;
                let id = crate::stdlib::app::canvas(win, num(1)?, num(2)?, num(3)?, num(4)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(Some(app_widget_handle(id, "canvas")))
            }

            // ----- values, geometry, style -----
            "get" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let widget = handle(0)?;
                let value = crate::stdlib::app::get(widget).map_err(|e| app_err(e, line))?;
                Ok(Some(app_value_to(value)))
            }
            "set" => {
                app_argc(fn_name, count, 2, 2, line)?;
                let widget = handle(0)?;
                let value = app_value_from(&vals[1]);
                crate::stdlib::app::set(widget, value).map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            // `App.items(w)` / `App.set_items(w, list)`: the item list of a
            // choice/listbox, or the rows of a table.
            "items" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let widget = handle(0)?;
                let value = crate::stdlib::app::items(widget).map_err(|e| app_err(e, line))?;
                Ok(Some(app_value_to(value)))
            }
            "set_items" => {
                app_argc(fn_name, count, 2, 2, line)?;
                let widget = handle(0)?;
                let value = app_items_value(&vals[1], fn_name, line)?;
                crate::stdlib::app::set_items(widget, value).map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            // `App.cell(t, row, col)` / `App.set_cell(t, row, col, v)`:
            // one table cell read or written by position.
            "cell" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let widget = handle(0)?;
                let row = app_index(&vals[1], fn_name, line)?;
                let column = app_index(&vals[2], fn_name, line)?;
                let value =
                    crate::stdlib::app::cell(widget, row, column).map_err(|e| app_err(e, line))?;
                Ok(Some(app_value_to(value)))
            }
            "set_cell" => {
                app_argc(fn_name, count, 4, 4, line)?;
                let widget = handle(0)?;
                let row = app_index(&vals[1], fn_name, line)?;
                let column = app_index(&vals[2], fn_name, line)?;
                let value = app_value_from(&vals[3]);
                crate::stdlib::app::set_cell(widget, row, column, &value)
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            // `App.number(widget)` / `App.number("12.5")`: the value of a
            // widget -- or a piece of text -- read as a number, so a text
            // box can be used in arithmetic (`x :float = App.number(box);`).
            "number" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let text = match &vals[0] {
                    Value::Object(..) => {
                        let widget = handle(0)?;
                        let value =
                            crate::stdlib::app::get(widget).map_err(|e| app_err(e, line))?;
                        match value {
                            crate::stdlib::app::AppValue::Text(s) => s,
                            crate::stdlib::app::AppValue::Int(i) => return Ok(Some(Value::Int(i))),
                            crate::stdlib::app::AppValue::Float(f) => {
                                return Ok(Some(Value::Float(f)))
                            }
                            crate::stdlib::app::AppValue::Bool(_)
                            | crate::stdlib::app::AppValue::Items(_)
                            | crate::stdlib::app::AppValue::Rows(_) => {
                                return Err(app_want_text_err(fn_name, line, "စာသား သို့မဟုတ် ကိန်းဂဏန်း"))
                            }
                        }
                    }
                    other => display(other),
                };
                match app_parse_number(&text) {
                    Some(v) => Ok(Some(v)),
                    None => Err(app_err(crate::stdlib::app::err_not_a_number(&text), line)),
                }
            }
            "move" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let widget = handle(0)?;
                crate::stdlib::app::move_to(widget, num(1)?, num(2)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "size" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let widget = handle(0)?;
                crate::stdlib::app::resize(widget, num(1)?, num(2)?)
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "color" => {
                app_argc(fn_name, count, 2, 3, line)?;
                let widget = handle(0)?;
                let fg = if !matches!(vals[1], Value::Str(_)) {
                    return Err(app_want_text_err(fn_name, line, "အရောင်စာသား"));
                } else {
                    display(&vals[1])
                };
                let bg = if count >= 3 {
                    Some(display(&vals[2]))
                } else {
                    None
                };
                crate::stdlib::app::color(widget, Some(&fg), bg.as_deref())
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "font" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let widget = handle(0)?;
                let name = app_func_name(&vals[1], fn_name, line)?;
                crate::stdlib::app::font(widget, &name, num(2)?).map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "show" | "hide" | "enable" | "disable" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let widget = handle(0)?;
                let result = match fn_name {
                    "show" => crate::stdlib::app::show(widget),
                    "hide" => crate::stdlib::app::hide(widget),
                    "enable" => crate::stdlib::app::enable(widget),
                    _ => crate::stdlib::app::disable(widget),
                };
                result.map_err(|e| app_err(e, line))?;
                Ok(None)
            }

            // ----- events -----
            "on_key" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let win = handle(0)?;
                let key = app_func_name(&vals[1], fn_name, line)?;
                let func = app_func_name(&vals[2], fn_name, line)?;
                crate::stdlib::app::on_key(win, &key, &func).map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "every" => {
                app_argc(fn_name, count, 3, 3, line)?;
                let win = handle(0)?;
                let ms = as_i64(&vals[1])
                    .filter(|ms| *ms > 0)
                    .ok_or_else(|| app_want_text_err(fn_name, line, "1 နှင့်အထက် မီလီစက္ကန့် ကိန်းပြည့်"))?;
                let func = app_func_name(&vals[2], fn_name, line)?;
                crate::stdlib::app::every(win, ms as u64, &func).map_err(|e| app_err(e, line))?;
                Ok(None)
            }

            // ----- dialogs -----
            "message" => {
                app_argc(fn_name, count, 1, 1, line)?;
                crate::stdlib::app::message(&text(0));
                Ok(None)
            }
            "ask" => {
                app_argc(fn_name, count, 1, 1, line)?;
                Ok(Some(Value::Bool(crate::stdlib::app::ask(&text(0)))))
            }
            "pick_file" => {
                app_argc(fn_name, count, 0, 0, line)?;
                Ok(Some(Value::Str(crate::stdlib::app::pick_file())))
            }

            // ----- canvas drawing -----
            "rect" => {
                app_argc(fn_name, count, 6, 6, line)?;
                let cv = handle(0)?;
                crate::stdlib::app::rect(
                    cv,
                    num(1)?,
                    num(2)?,
                    num(3)?,
                    num(4)?,
                    &display(&vals[5]),
                )
                .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "circle" => {
                app_argc(fn_name, count, 5, 5, line)?;
                let cv = handle(0)?;
                crate::stdlib::app::circle(cv, num(1)?, num(2)?, num(3)?, &display(&vals[4]))
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "line" => {
                app_argc(fn_name, count, 6, 6, line)?;
                let cv = handle(0)?;
                crate::stdlib::app::line(
                    cv,
                    num(1)?,
                    num(2)?,
                    num(3)?,
                    num(4)?,
                    &display(&vals[5]),
                )
                .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "text" => {
                app_argc(fn_name, count, 5, 5, line)?;
                let cv = handle(0)?;
                crate::stdlib::app::text(cv, num(1)?, num(2)?, &text(3), &display(&vals[4]))
                    .map_err(|e| app_err(e, line))?;
                Ok(None)
            }
            "clear" => {
                app_argc(fn_name, count, 1, 1, line)?;
                let cv = handle(0)?;
                crate::stdlib::app::clear(cv).map_err(|e| app_err(e, line))?;
                Ok(None)
            }

            _ => Err(lib_fn_unknown_err(LIB_APP_NAME, fn_name, line)),
        }
    }

    /// Guard for library functions reached through the `<lib> ၏ <fn>`
    /// syntax: the library has to have been imported first, exactly like
    /// the keyword forms (`စောင့်ပါ`, `ကျပန်းကိန်း`, ...) require.
    fn require_library_loaded(&self, lib: &str, line: usize) -> Result<(), String> {
        if self.libraries.is_loaded(lib) {
            Ok(())
        } else {
            Err(format!(
                "E089 လိုင်း {} တွင် \"{}\" ကို သုံးရန် \"နည်းပညာများ {} ကို သုံးမည်။\" ဖြင့် နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
                line, lib, lib
            ))
        }
    }

    /// Imports one library by name, in this order:
    ///   1. built-ins (`ကျပန်း`, `အချိန်`, `request`) compiled into akk,
    ///   2. a package downloaded with `akk install <name>`, and
    ///   3. a plain `<name>.akk` script next to the running program.
    /// Anything else is the "library not found" error (E062). A script or
    /// package is plain Akkhara, so loading it just means running it --
    /// that registers its function/class definitions the same way any
    /// top-level definition does -- and the functions it defines are
    /// remembered so `<lib> ၏ <fn>` reaches exactly those.
    fn import_library(&mut self, name: &str, line: usize) -> Result<(), String> {
        if self.libraries.is_loaded(name) {
            // Already brought in: running it again would re-run its
            // top-level statements and re-register everything it defines.
            return Ok(());
        }
        // A built-in library is compiled in. Libraries that answer to two
        // names (server/ဆာဗာ, json/ဂျေဆန်, file/ဖိုင်) mark every spelling
        // loaded, so importing either one makes both call spellings work.
        if let Some(names) = crate::project::library::builtin_names(name) {
            for builtin in names {
                self.libraries.mark_loaded(builtin);
            }
            return Ok(());
        }
        let src = self
            .libraries
            .find_dynamic_source(name)
            .or_else(|| self.libraries.find_script_source(name));
        match src {
            Some(src) => self.run_library_source(name, &src, line),
            None => Err(lib_not_found_err(name, line)),
        }
    }

    /// Lexes, parses and runs one script/package library's source, then
    /// records the functions it defined. `begin_loading`/`end_loading`
    /// turn an import cycle (a library that imports itself, directly or
    /// through other scripts) into the E119 error instead of infinite
    /// recursion; the library is only marked loaded once it succeeds.
    fn run_library_source(&mut self, name: &str, src: &str, line: usize) -> Result<(), String> {
        if !self.libraries.begin_loading(name) {
            return Err(lib_cycle_err(name, line));
        }
        let before: std::collections::HashSet<String> = self.functions.keys().cloned().collect();
        let result = (|| -> Result<(), String> {
            let tokens = crate::frontend::lexer::lex(src).map_err(|e| {
                format!(
                    "E066 လိုင်း {} တွင် \"{}\" နည်းပညာကို ဖတ်ရာတွင် အမှား ဖြစ်ပေါ်ခဲ့ပါသည် - {}",
                    line, name, e
                )
            })?;
            let stmts = crate::frontend::parser::parse(&tokens).map_err(|e| {
                format!(
                    "E067 လိုင်း {} တွင် \"{}\" နည်းပညာကို ခွဲခြမ်းစိတ်ဖြာ လုပ်ရာတွင် အမှား ဖြစ်ပေါ်ခဲ့ပါသည် - {}",
                    line, name, e
                )
            })?;
            // Rendering here keeps a library's runtime error pointing at the
            // library's own line, not at the same line of the entry file.
            self.run_with_source(&stmts, src)
        })();
        self.libraries.end_loading(name);
        result?;
        let defined: Vec<String> = self
            .functions
            .keys()
            .filter(|k| !before.contains(*k))
            .cloned()
            .collect();
        self.lib_functions.insert(name.to_string(), defined);
        self.libraries.mark_loaded(name);
        Ok(())
    }

    /// Is `name` a library this binary knows about? Used to tell
    /// `<lib> အဖြစ် <alias>။` (a library alias) apart from the older
    /// `<fn> အဖြစ် <alias>` function alias. A name counts when it's a
    /// built-in, a downloaded package, or a plain `<name>.akk` script.
    fn is_known_library(&self, name: &str) -> bool {
        crate::project::library::is_builtin_library(name)
            || self.libraries.find_dynamic_source(name).is_some()
            || self.libraries.find_script_source(name).is_some()
    }

    /// Rewrites a `<lib>` written in source through any registered alias,
    /// so `r ကိန်း(1, 10) ကို လုပ်ပါ။` dispatches to `ကျပန်း`. Names with
    /// no alias pass through unchanged.
    fn resolve_lib(&self, name: &str) -> String {
        self.lib_aliases
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    /// Evaluate an expression.
    fn eval(&mut self, expr: &Expr, line: usize, var_ctx: Option<&str>) -> Result<Value, String> {
        match expr {
            Expr::Int(i) => Ok(Value::Int(*i)),
            Expr::Float(f) => Ok(Value::Float(*f)),
            Expr::BoolLit(b) => Ok(Value::Bool(*b)),
            Expr::NullLit => Ok(Value::Null),
            Expr::Ident(name) => match self.env.get_sym(name).cloned() {
                Some(value) => Ok(value),
                // A name that is not a variable but is a function is the
                // function itself, the user-function half of `Tools.add`:
                // `f = double;` then `f(3)` / `map(xs, f)` both work. A typo
                // that matches no function or variable is still E030.
                None if self.functions.contains_key(name.as_str()) => {
                    Ok(Value::Callable(Rc::new(Callable::User(name.to_string()))))
                }
                None => Err(format!(
                    "E030 လိုင်း {} တွင် \"{}\" ဆိုသော ကိန်းရှင်ကို ရှာမတွေ့ပါ။",
                    line, name
                )),
            },
            Expr::Binary(l, op, r, op_line) => {
                let lv = self.eval(l, line, var_ctx)?;
                let rv = self.eval(r, line, var_ctx)?;
                arith(&lv, &rv, *op, *op_line, var_ctx)
            }
            Expr::Compare(l, op, r, op_line) => {
                let lv = self.eval(l, line, var_ctx)?;
                let rv = self.eval(r, line, var_ctx)?;
                Ok(Value::Bool(compare_values(&lv, &rv, op, *op_line)?))
            }
            // Membership: `x in xs` (eng) and `xs ထဲ x` (Myanmar), the
            // operator spelling of `contains(xs, x)`.
            Expr::Contains(haystack, needle, op_line) => {
                let haystack = self.eval(haystack, line, var_ctx)?;
                let needle = self.eval(needle, line, var_ctx)?;
                Ok(Value::Bool(value_contains(&haystack, &needle, *op_line)?))
            }
            Expr::Logical(l, op, r, op_line) => {
                let lv = self.eval(l, line, var_ctx)?;
                let left = bool_operand(&lv, *op_line)?;
                // Short-circuit: the right operand is only evaluated when
                // the left one does not already decide the result.
                match op {
                    LogicalOp::And if !left => Ok(Value::Bool(false)),
                    LogicalOp::Or if left => Ok(Value::Bool(true)),
                    _ => {
                        let rv = self.eval(r, line, var_ctx)?;
                        Ok(Value::Bool(bool_operand(&rv, *op_line)?))
                    }
                }
            }
            // `<cond> ? <then> : <else>`: a condition, then only the branch
            // it picks. The other branch is not evaluated at all.
            Expr::Ternary(cond, then_expr, else_expr, op_line) => {
                let c = self.eval(cond, line, var_ctx)?;
                if bool_operand(&c, *op_line)? {
                    self.eval(then_expr, line, var_ctx)
                } else {
                    self.eval(else_expr, line, var_ctx)
                }
            }
            Expr::Not(inner, op_line) => {
                let v = self.eval(inner, line, var_ctx)?;
                Ok(Value::Bool(!bool_operand(&v, *op_line)?))
            }
            Expr::NumLit(s) => {
                if s.contains('.') {
                    s.parse::<f64>()
                        .map(Value::Float)
                        .map_err(|_| format!("E047 လိုင်း {} တွင် ကိန်းဂဏန်း တန်ဖိုးမှားနေသည်။", line))
                } else {
                    s.parse::<i64>()
                        .map(Value::Int)
                        .map_err(|_| format!("E047 လိုင်း {} တွင် ကိန်းဂဏန်း တန်ဖိုးမှားနေသည်။", line))
                }
            }
            Expr::StrLit(s) => Ok(Value::Str(self.interpolate(s, line)?)),
            Expr::Neg(inner, neg_line) => {
                let iv = self.eval(inner, line, var_ctx)?;
                match iv {
                    Value::Int(i) => Ok(Value::Int(-i)),
                    Value::Float(f) => Ok(Value::Float(-f)),
                    other => Err(format!(
                        "E041 လိုင်း {} တွင် {} ကို အနုတ် (-) လုပ်၍မရပါ။",
                        neg_line,
                        type_name_mm(&other)
                    )),
                }
            }
            Expr::ListLit(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for it in items {
                    vals.push(self.eval(it, line, var_ctx)?);
                }
                Ok(Value::List(vals))
            }
            Expr::TupleLit(items) => {
                let mut vals = Vec::with_capacity(items.len());
                for it in items {
                    vals.push(self.eval(it, line, var_ctx)?);
                }
                Ok(Value::Tuple(vals))
            }
            Expr::SetLit(items) => {
                // `IndexSet` keeps a value where it first appeared and drops
                // repeats -- the same rule the linear version had.
                let mut vals: IndexSet<Key> = IndexSet::with_capacity(items.len());
                for it in items {
                    let v = self.eval(it, line, var_ctx)?;
                    vals.insert(Key::new(v));
                }
                Ok(Value::Set(Rc::new(vals)))
            }
            Expr::DictLit(pairs) => {
                // A repeated key keeps its first position and takes the last
                // value: `insert` updates in place and never moves a key.
                let mut out: IndexMap<Key, Value> = IndexMap::with_capacity(pairs.len());
                for (k, v) in pairs {
                    let kv = self.eval(k, line, var_ctx)?;
                    let vv = self.eval(v, line, var_ctx)?;
                    out.insert(Key::new(kv), vv);
                }
                Ok(Value::Dict(Rc::new(out)))
            }
            Expr::Index(base, indices) => {
                // `<variable>[<index>]` reads the binding in place, copying
                // only the item it picks. `eval` on the base first copied the
                // whole container -- a variable read returns a `Value` by
                // value -- so 10k reads of `xs[0]` cost 4 ms on a 16-item
                // list and 588 ms on a 4096-item one (benchmarks/BASELINE.md).
                // Index expressions run before the borrow: a call written
                // there runs in its own frame, whose writes `Env`'s undo log
                // replays, so the binding cannot change here. The existence
                // check keeps the error order -- a missing base is E030
                // before the index expressions run.
                if let Expr::Ident(name) = &**base {
                    if self.env.contains_key(name) {
                        let mut keys = Vec::with_capacity(indices.len());
                        for idx_e in indices {
                            keys.push(self.eval(idx_e, line, var_ctx)?);
                        }
                        if let Some(value) = self.env.get(name) {
                            return index_value(value, &keys, line);
                        }
                    }
                }
                let base_v = self.eval(base, line, var_ctx)?;
                let mut keys = Vec::with_capacity(indices.len());
                for idx_e in indices {
                    keys.push(self.eval(idx_e, line, var_ctx)?);
                }
                index_value(&base_v, &keys, line)
            }
            Expr::LibCall(lib, fn_name, arg_exprs, call_line) => {
                // `<lib>.<fn>(args)` -- the English spelling of
                // `<lib> ၏ <fn>(args) ကို လုပ်ပါ။`. The library still has to
                // be imported, and `lib` may be a registered alias.
                self.eval_lib_call(lib, fn_name, arg_exprs, *call_line)?
                    .ok_or_else(|| eng_lib_no_value_err(lib, fn_name, *call_line))
            }
            Expr::LibFnRef(lib, fn_name, refline) => {
                // A name that is a live variable is not a library: `<var>.<field>`
                // reads a field off the variable's value, exactly like
                // `<var> ၏ <field>`. Imports live in their own tables, never
                // in the variable environment, so a variable always wins.
                if let Some(value) = self.env.get(lib).cloned() {
                    return field_of(&value, fn_name, *refline);
                }
                // `<lib>.<fn>` without a call is a first-class reference:
                // its value binds the library function, so `TOOL = Tools.add;`
                // then `TOOL(1, 100)` calls it. The library must be imported,
                // and for a script/package library the function must be one
                // it defines.
                let resolved = self.resolve_lib(lib);
                let lib = resolved.as_str();
                if lib == LIB_REQUEST_NAME
                    || lib == "ကျပန်း"
                    || lib == "အချိန်"
                    || lib == LIB_JSON_NAME
                    || lib == LIB_JSON_NAME_MM
                    || lib == LIB_FILE_NAME
                    || lib == LIB_FILE_NAME_MM
                {
                    self.require_library_loaded(lib, *refline)?;
                } else {
                    let owns_fn = self
                        .lib_functions
                        .get(lib)
                        .map(|fns| fns.iter().any(|f| f == fn_name))
                        .unwrap_or(false);
                    if !owns_fn {
                        if self.lib_functions.contains_key(lib) {
                            return Err(lib_fn_unknown_err(lib, fn_name, *refline));
                        }
                        return Err(lib_unknown_err(lib, *refline));
                    }
                }
                Ok(Value::Callable(Rc::new(Callable::Library {
                    lib: lib.to_string(),
                    fn_name: fn_name.clone(),
                })))
            }
            Expr::Lambda {
                params,
                defaults,
                body,
                line: l,
            } => Ok(Value::Callable(Rc::new(Callable::Lambda {
                def: (
                    params.clone(),
                    body.clone(),
                    defaults.clone(),
                    Rc::clone(&self.current_source),
                ),
                line: *l,
            }))),
            Expr::NewObj(class_name, arg_exprs, new_line) => {
                // `name(args)` in an expression reaches here (the parser uses
                // this node for any call-shaped `<name>(...)`): a user class
                // wins, then a user function, then an eng builtin. Anything
                // else falls through to the class-not-found error.
                if self.classes.is_empty() || !self.classes.contains_key(class_name) {
                    if let Some(function) = self.functions.get(class_name).cloned() {
                        let result =
                            self.invoke_looked_up(class_name, &function, arg_exprs, *new_line)?;
                        return result.ok_or_else(|| eng_no_return_err(class_name, *new_line));
                    }
                    if is_eng_builtin(class_name) {
                        return self.call_builtin(class_name, arg_exprs, *new_line);
                    }
                    // A variable holding a callable: `TOOL(1, 100)` invokes
                    // the library function `TOOL` was bound to.
                    if let Some(Value::Callable(kind)) = self.env.get(class_name).cloned() {
                        return self.invoke_callable(&kind, arg_exprs, *new_line);
                    }
                }
                self.construct_object(class_name, arg_exprs, *new_line)
            }
            Expr::HttpGet(lib, url_expr, gline) => {
                let resolved = self.resolve_lib(lib);
                if resolved != LIB_REQUEST_NAME {
                    return Err(format!(
                        "E062 လိုင်း {} တွင် \"{}\" ဆိုသော နည်းပညာများကို ရှာမတွေ့ပါ။",
                        gline, resolved
                    ));
                }
                if !self.libraries.is_loaded(LIB_REQUEST_NAME) {
                    return Err(format!(
                        "E078 လိုင်း {} တွင် \"request\" ကို သုံးရန် \"နည်းပညာများ request ကို သုံးမည်။\" ဖြင့် request နည်းပညာများကို အရင်ထည့်သွင်းရပါမည်။",
                        gline
                    ));
                }
                let url_v = self.eval(url_expr, *gline, var_ctx)?;
                let url_s = display(&url_v);
                let resp = crate::stdlib::request::get(&url_s)
                    .map_err(|e| format!("{} (လိုင်း {})", e, gline))?;
                Ok(http_response_to_value(resp))
            }
            Expr::FieldAccess(obj_expr, field, fline) => {
                let ov = self.eval(obj_expr, line, var_ctx)?;
                field_of(&ov, field, *fline)
            }
        }
    }

    /// Look up a user-defined function, bind its argument(s) to its
    /// parameter(s) in the shared environment, and run its body. If the
    /// body's final statement is a bare expression statement (`ExprStmt`),
    /// that expression's value is returned as the function's "return value";
    /// otherwise `None` is returned (the function produced no value).
    fn call_function(
        &mut self,
        name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        // Look the function up (and check its argument count) *before*
        // evaluating the arguments: a call with the wrong number of
        // arguments must not run their side effects.
        let function = self.lookup_function(name, args.len(), line)?;
        self.invoke_looked_up(name, &function, args, line)
    }

    /// The parameter list and body of the function `name`, with `E031` when
    /// there is no such function and `E033` when it does not take `argc`
    /// arguments. Split out of `call_function` so a wrong argument count is
    /// reported before any argument is evaluated, and so a caller that
    /// already holds evaluated values (the `server` library's handler call)
    /// can still check both conditions first.
    fn lookup_function(&self, name: &str, argc: usize, line: usize) -> Result<Rc<FnDef>, String> {
        let function = self.find_function(name, line)?;
        self.check_arity(name, &function, argc, line)?;
        Ok(function)
    }

    /// The function `name` holds, or `E031` when there is no such function.
    /// Split out so a caller that already found the function (the call
    /// statements, which look it up to tell a user function from a builtin)
    /// does not have to hash the name a second time.
    fn find_function(&self, name: &str, line: usize) -> Result<Rc<FnDef>, String> {
        match self.functions.get(name) {
            Some(v) => Ok(Rc::clone(v)),
            None => Err(eng_missing_function_err(line, name)),
        }
    }

    /// `E033` when `function` does not take `argc` arguments.
    fn check_arity(
        &self,
        name: &str,
        function: &FnDef,
        argc: usize,
        line: usize,
    ) -> Result<(), String> {
        let total = function.0.len();
        // Trailing parameters may have defaults, so a call can supply fewer
        // arguments -- but never fewer than the parameters without one.
        let required = function.2.iter().filter(|d| d.is_none()).count();
        if argc < required || argc > total {
            return Err(eng_arity_err(name, argc, required, total, line));
        }
        Ok(())
    }

    /// Run a call whose function has already been looked up -- the argument
    /// count is checked before any argument is evaluated, exactly as
    /// `call_function` does it.
    fn invoke_looked_up(
        &mut self,
        name: &str,
        function: &Rc<FnDef>,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        self.check_arity(name, function, args.len(), line)?;
        // Evaluate into a recycled buffer: `invoke_function` empties it and
        // pushes it back, so the usual call allocates no `Vec` of its own.
        let mut arg_values = self.arg_bufs.pop().unwrap_or_default();
        for e in args {
            arg_values.push(self.eval(e, line, None)?);
        }
        self.invoke_function(function, arg_values, line)
    }

    /// Run one already-looked-up function body with already-evaluated
    /// arguments. `call_function` is the general entry point; the `server`
    /// library uses this one because the request object it passes is built by
    /// the interpreter rather than written as an argument expression.
    fn invoke_function(
        &mut self,
        function: &FnDef,
        mut arg_values: Vec<Value>,
        line: usize,
    ) -> Result<Option<Value>, String> {
        let (params, body, defaults, source) = function;
        // The interpreter's own frames are what a deep recursion exhausts,
        // so the limit is checked here, before another frame is pushed. The
        // error is an ordinary Akkhara error (E135), so try/catch can handle
        // it instead of the process dying on a stack overflow.
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(recursion_depth_err(line, MAX_CALL_DEPTH));
        }
        // A function body is its own scope: every binding it makes -- the
        // parameters and any locals it declares -- is written into the shared
        // `env`, and the frame opened here puts `env` back on the way out.
        // Without that, a local stayed bound after the call (it leaked into
        // the globals), and a recursive call clobbered its caller's locals,
        // because two frames shared one slot for the same name. The frame
        // also undoes any global the body shadowed or overwrote -- the same
        // thing the whole-environment snapshot used to do, without copying
        // the environment on every call (see `Env`).
        self.env.push_frame();
        // A function body is its own loop context: a `break` inside it belongs
        // to a loop written inside it, never to the caller's enclosing loop.
        let outer_loop_depth = self.loop_depth;
        self.loop_depth = 0;
        // Bind the parameters into the frame. They are dropped with it when
        // the frame is popped below, so no per-parameter save/restore is
        // needed.
        let mut supplied = arg_values.drain(..);
        for (i, p) in params.iter().enumerate() {
            match supplied.next() {
                Some(v) => self.env.bind_param(p, v),
                // A parameter the call left off: evaluate its default now,
                // in the new frame, so it sees the parameters before it
                // (`fn f(a, b = a + 1)`). The arity check has already made
                // sure every missing parameter has one.
                None => match defaults.get(i).and_then(|d| d.as_ref()) {
                    Some(default) => match self.eval(default, line, None) {
                        Ok(v) => self.env.bind_param(p, v),
                        Err(e) => {
                            self.env.pop_frame();
                            self.loop_depth = outer_loop_depth;
                            return Err(e);
                        }
                    },
                    None => {
                        self.env.pop_frame();
                        self.loop_depth = outer_loop_depth;
                        return Err(format!(
                            "E033 လိုင်း {} တွင် \"{}\" အလုပ်သည် အချက် {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
                            line,
                            "?",
                            params.len(),
                            i
                        ));
                    }
                },
            }
        }
        // The drain still borrows the buffer (its `Drop` impl runs), so end
        // the borrow before the buffer is handed back below.
        drop(supplied);
        let mut return_value: Option<Value> = None;
        let mut failure: Option<String> = None;
        self.call_depth += 1;
        for (i, s) in body.iter().enumerate() {
            if self.return_signal.is_some() {
                break;
            }
            if i + 1 == body.len() {
                match s {
                    // A body that ends in an explicit `return` comes straight
                    // here: the value is evaluated and handed back without
                    // routing through `exec` -- which would only set
                    // `return_signal` so the code after the loop can take it
                    // apart again. This is every function whose last line is
                    // `return <expr>;`, so the saving is per call.
                    Stmt::EngReturn { value, line: sline } => {
                        match value {
                            Some(e) => match self.eval(e, *sline, None) {
                                Ok(v) => return_value = Some(v),
                                Err(e_fail) => failure = Some(e_fail),
                            },
                            None => {}
                        }
                        continue;
                    }
                    Stmt::ExprStmt { value, line: sline } => match self.eval(value, *sline, None) {
                        Ok(v) => {
                            return_value = Some(v);
                            continue;
                        }
                        Err(e) => {
                            failure = Some(e);
                            break;
                        }
                    },
                    // A function ending in "<var> သည် <expr> ဖြစ်၏။" -- the
                    // idiomatic "ရလဒ်သည် ... ဖြစ်၏။" pattern -- also counts
                    // as an implicit return: the variable still gets
                    // assigned as normal, and its value is also returned.
                    Stmt::VarDecl {
                        name: var_name,
                        value,
                        line: sline,
                    } => match self.eval(value, *sline, None) {
                        Ok(v) => {
                            self.env.insert(var_name, v.clone());
                            return_value = Some(v);
                            continue;
                        }
                        Err(e) => {
                            failure = Some(e);
                            break;
                        }
                    },
                    _ => {}
                }
            }
            if let Err(e) = self.exec(s) {
                failure = Some(e);
                break;
            }
        }
        self.call_depth -= 1;
        self.loop_depth = outer_loop_depth;
        // An explicit `return` overrides whatever the last statement yielded,
        // and a `break` or `continue` that couldn't find a loop in here must
        // not leak out to the caller's.
        self.break_signal = None;
        self.continue_signal = false;
        if let Some(signal) = self.return_signal.take() {
            return_value = signal;
        }
        // Drop the frame: the parameter and local bindings, and every global
        // the body shadowed or overwrote, are all back the way they were.
        self.env.pop_frame();
        // Hand the emptied argument buffer back for the next call to reuse.
        // Bounded, so a recursion that never returns cannot retain buffers
        // without limit.
        if self.arg_bufs.len() < 8 {
            self.arg_bufs.push(arg_values);
        }
        if let Some(e) = failure {
            // The body knows the file it was written in; pointing the error
            // there keeps a library function's error off the entry file's
            // line with the same number.
            return Err(crate::diagnostics::render::with_snippet(&e, source));
        }
        Ok(return_value)
    }

    /// Instantiate an object: evaluate the constructor arguments, bind them
    /// to the class's (first-defined) method's parameters, run that method's
    /// body with a fresh field accumulator active, and return the resulting
    /// Value::Object.
    fn construct_object(
        &mut self,
        class_name: &str,
        arg_exprs: &[Expr],
        line: usize,
    ) -> Result<Value, String> {
        let info = match self.classes.get(class_name) {
            Some(c) => c.clone(),
            None => {
                return Err(format!(
                    "E032 လိုင်း {} တွင် \"{}\" ဆိုသော ပုံသေကို ရှာမတွေ့ပါ။",
                    line, class_name
                ));
            }
        };
        // The constructor's parameters come from the class header's
        // `(params)` list when it has one; otherwise the first method (the
        // constructor) supplies them from its own parameter list. Either
        // way the first method defined in the class is the constructor.
        let params: Vec<String> = match &info.ctor_params {
            Some(header_params) => header_params.clone(),
            None => info.methods[0].1.clone(),
        };
        let body = info.methods[0].2.clone();

        if arg_exprs.len() != params.len() {
            return Err(format!(
                "E034 လိုင်း {} တွင် \"{}\" ပုံသေ၏ တည်ဆောက်သူသည် အချက် {} ခု လိုအပ်ပါသည်၊ {} ခု ပေးထားပါသည်။",
                line,
                class_name,
                params.len(),
                arg_exprs.len()
            ));
        }

        let mut arg_values = Vec::with_capacity(arg_exprs.len());
        for e in arg_exprs {
            arg_values.push(self.eval(e, line, None)?);
        }
        // Constructor parameters shadow globals only for the duration of the
        // construction, same as function parameters.
        // Only parameters that shadow an existing variable need saving; the
        // rest are removed again on the way out, which `remove` can do with a
        // borrowed name -- so the usual call reuses the parameter name instead
        // of allocating a second copy of it per argument. `remove` both clears
        // the slot and hands back what was there, so a parameter that shadows
        // a global costs one lookup and no clone, and one that shadows nothing
        // adds no entry at all: the usual call allocates nothing here. A
        // duplicated parameter name is still saved once, on the first
        // occurrence.
        let mut saved: Vec<(usize, Value)> = Vec::new();
        for (i, (p, v)) in params.iter().zip(arg_values.into_iter()).enumerate() {
            if saved.iter().any(|(saved_idx, _)| params[*saved_idx] == *p) {
                // A duplicated parameter name: the first occurrence already
                // saved whatever it shadowed, so only overwrite its binding.
                self.env.insert(p, v);
                continue;
            }
            // One probe per parameter: an existing binding is captured and
            // replaced in place, and a new one takes a vacant slot, so the
            // name is hashed once.
            if let Some(old) = self.env.insert_returning(p, v) {
                saved.push((i, old));
            }
        }

        self.self_stack.push(Vec::new());
        // The constructor body counts as a function body, so a `return`
        // inside a method doesn't escape to the top level (E108), and a
        // `break` in it can't reach a caller's loop.
        self.call_depth += 1;
        let outer_signal = self.return_signal.take();
        let outer_loop_depth = self.loop_depth;
        self.loop_depth = 0;
        let run_result = (|| -> Result<(), String> {
            for s in &body {
                if self.return_signal.is_some() {
                    break;
                }
                self.exec(s)?;
            }
            Ok(())
        })();
        // A method-level `return` only ends construction: the object itself
        // is still the result, and any outer pending return is preserved.
        self.return_signal = outer_signal;
        self.loop_depth = outer_loop_depth;
        self.break_signal = None;
        self.call_depth -= 1;
        // Drop every parameter binding, then put back the ones that had
        // shadowed a variable; removing is a borrowed-name lookup, so the
        // common case restores without allocating.
        for p in params.iter() {
            self.env.remove(p.as_str());
        }
        for (i, old) in saved {
            self.env.insert(&params[i], old);
        }
        let fields = self.self_stack.pop().unwrap_or_default();
        run_result.map_err(|e| crate::diagnostics::render::with_snippet(&e, &info.source))?;

        Ok(Value::Object(Rc::new(ObjectValue {
            class: class_name.to_string(),
            fields,
        })))
    }

    /// Run a condition-tested loop body -- the `while (<cond>) { ... }`
    /// spelling, and (through `Stmt::EngFor`) the C-style eng `for` loop,
    /// which only differs in `step` (run after a completed or `continue`d
    /// iteration, exactly as in C) and in the label its iteration-cap warning
    /// names.
    fn exec_condition_loop(
        &mut self,
        cond: &CondChain,
        negate: bool,
        body: &[Stmt],
        step: Option<&Stmt>,
        line: usize,
        label: &str,
    ) -> Result<(), String> {
        // A condition-tested loop that keeps going past this many iterations
        // is usually an endless one whose loop variable is never advanced.
        // That is reported as E046, but as a *warning*: the loop is not
        // stopped, so a loop that legitimately runs ten million times (or
        // more) still walks away with its result instead of the program dying
        // on it. The warning is printed once per entry into the loop -- not on
        // every iteration past the cap -- so a long-running loop doesn't flood
        // the terminal. A genuinely endless loop now spins until it is killed
        // (Ctrl+C) rather than ending itself with E046.
        const MAX_ITERS: u64 = 5_000_000;
        // `loop_depth` gates `break`: a `break` in here must find this loop,
        // and must be consumed on the way out (so an outer loop keeps
        // running).
        self.loop_depth += 1;
        let result = (|| -> Result<(), String> {
            let mut iterations: u64 = 0;
            let mut warned = false;
            loop {
                let c = self.eval_cond_chain(cond)?;
                let should_run = if negate { !c } else { c };
                if !should_run {
                    break;
                }
                iterations += 1;
                if !warned && iterations > MAX_ITERS {
                    warned = true;
                    self.warn(&format!(
                        "E046 လိုင်း {} ၏ {} သည် ကြိမ်ရေ အလွန်များနေပါသည် (ကွင်း ထဲက ကိန်းရှင်ကို update မလုပ်ထားလို့ အဆုံးမရှိ ပတ်နေခြင်း ဖြစ်နိုင်ပါသည်)။",
                        line, label
                    ));
                }
                if matches!(self.run_loop_body(body)?, LoopFlow::Break(_))
                    || self.return_signal.is_some()
                {
                    break;
                }
                // A `continue` still runs the `for` loop's step, so the
                // loop advances exactly as a completed iteration would.
                if let Some(step) = step {
                    self.exec(step)?;
                }
            }
            Ok(())
        })();
        self.loop_depth -= 1;
        result
    }

    /// Call a named callee as a statement (`name(args);`): a user-defined
    /// function wins, then an eng builtin. Returns the callee's value when it
    /// produced one (statement callers may discard it).
    fn call_named(
        &mut self,
        name: &str,
        args: &[Expr],
        line: usize,
    ) -> Result<Option<Value>, String> {
        if self.functions.contains_key(name) {
            return self.call_function(name, args, line);
        }
        if is_eng_builtin(name) {
            return Ok(Some(self.call_builtin(name, args, line)?));
        }
        if let Some(Value::Callable(kind)) = self.env.get(name).cloned() {
            return self.invoke_callable(&kind, args, line).map(Some);
        }
        Err(eng_unknown_fn_err(line, name))
    }

    /// Invoke a first-class library function bound as a value (see
    /// `Value::Callable`). Produced no value like any other library call --
    /// e.g. `အချိန်`'s `စောင့်` -- is the E117 error.
    fn invoke_callable(
        &mut self,
        kind: &Callable,
        args: &[Expr],
        line: usize,
    ) -> Result<Value, String> {
        match kind {
            Callable::Library { lib, fn_name } => self
                .eval_lib_call(lib, fn_name, args, line)?
                .ok_or_else(|| eng_lib_no_value_err(lib, fn_name, line)),
            Callable::User(name) => {
                let function = self.lookup_function(name, args.len(), line)?;
                self.invoke_looked_up(name, &function, args, line)?
                    .ok_or_else(|| eng_no_return_err(name, line))
            }
            // A lambda takes the same argument list a named function does,
            // evaluated in source order before its body runs.
            Callable::Lambda { def, line: l } => {
                let mut values = Vec::with_capacity(args.len());
                for e in args {
                    values.push(self.eval(e, *l, None)?);
                }
                let label = kind.label();
                self.check_arity(&label, def, values.len(), line)?;
                self.invoke_function(def, values, line)?
                    .ok_or_else(|| eng_no_return_err(&label, line))
            }
            // A compiled lambda belongs to the bytecode VM's own function
            // table, which the interpreter does not have: reaching one here
            // would mean a VM value leaked into an interpreting run.
            Callable::Compiled { .. } => Err(format!(
                "E170 လိုင်း {} တွင် bytecode lambda ကို interpreter ဖြင့် ခေါ်၍မရပါ။",
                line
            )),
        }
    }

    /// Run one eng builtin: `len`, `abs`, `min`, `max`, `sqrt`, `floor`,
    /// `ceil`, `round`, `upper`, `lower`, `trim`, `contains`. Builtins are
    /// core eng syntax -- no `နည်းပညာများ ... ကို သုံးမည်။` needed -- and
    /// work both as statements (`len(xs);`) and inside expressions
    /// (`n :int = len(xs);`).
    fn call_builtin(
        &mut self,
        name: &str,
        arg_exprs: &[Expr],
        line: usize,
    ) -> Result<Value, String> {
        // The mutating list builtins write through their first argument,
        // which has to be a variable: a value is a copy, so `push(xs, 4)` can
        // only mean "append to the list `xs` holds". The higher-order ones
        // resolve their callback from the expression (a name, a library
        // reference or a lambda) rather than from an evaluated value, so both
        // groups are handled before the eager argument walk below.
        if is_mutating_builtin(name) {
            return self.call_mutating_builtin(name, arg_exprs, line);
        }
        if name == "reverse" {
            return self.call_reverse(arg_exprs, line);
        }
        if matches!(name, "map" | "filter" | "reduce") {
            return self.call_higher_order(name, arg_exprs, line);
        }

        let mut args: Vec<Value> = Vec::with_capacity(arg_exprs.len());
        for e in arg_exprs {
            args.push(self.eval(e, line, None)?);
        }
        Self::builtin_value_result(name, &args, line)
    }

    /// Run a pure builtin on already-evaluated arguments.
    ///
    /// Split out of `call_builtin` so the bytecode VM can run the same code on
    /// the values it popped: one implementation means `len`, `sqrt` and the
    /// rest cannot drift between the two backends, including their `E111` and
    /// wrong-argument messages.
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
    /// Run one of the builtins that change the list their first argument
    /// names: `push`, `append`, `pop`, `insert`, `remove`, `sort`, `reverse`.
    /// The first argument must be a variable (`push(xs, 4);`), because a
    /// collection has no identity of its own -- the interpreter stores the
    /// updated list back through that name.
    ///
    /// The return value is the useful one: the new length for `push`/`insert`,
    /// the removed element for `pop`/`remove`, and the list itself for
    /// `sort`/`reverse` (so `ys = sort(xs);` works too).
    fn call_mutating_builtin(
        &mut self,
        name: &str,
        arg_exprs: &[Expr],
        line: usize,
    ) -> Result<Value, String> {
        let var = match arg_exprs.first() {
            Some(Expr::Ident(name)) => name.clone(),
            _ => {
                return Err(eng_builtin_err(
                    line,
                    name,
                    "ပထမ အချက်သည် စာရင်း ကိန်းရှင် ဖြစ်ရပါမည်၊ ဥပမာ — push(xs, 4)",
                ))
            }
        };
        if self.is_pinned(&var) {
            return Err(eng_const_reassign_err(&var, line));
        }
        let current = match self.env.get(&var).cloned() {
            Some(value) => value,
            None => {
                return Err(format!(
                    "E030 လိုင်း {} တွင် \"{}\" ဆိုသော ကိန်းရှင်ကို ရှာမတွေ့ပါ။",
                    line, var
                ))
            }
        };
        let mut items = match current {
            Value::List(items) => items,
            other => {
                return Err(eng_builtin_err(
                    line,
                    name,
                    &format!("စာရင်း လိုအပ်ပါသည်၊ {} ရပါသည်", type_name_mm(&other)),
                ))
            }
        };
        let mut extra = Vec::with_capacity(arg_exprs.len().saturating_sub(1));
        for e in &arg_exprs[1..] {
            extra.push(self.eval(e, line, None)?);
        }

        let result = match name {
            "push" | "append" => {
                if extra.len() != 1 {
                    return Err(eng_builtin_err(
                        line,
                        name,
                        &format!("စာရင်း နှင့် တန်ဖိုး တစ်ခု လိုအပ်ပါသည်၊ တန်ဖိုး {} ခု ရပါသည်", extra.len()),
                    ));
                }
                items.push(extra.pop().unwrap());
                Value::Int(items.len() as i64)
            }
            "pop" => {
                if !extra.is_empty() {
                    return Err(eng_builtin_err(
                        line,
                        name,
                        "စာရင်း တစ်ခုသာ လိုအပ်ပြီး အခြားအချက် မလိုပါ",
                    ));
                }
                match items.pop() {
                    Some(v) => v,
                    None => return Err(eng_builtin_err(line, name, "စာရင်းအလွတ်မှ ဖယ်၍မရပါ")),
                }
            }
            "insert" => {
                if extra.len() != 2 {
                    return Err(eng_builtin_err(
                        line,
                        name,
                        &format!(
                            "စာရင်း၊ အညွှန်း နှင့် တန်ဖိုး တစ်ခု လိုအပ်ပါသည်၊ စာရင်းနောက်တွင် အချက် {} ခု ရပါသည်",
                            extra.len()
                        ),
                    ));
                }
                let value = extra.pop().unwrap();
                let at = index_as_int(&extra[0], line)?;
                if at < 0 || at as usize > items.len() {
                    return Err(format!(
                        "E049 လိုင်း {} တွင် အညွှန်း {} သည် အကွာအဝေးပြင်ပတွင် ရှိနေပါသည်။",
                        line, at
                    ));
                }
                items.insert(at as usize, value);
                Value::Int(items.len() as i64)
            }
            "remove" => {
                if extra.len() != 1 {
                    return Err(eng_builtin_err(
                        line,
                        name,
                        &format!("စာရင်း နှင့် အညွှန်း တစ်ခု လိုအပ်ပါသည်၊ အညွှန်း {} ခု ရပါသည်", extra.len()),
                    ));
                }
                let at = index_as_int(&extra[0], line)?;
                let slot = seq_slot(items.len(), at, line)?;
                items.remove(slot)
            }
            "sort" => {
                if !extra.is_empty() {
                    return Err(eng_builtin_err(
                        line,
                        name,
                        "စာရင်း တစ်ခုသာ လိုအပ်ပြီး အခြားအချက် မလိုပါ",
                    ));
                }
                sort_items(&mut items, line, name)?;
                Value::List(items.clone())
            }
            _ => unreachable!("is_mutating_builtin တွင် ဤအမည်များသာ ပါဝင်ပါသည်"),
        };
        self.store(&var, Value::List(items));
        Ok(result)
    }

    /// `reverse(x)`: a list variable is reversed in place (and returned, so
    /// `ys = reverse(xs);` works); anything else is reversed as a value. Text
    /// reverses by character, so a Myanmar syllable keeps its marks in order
    /// (`မာ` becomes `မာ`, not `ာမ`).
    fn call_reverse(&mut self, arg_exprs: &[Expr], line: usize) -> Result<Value, String> {
        if arg_exprs.len() != 1 {
            return Err(eng_builtin_err(
                line,
                "reverse",
                &format!("စာရင်း သို့မဟုတ် စာသား တစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်", arg_exprs.len()),
            ));
        }
        // A list variable is reversed in place, like `sort`.
        if let Expr::Ident(var) = &arg_exprs[0] {
            if let Some(Value::List(items)) = self.env.get(var).cloned() {
                if self.is_pinned(var) {
                    return Err(eng_const_reassign_err(var, line));
                }
                let mut items = items;
                items.reverse();
                self.store(var, Value::List(items.clone()));
                return Ok(Value::List(items));
            }
        }
        match self.eval(&arg_exprs[0], line, None)? {
            Value::Str(s) => Ok(Value::Str(crate::text::reverse(&s))),
            Value::List(mut items) => {
                items.reverse();
                Ok(Value::List(items))
            }
            Value::Tuple(mut items) => {
                items.reverse();
                Ok(Value::Tuple(items))
            }
            other => Err(eng_builtin_err(
                line,
                "reverse",
                &format!("စာရင်း သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", type_name_mm(&other)),
            )),
        }
    }

    /// `map(xs, fn)`, `filter(xs, fn)` and `reduce(xs, fn, start)` -- the
    /// higher-order builtins. The callback is a *name* (`double`), so the
    /// argument is resolved here rather than by the usual eager walk.
    fn call_higher_order(
        &mut self,
        name: &str,
        arg_exprs: &[Expr],
        line: usize,
    ) -> Result<Value, String> {
        let want = if name == "reduce" { 3 } else { 2 };
        if arg_exprs.len() != want {
            return Err(eng_builtin_err(
                line,
                name,
                &format!("အချက် {want} ခု လိုအပ်ပါသည်၊ {} ရပါသည်", arg_exprs.len()),
            ));
        }
        let collection = self.eval(&arg_exprs[0], line, None)?;
        let items: Vec<Value> = match &collection {
            Value::List(items) | Value::Tuple(items) => items.clone(),
            Value::Set(items) => items.iter().map(|k| k.value().clone()).collect(),
            // A dict maps over its keys, exactly as a `for` loop does.
            Value::Dict(pairs) => pairs.keys().map(|k| k.value().clone()).collect(),
            Value::Str(s) => crate::text::clusters(s)
                .into_iter()
                .map(|c| Value::Str(c.to_string()))
                .collect(),
            other => {
                return Err(eng_builtin_err(
                    line,
                    name,
                    &format!("စုစည်းမှု သို့မဟုတ် စာသား လိုအပ်ပါသည်၊ {} ရပါသည်", type_name_mm(other)),
                ))
            }
        };
        // Arguments are evaluated left to right: the collection, then the
        // callback, then `reduce`'s starting value.
        let callback = self.eval_callback(&arg_exprs[1], line, name)?;
        let initial = if name == "reduce" {
            Some(self.eval(&arg_exprs[2], line, None)?)
        } else {
            None
        };

        match name {
            "map" => {
                let mut out = Vec::with_capacity(items.len());
                for item in items {
                    out.push(self.call_callback(&callback, vec![item], line)?);
                }
                Ok(Value::List(out))
            }
            "filter" => {
                let mut out = Vec::new();
                for item in items {
                    let keep = self.call_callback(&callback, vec![item.clone()], line)?;
                    match keep {
                        Value::Bool(true) => out.push(item),
                        Value::Bool(false) => {}
                        other => {
                            return Err(eng_builtin_err(
                                line,
                                name,
                                &format!(
                                    "True သို့မဟုတ် False ပြန်ပေးသော ပြန်ခေါ် အလုပ် လိုအပ်ပါသည်၊ {} ရပါသည်",
                                    type_name_mm(&other)
                                ),
                            ))
                        }
                    }
                }
                Ok(Value::List(out))
            }
            _ => {
                let mut acc = initial.expect("reduce သည် ၎င်း၏ စတင်တန်ဖိုးကို အမြဲ တွက်ချက်ပါသည်");
                for item in items {
                    acc = self.call_callback(&callback, vec![acc, item], line)?;
                }
                Ok(acc)
            }
        }
    }

    /// Resolve a callback argument: a bare function name (`double`), a library
    /// function reference (`Tools.add`), a lambda (`fn(x) { x * 2 }`), or a
    /// value already bound to a callable.
    fn eval_callback(
        &mut self,
        expr: &Expr,
        line: usize,
        builtin: &str,
    ) -> Result<Callable, String> {
        if let Expr::Ident(name) = expr {
            if self.env.get(name.as_str()).is_none() && self.functions.contains_key(name.as_str()) {
                return Ok(Callable::User(name.to_string()));
            }
        }
        match self.eval(expr, line, None)? {
            Value::Callable(kind) => Ok((*kind).clone()),
            other => Err(eng_builtin_err(
                line,
                builtin,
                &format!(
                    "ပြန်ခေါ် အလုပ်အဖြစ် အလုပ် တစ်ခု လိုအပ်ပါသည်၊ {} ရပါသည်",
                    type_name_mm(&other)
                ),
            )),
        }
    }

    /// Call a callback with already-evaluated arguments. A library function
    /// (`map(xs, Tools.add)`) is called through its usual dispatch, which
    /// takes expressions, so its values are bound to hidden names in a fresh
    /// frame and passed as those -- the same call, with the arguments the
    /// callback was handed.
    fn call_callback(
        &mut self,
        kind: &Callable,
        args: Vec<Value>,
        line: usize,
    ) -> Result<Value, String> {
        match kind {
            Callable::User(name) => {
                let function = self.find_function(name, line)?;
                self.check_arity(name, &function, args.len(), line)?;
                self.invoke_function(&function, args, line)?
                    .ok_or_else(|| eng_no_return_err(name, line))
            }
            Callable::Lambda { def, .. } => {
                let label = kind.label();
                self.check_arity(&label, def, args.len(), line)?;
                self.invoke_function(def, args, line)?
                    .ok_or_else(|| eng_no_return_err(&label, line))
            }
            Callable::Compiled { .. } => Err(format!(
                "E170 လိုင်း {} တွင် bytecode lambda ကို interpreter ဖြင့် ခေါ်၍မရပါ။",
                line
            )),
            Callable::Library { lib, fn_name } => {
                // Names the lexer can never produce, so they cannot collide
                // with a program variable; the frame drops them again even if
                // the call fails or the library function recurses.
                self.env.push_frame();
                let mut exprs = Vec::with_capacity(args.len());
                for (i, value) in args.into_iter().enumerate() {
                    let name = format!("\u{0}callback:{fn_name}:{i}");
                    self.env.insert(&name, value);
                    exprs.push(Expr::Ident(Sym::new(name)));
                }
                let result = self.eval_lib_call(lib, fn_name, &exprs, line);
                self.env.pop_frame();
                result?.ok_or_else(|| eng_lib_no_value_err(lib, fn_name, line))
            }
        }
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
fn eng_type_expectation(type_name: &str) -> &'static str {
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

/// The eng library's built-in helpers. They're core syntax, so they work
/// without importing anything.
pub(crate) fn is_eng_builtin(name: &str) -> bool {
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
        Expr::StrLit(_)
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

/// The `{အတု <field>}` half of interpolation, shared by both backends: reads a
/// field off the object currently under construction. `fields` is `None` when
/// there is no constructor running, which is `E060`.
pub(crate) fn self_field_lookup(
    fields: Option<&[(String, Value)]>,
    field_name: &str,
    whole: &str,
    line: usize,
) -> Result<Value, String> {
    let fields = fields.ok_or_else(|| {
        format!(
            "E060 လိုင်း {} တွင် \"{{{}}}\" ကို ပုံသေ လုပ်ဆောင်ချက် အတွင်းမှာသာ သုံးနိုင်ပါသည်။",
            line, whole
        )
    })?;
    fields
        .iter()
        .find(|(k, _)| k == field_name)
        .map(|(_, v)| v.clone())
        .ok_or_else(|| {
            format!(
                "E059 လိုင်း {} တွင် စာသား ထဲက \"{{{}}}\" ၌ \"{}\" ဆိုသော အကွက်ကို ရှာမတွေ့ပါ။",
                line, whole, field_name
            )
        })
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
            let field_name = trimmed.strip_prefix(crate::interp::SELF_PREFIX);
            if let Some(field_name) = field_name {
                let field_name = field_name.trim();
                if field_name.is_empty() {
                    return Err(format!(
                        "E059 လိုင်း {} တွင် စာသား ထည့်သွင်းရေးသားမှု \"{{{}}}\" ထဲမှာ အကွက် အမည် လိုအပ်ပါသည်။",
                        line, trimmed
                    ));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Lex, parse and run `src` with its output captured, the way `akk` runs
    /// a program (minus the file and the transcript file).
    fn run(src: &str) -> (Result<(), String>, String, Interpreter) {
        let tokens = crate::frontend::lexer::lex(src).expect("the test program should lex");
        let stmts = crate::frontend::parser::parse(&tokens).expect("the test program should parse");
        let mut interp = Interpreter::new(PathBuf::from("libraries"));
        interp.capture_output();
        interp.silence_output();
        interp.suppress_warnings();
        let result = interp.run(&stmts);
        let output = interp.take_output().unwrap_or_default();
        (result, output, interp)
    }

    #[test]
    fn appending_to_a_string_matches_string_addition() {
        let (result, output, _) = run("s :str = \"မြန်မာ\";\n\
             s = s + \"ပါ\";\n\
             s += \"!\";\n\
             print(s);\n\
             print(len(s));\n\
             x :str = \"ab\";\n\
             x = x + x;\n\
             print(x);\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "မြန်မာပါ!\n5\nabab\n");
    }

    #[test]
    fn appending_inside_a_function_is_undone_with_its_frame() {
        let (result, output, _) = run("s :str = \"a\";\n\
             fn add_b() { s = s + \"b\"; return len(s); }\n\
             print(add_b());\n\
             print(s);\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "2\na\n");
    }

    #[test]
    fn a_failed_append_keeps_the_old_string() {
        let (result, _, interp) = run("s :str = \"a\";\ns = s + 1;\n");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("E040"));
        assert_eq!(display(interp.env.get("s").expect("s is still bound")), "a");
    }

    #[test]
    fn a_dict_keeps_the_first_position_of_a_repeated_key() {
        let (result, output, _) = run(
            "d မှာ { \"a\" သည် 1 ဖြစ်၏။ \"b\" သည် 2 ဖြစ်၏။ \"a\" သည် 3 ဖြစ်၏။ } ဖြစ်၏။\n\
             print(d);\n\
             print(keys(d));\n\
             print(values(d));\n\
             print(entries(d));\n",
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            output,
            "{\"a\": 3, \"b\": 2}\n[\"a\", \"b\"]\n[3, 2]\n[(\"a\", 3), (\"b\", 2)]\n"
        );
    }

    #[test]
    fn a_set_keeps_the_order_of_first_appearance() {
        let (result, output, _) = run("s မှာ {3, 1, 2, 1, 3} ဖြစ်၏။\n\
             print(s);\n\
             print(len(s));\n\
             for x in s { print(x); }\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "{3, 1, 2}\n3\n3\n1\n2\n");
    }

    #[test]
    fn int_float_and_text_keys_stay_distinct() {
        let (result, output, _) = run(
            "d မှာ { 1 သည် \"i\" ဖြစ်၏။ 1.0 သည် \"f\" ဖြစ်၏။ \"1\" သည် \"s\" ဖြစ်၏။ } ဖြစ်၏။\n\
             print(len(d));\n\
             print(d[1]);\n\
             print(d[1.0]);\n\
             print(d[\"1\"]);\n\
             print(keys(d));\n",
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "3\ni\nf\ns\n[1, 1.0, \"1\"]\n");
    }

    #[test]
    fn a_collection_can_still_be_a_key() {
        let (result, output, _) = run("k မှာ [1, 2] ဖြစ်၏။\n\
             t မှာ (1, 2) ဖြစ်၏။\n\
             d မှာ { k သည် \"lk\" ဖြစ်၏။ t သည် \"tk\" ဖြစ်၏။ } ဖြစ်၏။\n\
             print(d[k]);\n\
             print(d[t]);\n\
             print(len(d));\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "lk\ntk\n2\n");
    }

    #[test]
    fn a_missing_dict_key_is_still_e053() {
        let (result, _, _) = run("d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nprint(d[\"zz\"]);\n");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("E053"));
    }

    #[test]
    fn writing_a_new_key_appends_and_an_old_key_stays_put() {
        let (result, output, _) = run("d မှာ { \"a\" သည် 1 ဖြစ်၏။ \"b\" သည် 2 ဖြစ်၏။ } ဖြစ်၏။\n\
             d[\"a\"] = 9;\n\
             d[\"c\"] = 4;\n\
             print(d);\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "{\"a\": 9, \"b\": 2, \"c\": 4}\n");
    }

    #[test]
    fn dict_equality_still_reads_the_printed_order() {
        let (result, output, _) = run("a မှာ { \"x\" သည် 1 ဖြစ်၏။ \"y\" သည် 2 ဖြစ်၏။ } ဖြစ်၏။\n\
             b မှာ { \"y\" သည် 2 ဖြစ်၏။ \"x\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\n\
             c မှာ { \"x\" သည် 1 ဖြစ်၏။ \"y\" သည် 2 ဖြစ်၏။ } ဖြစ်၏။\n\
             print(a == b);\n\
             print(a == c);\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "False\nTrue\n");
    }

    // --- Step 6: the scoping rules the slot table must keep ---------------

    #[test]
    fn a_parameter_shadows_a_global_and_the_global_comes_back() {
        let (result, output, _) = run(r#"x :int = 10;
fn f(x) { x = x + 1; return x; }
print(f(1));
print(x);
"#);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "2\n10\n");
    }

    #[test]
    fn a_global_written_inside_a_function_is_undone_by_the_call() {
        let (result, output, _) = run(r#"g :int = 0;
fn bump() { g = g + 1; return g; }
print(bump());
print(bump());
print(g);
"#);
        assert!(result.is_ok(), "{result:?}");
        // Each call writes `g` inside its own frame, and the frame pop undoes
        // the write before the next call: `bump()` therefore returns 1 twice,
        // and `g` is back to 0 afterwards.
        assert_eq!(output, "1\n1\n0\n");
    }

    #[test]
    fn a_local_does_not_leak_out_of_its_function() {
        let (result, output, _) = run(r#"fn f() { y :int = 5; return y; }
print(f());
print(y);
"#);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("E030"));
        assert_eq!(output, "5\n");
    }

    #[test]
    fn the_loop_variable_is_the_last_item_and_stays_bound() {
        let (result, output, _) =
            run("i :int = 99;\nxs မှာ [1, 2] ဖြစ်၏။\nfor i in xs { print(i); }\nprint(i);\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "1\n2\n2\n");
    }

    #[test]
    fn recursion_sees_each_frames_own_parameters() {
        let (result, output, _) = run(
            r#"fn fact(n) { if (n < 2) { return 1; } return n * fact(n - 1); }
fn sum_to(n) { total :int = 0; j :int = 0; while (j < n) { j += 1; total = total + j; } return total; }
print(fact(5));
print(sum_to(4));
"#,
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "120\n10\n");
    }

    #[test]
    fn a_lambda_reads_the_scope_it_is_called_from() {
        let (result, output, _) = run(r#"g :int = 100;
fn make() { return fn(x) { x + g; }; }
h သည် make() ဖြစ်၏။
print(h(1));
print(h(2));
"#);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "101\n102\n");
    }

    #[test]
    fn a_lambda_cannot_see_a_finished_functions_local() {
        let (result, _, _) = run(r#"fn make() { base :int = 7; return fn(x) { x + base; }; }
h သည် make() ဖြစ်၏။
print(h(1));
"#);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("E030"));
    }

    #[test]
    fn an_error_inside_a_call_still_restores_the_environment() {
        let (result, _, interp) = run(r#"g :int = 1;
fn boom() { g = 5; return 1 / 0; }
boom();
"#);
        assert!(result.is_err());
        assert_eq!(display(interp.env.get("g").expect("g is still bound")), "1");
    }

    #[test]
    fn pin_still_refuses_a_reassignment() {
        let (result, _, _) = run("pin p :int = 1;\np = 2;\n");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("E104"));
    }

    #[test]
    fn a_default_parameter_sees_the_one_before_it() {
        let (result, output, _) = run("fn f(a, b = a + 1) { return a + b; }\nprint(f(1));\n");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(output, "3\n");
    }
}
