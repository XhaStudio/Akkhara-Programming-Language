//! The compile-time route table: step 3 of the native plan (`Step.md`).
//!
//! When interpreted, `server.get(path, handler)` and its four siblings store a
//! route in the interpreter's table, and `serve` asks that table which handler
//! answers a request. A compiled program has no interpreter to ask, so the
//! table has to exist before the program runs: this module reads every
//! registration out of the MIR, checks it with the interpreter's own rules and
//! sentences (a method in capitals, a path beginning with `/`, a handler the
//! program defines, no two placeholders with one name, no two routes that would
//! answer the same request), and hands the collected routes to the backend.
//! Step 4's dispatch reads the same table; until then a program that registers
//! routes compiles to no extra machine code, because the table only matters to
//! `serve`, which is still refused with `E177`.
//!
//! Two things are refused rather than guessed:
//!
//! * a registration whose method, path or handler is computed at run time --
//!   the table is built before the program runs, so it can only hold what is
//!   written where the route is registered (`E177`);
//! * a duplicate route or a malformed one -- the interpreter's `E130`
//!   sentence, with the line the registration was written on. The interpreter
//!   raises it when that registration *executes*; a build raises it whenever the
//!   statement exists, which is stricter, never different in what a running
//!   program answers.

use std::collections::HashSet;

use crate::ir::mir::{Const, MirInst, MirProgram, Operand};

/// One piece of a route path: text that must match a segment exactly, or a
/// `:name` placeholder that matches any one segment and hands it to the
/// handler (the interpreter's `PathPart`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    Lit(String),
    Param(String),
}

/// One registered route, in the order the program registers it.
#[derive(Debug, Clone)]
pub(crate) struct Route {
    pub(crate) method: String,
    pub(crate) path: String,
    /// The path with every placeholder written as `:` -- the route's identity
    /// for the duplicate check, so `/users/:id` and `/users/:name` are one
    /// route while `/users/me` is another.
    pub(crate) shape: String,
    pub(crate) handler: String,
    pub(crate) line: usize,
}

/// The table as it goes into the image's data: one word of count, then for each
/// route the addresses of its method, path, shape and handler descriptors and
/// its line. Step 4's matcher walks it.
pub(crate) fn emit_table(data: &mut crate::backend::x86_64::Data, routes: &[Route]) -> u32 {
    let mut words: Vec<u64> = Vec::with_capacity(1 + routes.len() * 5);
    let mut pointers: Vec<(usize, u32)> = Vec::new();
    words.push(routes.len() as u64);
    for route in routes {
        for text in [&route.method, &route.path, &route.shape, &route.handler] {
            pointers.push((words.len(), data.intern(text)));
            words.push(0);
        }
        words.push(route.line as u64);
    }
    let mut bytes = Vec::with_capacity(words.len() * 8);
    for word in &words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    let base = data.blob(&bytes);
    for (index, target) in pointers {
        data.add_pointer(base + index as u32 * 8, target);
    }
    base
}

/// The method a shorthand registration names, or `None` when `func` is not a
/// shorthand (`get`/`post`/`put`/`delete`/`patch` and their Myanmar spellings).
fn shorthand_method(func: &str) -> Option<&'static str> {
    match func {
        "get" | "ရယူ" => Some("GET"),
        "post" | "ပို့" => Some("POST"),
        "put" | "အစားထိုး" => Some("PUT"),
        "delete" | "ဖျက်" => Some("DELETE"),
        "patch" | "ပြင်ဆင်" => Some("PATCH"),
        _ => None,
    }
}

/// `route(METHOD, path, handler)` and `လမ်းကြောင်း`.
fn is_route(func: &str) -> bool {
    matches!(func, "route" | "လမ်းကြောင်း")
}

/// Split a route path into parts, the way the interpreter does: segments
/// separated by `/`, one starting with `:` names a parameter. The leading `/`
/// is checked by the caller; step 4's matcher splits the stored path again.
pub(crate) fn split_route_path(path: &str) -> Vec<Part> {
    path.split('/')
        .skip(1)
        .map(|segment| match segment.strip_prefix(':') {
            Some(name) => Part::Param(name.to_string()),
            None => Part::Lit(segment.to_string()),
        })
        .collect()
}

fn route_shape(parts: &[Part]) -> String {
    let mut shape = String::new();
    for part in parts {
        shape.push('/');
        if let Part::Lit(text) = part {
            shape.push_str(text);
        }
    }
    shape
}

/// The interpreter's `E130`: `server_route_err` in `crate::value`.
fn route_err(line: usize, message: &str) -> String {
    format!("E130 လိုင်း {} တွင် {}", line, message)
}

/// One text argument of a registration, or `None` when it is not written where
/// the registration is (a variable, a call, an interpolation).
fn literal<'a>(args: &'a [Operand], index: usize) -> Option<&'a str> {
    match args.get(index) {
        Some(Operand::Const(Const::Str(text))) => Some(text.as_str()),
        _ => None,
    }
}

/// Read every route the program registers, checked with the interpreter's
/// rules. An `E130` is the interpreter's own sentence, with its line; the
/// `E177` refusals are the shapes a table cannot hold.
pub(crate) fn collect(program: &MirProgram) -> Result<Vec<Route>, String> {
    let handlers: HashSet<&str> = program
        .functions
        .iter()
        .map(|function| function.name.as_str())
        .collect();
    let mut routes: Vec<Route> = Vec::new();
    for function in &program.functions {
        for block in &function.blocks {
            for instruction in &block.insts {
                let MirInst::LibCall {
                    lib,
                    func,
                    args,
                    line,
                    ..
                } = instruction
                else {
                    continue;
                };
                let Some(canonical) = crate::stdlib::resolve_library(lib, &program.libraries)
                else {
                    continue;
                };
                if canonical != "server" {
                    continue;
                }
                let (method, path_index, handler_index) = match shorthand_method(func) {
                    Some(method) => (method.to_string(), 0, 1),
                    // `route(METHOD, path, handler)`: the method is an argument
                    // of its own, and it has to be written here too.
                    None if is_route(func) => {
                        let Some(method) = literal(args, 0) else {
                            return Err(unsupported(
                                "a route whose method is computed at run time (the method, path and handler name have to be written where the route is registered)",
                            ));
                        };
                        (method.to_string(), 1, 2)
                    }
                    None => continue,
                };
                let (Some(path), Some(handler)) =
                    (literal(args, path_index), literal(args, handler_index))
                else {
                    return Err(unsupported(
                        "a route whose path or handler is computed at run time (the method, path and handler name have to be written where the route is registered)",
                    ));
                };
                register(&mut routes, &handlers, &method, path, handler, *line)?;
            }
        }
    }
    Ok(routes)
}

/// The interpreter's `add_server_route`, with every check and sentence it uses.
fn register(
    routes: &mut Vec<Route>,
    handlers: &HashSet<&str>,
    method: &str,
    path: &str,
    handler: &str,
    line: usize,
) -> Result<(), String> {
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(route_err(
            line,
            &format!(
                "\"{}\" သည် HTTP လုပ်ဆောင်ချက် မဟုတ်ပါ - \"GET\", \"POST\" စသည်ဖြင့် စာလုံးကြီးဖြင့် ရေးပါ။",
                method
            ),
        ));
    }
    if !path.starts_with('/') {
        return Err(route_err(
            line,
            &format!("လမ်းကြောင်း လမ်းကြောင်း \"{}\" သည် \"/\" ဖြင့် စရပါမည်။", path),
        ));
    }
    if !handlers.contains(handler) {
        return Err(route_err(
            line,
            &format!(
                "\"{}\" ဆိုသော ကိုင်တွယ်သူ အလုပ်ကို ရှာမတွေ့ပါ။ လမ်းကြောင်း မမှတ်ခင် အလုပ်ကို အရင်ရေးပါ။",
                handler
            ),
        ));
    }
    let parts = split_route_path(path);
    let mut names: Vec<&str> = Vec::new();
    for part in &parts {
        if let Part::Param(name) = part {
            if name.is_empty() {
                return Err(route_err(
                    line,
                    &format!(
                        "လမ်းကြောင်း လမ်းကြောင်း \"{}\" တွင် \":\" နောက်၌ အချက် အမည် လိုအပ်ပါသည်။",
                        path
                    ),
                ));
            }
            if names.contains(&name.as_str()) {
                return Err(route_err(
                    line,
                    &format!(
                        "လမ်းကြောင်း လမ်းကြောင်း \"{}\" တွင် \":{}\" ကို နှစ်ခါ ရေးထားပါသည်။",
                        path, name
                    ),
                ));
            }
            names.push(name.as_str());
        }
    }
    let shape = route_shape(&parts);
    if routes
        .iter()
        .any(|route| route.method == method && route.shape == shape)
    {
        return Err(route_err(
            line,
            &format!("{} {} လမ်းကြောင်းကို နှစ်ခါ မှတ်ထားပါသည် ({})။", method, path, shape),
        ));
    }
    routes.push(Route {
        method: method.to_string(),
        path: path.to_string(),
        shape,
        handler: handler.to_string(),
        line,
    });
    Ok(())
}

fn unsupported(what: &str) -> String {
    crate::shared::errors::native_unsupported(what)
}

#[cfg(test)]
mod table_check {
    use super::*;
    use crate::ir::mir::{BasicBlock, MirFn, MirProgram};

    /// A program whose functions are the ones named, each with one block of
    /// instructions.
    fn program(
        functions: Vec<(&str, Vec<MirInst>)>,
        libraries: &[(&str, Option<&str>)],
    ) -> MirProgram {
        MirProgram {
            functions: functions
                .into_iter()
                .map(|(name, insts)| MirFn {
                    name: name.to_string(),
                    params: Vec::new(),
                    required: 0,
                    captures: Vec::new(),
                    blocks: vec![BasicBlock {
                        id: 0,
                        insts,
                        term: None,
                    }],
                    temps: 0,
                    constructor: false,
                })
                .collect(),
            libraries: libraries
                .iter()
                .map(|(lib, alias)| (lib.to_string(), alias.map(str::to_string)))
                .collect(),
        }
    }

    fn registration(func: &str, args: &[&str], line: usize) -> MirInst {
        MirInst::LibCall {
            dest: 0,
            lib: "server".to_string(),
            func: func.to_string(),
            args: args
                .iter()
                .map(|text| Operand::Const(Const::Str(text.to_string())))
                .collect(),
            line,
        }
    }

    fn collect_insts(insts: Vec<MirInst>) -> Result<Vec<Route>, String> {
        let program = program(
            vec![("main", insts), ("hello", Vec::new())],
            &[("server", None)],
        );
        collect(&program)
    }

    #[test]
    fn a_literal_path_is_its_shape_and_a_placeholder_is_a_parameter() {
        let routes = collect_insts(vec![
            registration("get", &["/users/:id", "hello"], 3),
            registration("post", &["/hello", "hello"], 4),
        ])
        .expect("the table collects");
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].method, "GET");
        assert_eq!(routes[0].path, "/users/:id");
        assert_eq!(routes[0].shape, "/users/");
        assert_eq!(
            split_route_path("/users/:id"),
            vec![
                Part::Lit("users".to_string()),
                Part::Param("id".to_string())
            ]
        );
        assert_eq!(routes[0].handler, "hello");
        assert_eq!(routes[0].line, 3);
        assert_eq!(routes[1].shape, "/hello");
        assert_eq!(
            split_route_path("/hello"),
            vec![Part::Lit("hello".to_string())]
        );
    }

    #[test]
    fn the_table_lands_in_the_image_with_its_strings_as_addresses() {
        use crate::backend::x86_64::Data;
        let mut data = Data::default();
        let method = data.intern("GET");
        let path = data.intern("/users/:id");
        let routes = collect_insts(vec![registration("get", &["/users/:id", "hello"], 3)])
            .expect("the table collects");
        let shape = data.intern(&routes[0].shape);
        let handler = data.intern(&routes[0].handler);
        let base = emit_table(&mut data, &routes);
        let (bytes, pointers) = data.into_parts();
        let word = |index: usize| {
            let at = base as usize + index * 8;
            u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
        };
        assert_eq!(word(0), 1, "the table counts its routes");
        assert_eq!(word(1), 0, "an address the writer fills in");
        assert_eq!(word(5), 3, "the registration's line");
        assert_eq!(
            pointers,
            vec![
                (base + 8, method),
                (base + 16, path),
                (base + 24, shape),
                (base + 32, handler),
            ]
        );
    }

    #[test]
    fn two_routes_that_answer_the_same_requests_are_one_too_many() {
        // `/users/:id` and `/users/:name` match the same requests: the shape
        // catches it, exactly as the interpreter's table does.
        let refused = collect_insts(vec![
            registration("get", &["/users/:id", "hello"], 7),
            registration("get", &["/users/:name", "hello"], 8),
        ])
        .expect_err("the duplicate is refused");
        assert_eq!(
            refused,
            "E130 လိုင်း 8 တွင် GET /users/:name လမ်းကြောင်းကို နှစ်ခါ မှတ်ထားပါသည် (/users/)။"
        );
        // The same shape under another method is another route.
        let routes = collect_insts(vec![
            registration("get", &["/users/:id", "hello"], 7),
            registration("post", &["/users/:name", "hello"], 8),
        ])
        .expect("two methods are two routes");
        assert_eq!(routes.len(), 2);
    }

    #[test]
    fn a_route_the_interpreter_rejects_is_rejected_with_its_sentence() {
        let bad_method = collect_insts(vec![registration("route", &["get", "/a", "hello"], 5)])
            .expect_err("a lower-case method is refused");
        assert!(bad_method.starts_with("E130 လိုင်း 5 တွင် \"get\" သည် HTTP လုပ်ဆောင်ချက်"));
        let bad_path = collect_insts(vec![registration("get", &["a", "hello"], 6)])
            .expect_err("a path without `/` is refused");
        assert_eq!(
            bad_path,
            "E130 လိုင်း 6 တွင် လမ်းကြောင်း လမ်းကြောင်း \"a\" သည် \"/\" ဖြင့် စရပါမည်။"
        );
        let no_handler = collect_insts(vec![registration("get", &["/a", "missing"], 7)])
            .expect_err("a handler the program does not define is refused");
        assert!(no_handler.starts_with("E130 လိုင်း 7 တွင် \"missing\" ဆိုသော ကိုင်တွယ်သူ"));
        let twice = collect_insts(vec![registration("get", &["/a/:id/:id", "hello"], 8)])
            .expect_err("one placeholder name twice is refused");
        assert!(twice.contains("\":id\" ကို နှစ်ခါ"));
        let nameless = collect_insts(vec![registration("get", &["/a/:", "hello"], 9)])
            .expect_err("a placeholder with no name is refused");
        assert!(nameless.contains("အချက် အမည် လိုအပ်ပါသည်။"));
    }

    #[test]
    fn a_route_computed_at_run_time_is_refused_rather_than_guessed() {
        let program = program(
            vec![
                (
                    "main",
                    vec![MirInst::LibCall {
                        dest: 0,
                        lib: "server".to_string(),
                        func: "get".to_string(),
                        args: vec![
                            Operand::Name("path".to_string()),
                            Operand::Const(Const::Str("hello".to_string())),
                        ],
                        line: 4,
                    }],
                ),
                ("hello", Vec::new()),
            ],
            &[("server", None)],
        );
        let refused = collect(&program).expect_err("a computed path is refused");
        assert!(refused.starts_with("E177"));
        assert!(refused.contains("computed at run time"));
    }

    #[test]
    fn a_program_that_imports_no_server_has_no_routes() {
        let program = program(
            vec![("main", vec![registration("get", &["/a", "hello"], 2)])],
            &[],
        );
        assert!(collect(&program).expect("nothing to collect").is_empty());
    }
}
