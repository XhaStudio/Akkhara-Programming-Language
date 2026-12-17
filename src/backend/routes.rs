//! The compile-time view of route registration: step 3, later 8J-1, of the
//! native plan (`Step.md`).
//!
//! When interpreted, `server.get(path, handler)` and its four siblings store a
//! route in the interpreter's table, and `serve` asks that table which handler
//! answers a request. A compiled program builds that table while it runs
//! (step 8J-1): every registration statement calls `rt_route_add`, and the
//! table lives in a reserved arena in `.data`. This module still reads every
//! registration out of the MIR:
//!
//! * a literal path is checked here, before the program runs, with the
//!   interpreter's own rules and sentences (`E130`: a method in capitals, a
//!   path beginning with `/`, a handler the program defines, no two
//!   placeholders with one name, no two routes that would answer the same
//!   request) and handed to the matcher as the static half of the table;
//! * a path computed at run time is not guessed at: the runtime routine
//!   checks it when the statement runs, with the same `E130` sentences, and
//!   appends it to the same table;
//! * the handler name has to be written where the route is registered, because
//!   `native_dispatch` binds the handler by name before the program runs
//!   (`E177`).

use std::collections::HashSet;

use crate::ir::mir::{Const, MirInst, MirProgram, Operand};

/// How many routes a program may register: the run-time table's capacity.
pub(crate) const MAX_ROUTES: usize = 256;

/// One piece of a route path: text that must match a segment exactly, or a
/// `:name` placeholder that matches any one segment and hands it to the
/// handler (the interpreter's `PathPart`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    Lit(String),
    Param(String),
}

/// One registered route whose path is written where it is registered, in the
/// order the program registers it.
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
/// is checked by the caller; the matcher splits the stored path again.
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
fn literal(operand: &Operand) -> Option<&str> {
    match operand {
        Operand::Const(Const::Str(text)) => Some(text.as_str()),
        _ => None,
    }
}

/// Walk every `server` registration in the program: the method, its line, the
/// path operand and the handler operand.
fn each_registration<'a>(
    program: &'a MirProgram,
    mut visit: impl FnMut(&str, usize, &'a Operand, &'a Operand) -> Result<(), String>,
) -> Result<(), String> {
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
                        let Some(method) = args.get(0).and_then(literal) else {
                            return Err(unsupported(
                                "a route whose method is computed at run time (the method, path and handler name have to be written where the route is registered)",
                            ));
                        };
                        (method.to_string(), 1, 2)
                    }
                    None => continue,
                };
                let (Some(path), Some(handler)) = (args.get(path_index), args.get(handler_index))
                else {
                    continue;
                };
                visit(&method, *line, path, handler)?;
            }
        }
    }
    Ok(())
}

/// The handler name a registration names, or `E177` when it is computed at run
/// time: dispatch binds a handler by name before the program runs.
fn handler_name<'a>(handler: &'a Operand) -> Result<&'a str, String> {
    literal(handler).ok_or_else(|| {
        unsupported(
            "a route whose handler is computed at run time (the handler name has to be written where the route is registered)",
        )
    })
}

/// Read every route the program registers with a literal path, checked with
/// the interpreter's rules. An `E130` is the interpreter's own sentence, with
/// its line; a path computed at run time is left to `rt_route_add`, which
/// raises the same sentences when the registration runs.
pub(crate) fn collect(program: &MirProgram) -> Result<Vec<Route>, String> {
    let handlers: HashSet<&str> = program
        .functions
        .iter()
        .map(|function| function.name.as_str())
        .collect();
    let mut routes: Vec<Route> = Vec::new();
    each_registration(program, |method, line, path, handler_arg| {
        let handler = handler_name(handler_arg)?;
        if !handlers.contains(handler) {
            return Err(route_err(
                line,
                &format!(
                    "\"{}\" ဆိုသော ကိုင်တွယ်သူ အလုပ်ကို ရှာမတွေ့ပါ။ လမ်းကြောင်း မမှတ်ခင် အလုပ်ကို အရင်ရေးပါ။",
                    handler
                ),
            ));
        }
        if let Some(path_text) = literal(path) {
            register(&mut routes, &handlers, method, path_text, handler, line)?;
        }
        Ok(())
    })?;
    Ok(routes)
}

/// Every handler name a registration names, in first-seen order: what
/// `native_dispatch` compares the table's handler against. A registration
/// whose path is computed at run time still names its handler here.
pub(crate) fn handlers(program: &MirProgram) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let _ = each_registration(program, |_method, _line, _path, handler_arg| {
        if let Some(name) = literal(handler_arg) {
            if !names.iter().any(|known| known == name) {
                names.push(name.to_string());
            }
        }
        Ok(())
    });
    names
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

    fn dynamic_registration(func: &str, path: &str, handler: &str, line: usize) -> MirInst {
        MirInst::LibCall {
            dest: 0,
            lib: "server".to_string(),
            func: func.to_string(),
            args: vec![
                Operand::Name(path.to_string()),
                Operand::Const(Const::Str(handler.to_string())),
            ],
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
    fn every_registration_names_its_handler_for_the_runtime_dispatch() {
        let program = program(
            vec![
                (
                    "main",
                    vec![
                        registration("get", &["/a", "hello"], 3),
                        dynamic_registration("post", "path", "bye", 4),
                        registration("get", &["/b", "hello"], 5),
                    ],
                ),
                ("hello", Vec::new()),
                ("bye", Vec::new()),
            ],
            &[("server", None)],
        );
        assert_eq!(
            handlers(&program),
            vec!["hello".to_string(), "bye".to_string()],
            "each handler once, in first-seen order, run-time path included"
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
    fn a_path_computed_at_run_time_is_left_to_the_runtime_step_but_its_handler_is_still_checked() {
        let ok_program = program(
            vec![
                (
                    "main",
                    vec![dynamic_registration("get", "path", "hello", 4)],
                ),
                ("hello", Vec::new()),
            ],
            &[("server", None)],
        );
        assert!(
            collect(&ok_program)
                .expect("a run-time path is checked where it is registered")
                .is_empty(),
            "no static route is guessed from a computed path"
        );
        let missing = program(
            vec![(
                "main",
                vec![dynamic_registration("get", "path", "missing", 4)],
            )],
            &[("server", None)],
        );
        let refused = collect(&missing).expect_err("the handler is still checked at build time");
        assert!(refused.starts_with("E130 လိုင်း 4 တွင် \"missing\""));
    }

    #[test]
    fn a_handler_computed_at_run_time_is_refused_rather_than_guessed() {
        let program = program(
            vec![
                (
                    "main",
                    vec![MirInst::LibCall {
                        dest: 0,
                        lib: "server".to_string(),
                        func: "get".to_string(),
                        args: vec![
                            Operand::Const(Const::Str("/a".to_string())),
                            Operand::Name("handler".to_string()),
                        ],
                        line: 4,
                    }],
                ),
                ("hello", Vec::new()),
            ],
            &[("server", None)],
        );
        let refused = collect(&program).expect_err("a computed handler is refused");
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
