//! The code linked into a native executable: `write`/`exit` shims for the
//! platform, `print` for int/bool/string, the float remainder, the heap, the
//! collection runtime (indexing, writing, reversing and collection printing),
//! and the panics a compiled program can reach (division by zero, a remainder
//! by zero, a bad index or key, and a heap the system will not grow).
//!
//! These are machine-code routines, emitted once per executable by [`emit`]
//! and reached by `call` from the generated `main`. Nothing here depends on
//! libc: on Linux the shims are syscalls, on Windows they are calls through a
//! tiny import table the image writer builds.

pub(crate) mod alloc;
pub(crate) mod case;
pub(crate) mod collections;
pub(crate) mod file;
pub(crate) mod float;
pub(crate) mod heap;
pub(crate) mod http;
pub(crate) mod json;
pub(crate) mod net;
pub(crate) mod object;
pub(crate) mod panic;
pub(crate) mod print;
pub(crate) mod raise;
pub(crate) mod random;
pub(crate) mod rem;
pub(crate) mod request;
pub(crate) mod server;
pub(crate) mod strconv;
pub(crate) mod string;
pub(crate) mod text;
pub(crate) mod time;
pub(crate) mod value;

use crate::backend::x86_64::{Code, Data, Import};

/// The platform a native executable is being written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    LinuxX86_64,
    WindowsX86_64,
}

impl Target {
    /// The target this host can produce and run, if it is one of the two.
    pub(crate) fn host() -> Option<Target> {
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Target::LinuxX86_64)
        } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Target::WindowsX86_64)
        } else {
            None
        }
    }
}

/// Emit every routine the generated code calls: the platform shims, the three
/// printers, the modulo-by-zero panic and the uncaught-raise report.
pub(crate) fn emit(
    code: &mut Code,
    data: &mut Data,
    target: Target,
    imports: &mut Vec<Import>,
    error_prefix: u32,
    error_identity: u32,
    error_payload: u32,
    str_mode: u32,
    heap: heap::Heap,
) {
    // The import slots are reserved before any string, so they stay one
    // contiguous `FirstThunk` array for the Windows import descriptor.
    let platform = print::declare_imports(data, imports, target);
    let file_api = file::declare_imports(data, imports, target);
    // The socket slots come after the file ones, still before any string, so
    // the image's `FirstThunk` array stays one contiguous run.
    let net_api = net::declare_imports(data, imports, target);
    print::emit_write_and_exit(code, &platform);
    // The two raise routines first: a run-time failure is a pending error, and
    // every panic below marks it through `rt_raise_panic`.
    let errors = raise::ErrorSlots {
        prefix: error_prefix,
        identity: error_identity,
        payload: error_payload,
    };
    raise::emit(code, data, errors);
    print::emit_int(code, data);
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
    random::emit(code, data);
    time::emit(code, data, platform.sleep, platform.now);
    json::emit(code, data);
    file::emit(code, data, target, file_api);
    net::emit(code, data, target, net_api);
    http::emit(code, data);
    request::emit(code, data);
    object::emit(code, data);
    server::emit(code, data);
}
