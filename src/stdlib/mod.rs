//! The libraries compiled into `akk`, one module each. A program loads one
//! with `use json;` or `နည်းပညာများ ဂျေဆန် ကို သုံးမည်။`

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
        // work and emits no code. `serve` is still absent -- dispatch is step
        // 4, and a listener with nothing to call would be half a server.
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
            _ => None,
        },
        _ => None,
    }
}

/// Whether a compiled library function takes one more argument than the table
/// above names: `reply` an optional content type, `redirect` an optional
/// status. The interpreter accepts both forms, and so does a build.
pub(crate) fn native_library_optional_last(lib: &str, func: &str) -> bool {
    lib == "server" && matches!(func, "reply" | "အဖြေ" | "redirect" | "ပြန်ညွှန်း")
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
    }
    None
}
