//! The libraries compiled into `akk`, one module each. A program loads one
//! with `use json;` or `ဂျေဆန် ကို သုံးပါ။`

pub(crate) mod app;
pub(crate) mod file;
pub(crate) mod json;
pub(crate) mod random;
pub(crate) mod request;
pub(crate) mod server;
pub(crate) mod time;

/// The libraries `akk build` compiles into a native executable, under the
/// canonical name the backend knows them by. `random` (`ကျပန်း`) is the first:
/// its functions are pure computation, so they need nothing from the operating
/// system beyond the heap the runtime already has. A library outside this list
/// is refused at the `use`, rather than linked in half-done.
pub(crate) fn native_library(name: &str) -> Option<&'static str> {
    match name {
        // The interpreter knows this library by its Akkhara name only: there
        // is no `use random;`, so a compiled program accepts exactly what the
        // interpreter does.
        "ကျပန်း" => Some("random"),
        "အချိန်" | "time" => Some("time"),
        "json" | "ဂျေဆန်" => Some("json"),
        // The interpreter knows this library by both spellings, so a compiled
        // program accepts both too.
        "file" | "ဖိုင်" => Some("file"),
        // The response half of `server` is value-only work, so it compiles; the
        // serving half is refused function by function (see
        // `native_library_function`), rather than the whole import.
        "server" | "ဆာဗာ" => Some("server"),
        // The client half of `request`: one GET over `http://`, to a dotted
        // IPv4 address (`backend::request_url`). `post` is refused function
        // by function, like the serving half of `server`.
        "request" => Some("request"),
        // The GUI library: `user32`'s windows, which a compiled program
        // opens on Windows only (`x86_64::compile` refuses another target,
        // rather than linking a window that cannot exist).
        "App" | "app" => Some("app"),
        _ => None,
    }
}

/// The backend's name for one of a native library's functions and the number
/// of arguments it takes, or `None` for a function it does not compile (the
/// interpreter's `E086`, reported as a build refusal instead of a run-time
/// error).
pub(crate) fn native_library_function(lib: &str, func: &str) -> Option<(&'static str, usize)> {
    match lib {
        "random" => match func {
            "ကိန်း" | "ကိန်ပြည့်" | "random_int" => Some(("int", 2)),
            "ဒဿမ" | "random_float" => Some(("float", 2)),
            "တန်ဖိုး" | "value" => Some(("value", 1)),
            _ => None,
        },
        "time" => match func {
            "ယခု" | "now" => Some(("now", 0)),
            "စောင့်" | "wait" => Some(("wait", 1)),
            _ => None,
        },
        "json" => match func {
            "ဖတ်" | "parse" => Some(("parse", 1)),
            "ရေးပါ" | "stringify" => Some(("stringify", 1)),
            "လှပစွာ" | "pretty" => Some(("pretty", 1)),
            "ရယူ" | "get" => Some(("get", 3)),
            _ => None,
        },
        "file" => match func {
            "ဖတ်" | "read" => Some(("read", 1)),
            "လိုင်းများ" | "lines" => Some(("lines", 1)),
            "ရေး" | "write" => Some(("write", 2)),
            "ထပ်" | "append" => Some(("append", 2)),
            "ရှိ" | "exists" => Some(("exists", 1)),
            "စာရင်း" | "list" => Some(("list", 1)),
            "အရွယ်" | "size" => Some(("size", 1)),
            "ဖျက်" | "delete" => Some(("delete", 1)),
            _ => None,
        },
        // The value half, and the registrations: a route is a compile-time
        // table entry (`crate::backend::routes`), so it needs no run-time
        // work and emits no code; `serve` hands the process to the loop, which
        // matches the table and calls the compiled handler (`runtime::serve`).
        "request" => match func {
            "ရယူ" | "get" => Some(("get", 1)),
            "ပို့" | "post" => Some(("post", 2)),
            _ => None,
        },
        "server" => match func {
            "reply" | "အဖြေ" => Some(("reply", 2)),
            "header" | "ခေါင်းစီးထည့်" => Some(("header", 3)),
            "redirect" | "ပြန်ညွှန်း" => Some(("redirect", 1)),
            "get" | "ရယူ" => Some(("route_get", 2)),
            "post" | "ပို့" => Some(("route_post", 2)),
            "put" | "အစားထိုး" => Some(("route_put", 2)),
            "delete" | "ဖျက်" => Some(("route_delete", 2)),
            "patch" | "ပြင်ဆင်" => Some(("route_patch", 2)),
            "route" | "လမ်းကြောင်း" => Some(("route", 3)),
            "serve" | "ဆောင်ရွက်" => Some(("serve", 1)),
            _ => None,
        },
        // The window and the widgets a compiled program can make: the
        // interpreter's own names, so a build accepts exactly what a run
        // accepts, and the rest of the library is refused function by
        // function (`null`) rather than the whole import.
        "app" => match func {
            "screen" => Some(("screen", 2)),
            "title" => Some(("title", 2)),
            "label" => Some(("label", 4)),
            "button" => Some(("button", 4)),
            "input" => Some(("input", 4)),
            "textarea" => Some(("textarea", 5)),
            "checkbox" => Some(("checkbox", 4)),
            "choice" => Some(("choice", 4)),
            "listbox" => Some(("listbox", 6)),
            "items" => Some(("items", 1)),
            "set_items" => Some(("set_items", 2)),
            "table" => Some(("table", 7)),
            "cell" => Some(("cell", 3)),
            "set_cell" => Some(("set_cell", 4)),
            "image" => Some(("image", 4)),
            "canvas" => Some(("canvas", 5)),
            "rect" => Some(("rect", 6)),
            "circle" => Some(("circle", 5)),
            "line" => Some(("line", 6)),
            "text" => Some(("text", 5)),
            "clear" => Some(("clear", 1)),
            "get" => Some(("get", 1)),
            "set" => Some(("set", 2)),
            "number" => Some(("number", 1)),
            "color" => Some(("color", 2)),
            "font" => Some(("font", 3)),
            "on_key" => Some(("on_key", 3)),
            "every" => Some(("every", 3)),
            "move" => Some(("move", 3)),
            "size" => Some(("resize", 3)),
            "show" => Some(("show", 1)),
            "hide" => Some(("hide", 1)),
            "enable" => Some(("enable", 1)),
            "disable" => Some(("disable", 1)),
            "run" => Some(("run", 1)),
            "close" => Some(("close", 1)),
            "message" => Some(("message", 1)),
            "ask" => Some(("ask", 1)),
            "pick_file" => Some(("pick_file", 0)),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a compiled library function takes one more argument than the table
/// above names: `reply` an optional content type, `redirect` an optional
/// status. The interpreter accepts both forms, and so does a build.
pub(crate) fn native_library_optional_last(lib: &str, func: &str) -> bool {
    // `button`'s callback is optional, as it is when interpreted.
    (lib == "server" && matches!(func, "reply" | "အဖြေ" | "redirect" | "ပြန်ညွှန်း"))
        || (lib == "app" && matches!(func, "button" | "color"))
}

/// Resolve a library name as written to the canonical native one, which means
/// the `use` has to be there: `<lib> အဖြစ် <alias>။` makes the alias the name
/// later statements use. A program that calls a library it never imported is
/// refused, exactly as the interpreter refuses it.
pub(crate) fn resolve_library(
    name: &str,
    libraries: &[(String, Option<String>)],
) -> Option<&'static str> {
    for (library, alias) in libraries {
        let written = alias.as_deref().unwrap_or(library.as_str());
        if written == name || library == name {
            return native_library(library);
        }
        // The two spellings of one library (`json` / `ဂျေဆန်`) are one import:
        // importing either makes both callable, as the interpreter does.
        if native_library(name).is_some() && native_library(name) == native_library(library) {
            return native_library(library);
        }
    }
    None
}
