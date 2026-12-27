//! The code linked into a native executable: `write`/`exit` shims for the
//! platform, `print` for int/bool/string, the float remainder, the heap, the
//! collection runtime (indexing, writing, reversing and collection printing),
//! the panics a compiled program can reach (division by zero, a remainder
//! by zero, a bad index or key, and a heap the system will not grow), and the
//! HTTP client a `request` get stands on.
//!
//! These are machine-code routines, emitted once per executable by [`emit`]
//! and reached by `call` from the generated `main`. Nothing here depends on
//! libc: on Linux the shims are syscalls, on Windows they are calls through a
//! tiny import table the image writer builds.

pub(crate) mod alloc;
pub(crate) mod app;
pub(crate) mod app_x11;
pub(crate) mod case;
pub(crate) mod collections;
pub(crate) mod convert;
pub(crate) mod convert_table;
pub(crate) mod dynamic;
pub(crate) mod file;
pub(crate) mod float;
pub(crate) mod heap;
pub(crate) mod http;
pub(crate) mod http_url;
pub(crate) mod input;
pub(crate) mod json;
pub(crate) mod json_parse;
pub(crate) mod net;
pub(crate) mod object;
pub(crate) mod panic;
pub(crate) mod print;
pub(crate) mod raise;
pub(crate) mod random;
pub(crate) mod rem;
pub(crate) mod request;
pub(crate) mod request_client;
pub(crate) mod route_add;
pub(crate) mod serve;
pub(crate) mod server;
pub(crate) mod strconv;
pub(crate) mod string;
pub(crate) mod text;
pub(crate) mod time;
pub(crate) mod value;
pub(crate) mod winhttp;

use std::fmt;

use crate::backend::x86_64::{Code, Data, Import};

/// The platform a native executable is being written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    LinuxX86_64,
    WindowsX86_64,
    MacX86_64,
}

impl Target {
    /// The target this host can produce and run, if it is one of the two.
    pub(crate) fn host() -> Option<Target> {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Target::LinuxX86_64)
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Target::WindowsX86_64)
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            Some(Target::MacX86_64)
        } else {
            None
        }
    }

    /// The target triple this target selects code generation and object format.
    pub(crate) fn triple(self) -> TargetTriple {
        match self {
            Target::LinuxX86_64 => TargetTriple {
                arch: "x86_64",
                vendor: "unknown",
                os: "linux",
                abi: "gnu",
            },
            Target::WindowsX86_64 => TargetTriple {
                arch: "x86_64",
                vendor: "pc",
                os: "windows",
                abi: "msvc",
            },
            Target::MacX86_64 => TargetTriple {
                arch: "x86_64",
                vendor: "apple",
                os: "darwin",
                abi: "",
            },
        }
    }
}

/// A target triple, written `arch-vendor-os-abi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TargetTriple {
    pub arch: &'static str,
    pub vendor: &'static str,
    pub os: &'static str,
    pub abi: &'static str,
}

impl TargetTriple {
    /// The triple of the machine this compiler is running on, if supported.
    pub(crate) fn host() -> Option<TargetTriple> {
        Target::host().map(Target::triple)
    }
}

impl fmt::Display for TargetTriple {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.abi.is_empty() {
            write!(f, "{}-{}-{}", self.arch, self.vendor, self.os)
        } else {
            write!(f, "{}-{}-{}-{}", self.arch, self.vendor, self.os, self.abi)
        }
    }
}

/// Emit every routine the generated code calls: the platform shims, the three
/// printers, the modulo-by-zero panic and the uncaught-raise report.
/// Emit the serving loop and its helpers (`serve`). Kept apart from [`emit`]
/// because only a program that calls `serve` carries it.
pub(crate) fn emit_serve(
    code: &mut Code,
    data: &mut Data,
    slots: raise::ErrorSlots,
    table: u32,
    allow: u32,
) {
    serve::emit(code, data, slots, table, allow);
}

pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    target: Target,
    imports: &mut Vec<Import>,
    error_prefix: u32,
    error_identity: u32,
    error_payload: u32,
    stack_count: u32,
    stack_frames: u32,
    stacktrace_enabled: u32,
    str_mode: u32,
    heap: heap::Heap,
    uses_app: bool,
    uses_request: bool,
) {
    // The import slots are reserved before any string, so they stay one
    // contiguous `FirstThunk` array for the Windows import descriptor.
    let platform = print::declare_imports(data, imports, target);
    let file_api = file::declare_imports(data, imports, target);
    // The `App` slots come next: its two `kernel32.dll` slots join the run
    // the printers and the file library began, and its `user32.dll` slots
    // start the next DLL's run, so every DLL stays one contiguous
    // `FirstThunk` array (`object::pe`). A target without windows has none
    // (`gen::compile` refuses the library there).
    // Nothing is imported for a program that never calls it: a hello world
    // keeps its two DLLs, and only an `App` program names `user32.dll`.
    let app_api = if uses_app {
        app::declare_imports(data, imports, target)
    } else {
        None
    };
    // The socket slots come after the file ones, still before any string, so
    // the image's `FirstThunk` array stays one contiguous run.
    let net_api = net::declare_imports(data, imports, target);
    // `winhttp.dll` comes last, and only for a Windows program that sends a
    // request (N5-1), so a program without `request` names no WinHTTP DLL.
    let winhttp_api = winhttp::declare_imports(data, imports, target, uses_request);
    print::emit_write_and_exit(code, &platform, target);
    if target == Target::WindowsX86_64 {
        print::emit_console_init(code, &platform);
    }
    // The two raise routines first: a run-time failure is a pending error, and
    // every panic below marks it through `rt_raise_panic`.
    let errors = raise::ErrorSlots {
        prefix: error_prefix,
        identity: error_identity,
        payload: error_payload,
        stack_count,
        stack_frames,
        stacktrace_enabled,
    };
    raise::emit(code, data, errors);
    print::emit_int(code, data);
    input::emit(code, data, target, &platform);
    float::emit(code, str_mode);
    float::emit_sqrt_errors(code, data);
    print::emit_bool(code, data);
    print::emit_str(code, data);
    strconv::emit(code, data);
    string::emit_cmp(code);
    string::emit_cat(code);
    string::emit_builder(code);
    string::emit_trim(code);
    case::emit(code, data);
    text::emit(code, data);
    panic::emit_zero(code, data);
    rem::emit(code, data);
    // The allocator first: every collection routine below calls `rt_alloc`.
    heap::emit(code, data, target, &platform, heap);
    collections::emit(code, data);
    dynamic::emit(code, data);
    random::emit(code, data);
    time::emit(code, data, target, platform.sleep, platform.now);
    json::emit(code, data);
    json_parse::emit(code, data);
    file::emit(code, data, target, file_api);
    net::emit(code, data, target, net_api);
    http::emit(code, data);
    request::emit(code, data);
    request_client::emit(code, data);
    http_url::emit(code, data, target, uses_request);
    object::emit(code, data);
    convert::emit(code, data);
    server::emit(code, data);
    // The window a compiled `App` program opens, its controls and the loop
    // that runs them: only a program that calls the library carries them.
    // Windows uses `user32`; Linux speaks X11 over the local socket (N4-1).
    if uses_app {
        match app_api {
            Some(api) => app::emit(code, data, api),
            None => app_x11::emit(code, data),
        }
    }
    // The WinHTTP layer: the UTF-16 helper and, on Windows, the request and
    // response routine that sends an `https://` URL.
    winhttp::emit(code, data, target, winhttp_api, file_api.multi_to_wide);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_target_has_a_gnu_triple() {
        assert_eq!(
            Target::LinuxX86_64.triple().to_string(),
            "x86_64-unknown-linux-gnu"
        );
    }

    #[test]
    fn windows_target_has_an_msvc_triple() {
        assert_eq!(
            Target::WindowsX86_64.triple().to_string(),
            "x86_64-pc-windows-msvc"
        );
    }

    #[test]
    fn mac_target_has_an_apple_darwin_triple() {
        assert_eq!(
            Target::MacX86_64.triple().to_string(),
            "x86_64-apple-darwin"
        );
    }

    #[test]
    fn host_triple_matches_the_host_target() {
        assert_eq!(
            TargetTriple::host(),
            Target::host().map(Target::triple)
        );
    }
}
