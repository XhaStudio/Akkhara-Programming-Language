# Architecture

Akkhara (`akk`) is a Myanmar-language programming language implemented in Rust.
This document describes the source tree as it exists today and, just as
importantly, which parts of it run.

## Entry point

`src/main.rs` declares the modules and does nothing else:

```rust
fn main() {
    std::process::exit(cli::run());
}
```

`cli::run()` (`src/cli/mod.rs`) creates the `libraries/` folder beside the
executable, removes the global flag (`--no-warn`) from the argument
list, and dispatches to one command:

| Command | Module |
| --- | --- |
| `akk <file>`, `akk run` | `cli::run` |
| `akk build` | `cli::build` → `backend` (native executable for the project, below) |
| `akk build <file> [--no-opt]` | `cli::build` → `backend` (native executable, below) |
| `akk new` | `cli::new` |
| `akk install` | `cli::install` |
| `akk update` | `cli::update` |
| `akk check` | `cli::check` → `sema::check` |
| `akk report` | `cli::run` |
| `akk ir [--opt] <file>` | `cli::run` → `ir::dump_file` (symbol table, HIR and MIR; `--opt` adds the optimised MIR) |

## The tree

```text
src/
├─ main.rs                  entry point: declare modules, call cli::run()
├─ cli/                     argument parsing and the commands above
├─ frontend/
│  ├─ lexer/                text -> tokens (Myanmar and English keywords)
│  ├─ parser/               tokens -> syntax tree
│  └─ ast/                  the syntax-tree node types
├─ types/                   the Type enum and per-type notes
├─ scope/                   name resolution: bindings, frames, captures
├─ sema/                    static warnings that run before a program executes
├─ ir/                      HIR, MIR and their lowering (`akk ir`)
├─ opt/                     constant folding and dead-code elimination
├─ backend/                 MIR -> machine code, object writers and linkers
├─ runtime/                 write/print/panic code linked into an executable
├─ value/                   the value model and the language-facing library surface
├─ stdlib/                  the libraries compiled into the binary
├─ project/                 akk.toml, library resolution, akk build bundling
├─ diagnostics/             the code registry, planned span and renderer
└─ text/                    grapheme-cluster helpers
tests/                      CLI, project, build and native integration tests
docs/                       this document
```

## What actually runs

Everything in this section is compiled into the `akk` binary and runs when the
matching feature is used.

| Module | Role |
| --- | --- |
| `frontend::lexer` | Turns source text into tokens. Keyword constants live in `keywords_my.rs` / `keywords_en.rs`; `token.rs` holds `Token`; `error.rs` holds `E00x` lexer messages. |
| `frontend::parser` | Recursive-descent parser. Split by construct (`expr`, `stmt`, `cond`, `func`, `class`), with `error.rs` for parse errors and `mod.rs` for the shared state and keyword predicates. |
| `frontend::ast` | `Expr` / `Stmt` node types the parser builds and the IR lowering walks. |
| `types` | The `Type` enum, `named()` (both spellings), `name_mm()` / `name_en()`, and a test that every type round-trips through its name. |
| `scope` | `symbol.rs` (the symbol table and `VarId`), `resolver.rs` (frames, `declare` / `resolve` / `declare_or_resolve`), `capture.rs` (a binding read from an enclosing frame) and `error.rs` (the record of a name that stays dynamic). `ir::lower` calls it as it walks. |
| `ir` | `hir.rs` (the tree with names resolved and declared types attached), `mir.rs` (basic blocks, terminators, flattened temporaries), `lower.rs` (AST → HIR → MIR), `builder.rs` (blocks and temporaries) and `dump.rs`. `akk ir <file>` prints it; it does not execute anything yet, and a construct MIR does not model is refused with `E176` rather than approximated. A `switch` is lowered into one `Move` of its subject, one `Compare`/`Branch` per `case` and a jump per arm; that needs no new MIR instruction and no runtime helper, and a `break` inside an arm leaves through the switch's end block while a `continue` still reads the enclosing loop's target. A `/` or `%` is preceded by one `GuardZero` carrying the operator's line and the block a zero divisor unwinds to, so the check is a real control-flow edge the optimiser must keep; `Binary` and `Compare` carry the same line and block, because a value read out of a mixed collection can fail only at run time. A string literal's `{name}` placeholders are lowered the way the value model expands them (`\{`/`\}` escapes kept literal, placeholders in source order) into `ToStr` pieces joined with `+`, so interpolation and `str(x)` share one conversion form. |
| `opt` | `const_fold.rs` folds constant arithmetic, comparisons, `!`, unary minus, type tests on literals and constant branch conditions -- with the value model's own rules (two ints divided give a float, `%` is `rem_euclid`), and it leaves division by zero, overflow and mixed int/float pairs alone. `dce.rs` deletes unreachable blocks and unused definitions that cannot fail or have an effect. `akk ir --opt` prints the result next to the unoptimised MIR. `inline.rs` is not written yet. |
| `value` | The value model and the language-facing surface of the libraries: `Value`, `Key`, the `eval_*_call` entry points, and the error sentences and class names the backend and runtime reproduce. This is where a program's meaning is defined: a compiled program must print and fail exactly as the value model says. |
| `sema` | `warnings.rs` builds the static warnings (`W001`-`W008`) and `check.rs` runs them, including `library_warnings` for `use`d and installed libraries. |
| `project` | `manifest.rs` reads `akk.toml`, `library.rs` resolves `use` to a neighbouring script, a dependency or an installed package, and `bundle.rs` keeps only the legacy reader: a file built by a version whose interpreter is gone is refused with `E179`, and a damaged or unknown one with `E159`/`E160`. |
| `stdlib` | The seven libraries compiled into the binary: `app`, `file`, `json`, `random`, `request`, `server`, `time`. Each is a plain Rust module that does the work; `value` owns the language-facing surface and converts at the boundary. `akk build` compiles `ကျပန်း` on its own: `native_library` names the libraries the backend has, `native_library_function` the functions of each with their arity, and `resolve_library` maps the name a call used -- the alias a `use` gave it, or the library's own -- to that canonical one, so a call into a library the file never imported is refused rather than compiled. |
| `diagnostics::codes` | The single registry of every `E###` / `W###` code, with a test that scans `src/` so a message cannot carry an unregistered code. |
| `text` | Grapheme-cluster `len`, indexing and slicing, so one Myanmar syllable counts as one character. |
| `backend` | The native code generator for one slice of the language: `x86_64/` has the instruction encoder (`encode.rs`), the refusal rules and type analysis (`mod.rs`) and MIR-to-machine-code (`gen.rs`); `object/elf.rs` and `object/pe.rs` write a static Linux or Windows executable byte by byte; `link/` writes the file and, on Linux, marks it executable. No assembler or linker is used, and a construct outside the slice is refused with `E177` before a byte is emitted. Every top-level `fn` becomes its own routine with its own frame, and calls between them follow the convention described below. Two strings compare with `==`/`!=` byte-wise and with an ordering lexicographically, through `rt_cmp_str`, `+` joins two strings into a fresh arena string through `rt_concat_str` (`rep movsb` over both byte ranges), and the numeric builtins `abs`, `min`, `max`, `sqrt`, `floor`, `ceil` and `round` are emitted in line (`sqrt` converts an int to a double first and takes `sqrtsd`; a negative value branches to `rt_sqrt_neg_int`/`rt_sqrt_neg_float`, which raise the value model's `E111` -- its sentence quotes the number, rendered by the print writer -- so a clause for that code catches it and an uncaught one is written by `rt_report_error`, a NaN being merely NaN), `sum` walks a collection's descriptor adding every element word as a double (the analyzer's element kind decides the int/float answer, and an int answer goes through the saturating `as i64` cast), `keys` is the `rt_items_dict` list a dict loop already builds, and `values`/`entries` copy the stored pairs through `rt_values_dict`/`rt_entries_dict` (an entry is a fresh two-element tuple), `slice` answers a fresh list from `rt_slice_seq` (both ends clamped, a start past the end empty, a negative bound the value model's `E110` panic without the line clause), `join` spells each element of a collection by its stored tag (an int, float or bool through `rt_str_int`/`rt_str_float`/`rt_str_bool`, a string as its own bytes, a nested collection through `rt_join_repr`'s `repr` brackets, quoted strings and `key: value` pairs) and appends the pieces and the separator to the runtime's string builder (`rt_sb_init`/`rt_sb_append`/`rt_sb_finish`, whose block doubles and copies once at the end) through `rt_join_seq`, `trim` walks a string's UTF-8 from both ends and drops every `char::is_whitespace` scalar it meets through `rt_trim_str`/`rt_ws_len` (the whitespace set is generated from the host's table, so a no-break space, an ideographic space and a Myanmar syllable are all handled exactly as the interpreter does), `upper` maps every UTF-8 scalar through `rt_upper_str`/`rt_upper_char`, a binary search over a table of `char::to_uppercase` mappings generated at build time (sized exactly before it copies, so `ß` becomes `SS` and a mapping shorter than its input stays exact, and `lower` applies Unicode's `Final_Sigma` rule -- a word-final capital sigma becomes `ς`, decided from the text around it -- through `rt_lower_str`), `split` answers one string per piece between a separator's byte occurrences through `rt_split_str` (the occurrences are counted first, so the list is allocated at its exact size; an empty separator answers `rt_clusters_list`), `find`/`index_of` searches the needle's bytes and counts the clusters before the hit through `rt_find_str` (the answer is `s[i]`'s numbering, not a byte offset, and an empty needle is 0), `starts_with`/`ends_with` compare the part's bytes with the text's front or back through `rt_starts_str`/`rt_ends_str`, `replace` counts the non-overlapping occurrences of a piece and copies the text around each replacement into one exact-size string through `rt_replace_str`, `enumerate` builds one `(index, value)` tuple per element through `rt_enumerate_seq`, and `contains` scans a collection's stored `{ tag, word }` pairs through `rt_value_eq` (`rt_contains_seq`, or `rt_contains_dict` for a dict's keys) or a string's bytes through `rt_contains_str`, answering the value model's `Bool` (an int `min`/`max` cannot mix with a float, because the result's kind would depend on the values; the rounding builtins convert their number to a double, round it and cast with the value model's saturating `as i64`). A function value is a kind of its own too (`Kind::Fn`): its word is the routine's own address, emitted as `lea rax, [rip + disp32]` through the same relocation table a `call` uses, and `callvalue` marshals its arguments exactly as a named call does before `call r10`. Which routines a value may hold travels beside its kind as a set of function indices, so a call site can see two lambdas through one parameter; the set resolves to an arity, a capture count and a result kind, and candidates that disagree are refused. A lambda that closes over a binding is a descriptor `{ code, captures... }`: the captured values are copied where the value is made, the prologue reads them back from `r11` into frame slots, and a direct call of a capturing named function passes the same descriptor, so a write inside the body stays local to that call. A library call (`<lib> ၏ <fn>`) is the same shape: `LibCall` carries the library name as written, the fixpoint resolves it through `MirProgram::libraries` and learns the result's kind from the function (`ကိန်း` is an int, `တန်ဖိုး` whatever the collection holds), and the code generator loads the arguments into the calling-convention registers and calls the runtime's own helper -- `rt_random_int`, `rt_random_value` -- whose failures raise the value model's code and sentence, so a `try` clause catches them. A builtin misused with the wrong kind or arity is refused with the value model's `E110`, not `E177`. `null` is a kind of its own (`Kind::Null`) and the first value whose word carries nothing: the word is zero, `print`/`str` write the interned `null`, equality against a non-null kind is answered from the kinds (a float `0.0` keeps the same zero word), a collection element carries `TAG_NULL` beside it, which the printer and `rt_value_eq` already understood, and arithmetic, ordering, a condition, `len` or a comparison against a dynamic read is refused by name. `push`/`append` appends one value to the list a variable names through that same runtime write with the index set to the descriptor's length, replaces the binding with the returned descriptor (value semantics, so a second binding keeps its contents) and answers the new length. `reverse` answers a fresh descriptor from `rt_reverse_seq`: a list variable takes it back, which is the value model's in-place reversal, while a tuple or any other list is reversed as a value and its binding is left alone. `pop`, `insert` and `remove` build the same kind of copy (`rt_pop_seq`, `rt_insert_seq`, `rt_remove_seq`) and rebind, answering the dropped element or the new length; `rt_sort_seq` is a stable insertion sort that compares ints, floats or strings, picked by the element kind the analyzer settled. A runtime failure inside one of them is raised, so a clause for its code takes it: an empty `pop` is `E110`, and a position outside the list is `E049`, written without the value model's line clause because a call carries no span. A sort over any other element kind is still refused because it needs the value model's collection ordering (`E042`); text reverse is compiled through the cluster engine below. Collection literals (`list`/`tuple`/`set`/`dict`) are emitted with indexing (at any nesting depth), `len`, collection printing, iteration, element stores and collection equality/ordering (ordering is the value model's `E042`) through the runtime value layer. Destructuring (`[a, b] = value` / `(a, b) = value`) is a statement of its own in MIR: a list gives every name its element kind, a tuple gives each name its own position's kind, and a name that already exists keeps its binding (the value model's assignment). The runtime checks the count, so a list whose length is only known when the program runs reports the value model's `E155` with the statement's line and both numbers and exits 1; a value that is statically not a list or a tuple is the value model's `E154`, refused at build time, and a tuple whose length is already known to disagree is its `E155`. A collection's element shape crosses calls: a parameter is typed from its call sites and its body, and a returned collection's shape reaches the caller, so an index into a call's result is typed; one parameter must settle to one shape and disagreeing call sites are refused. Iterating a number is the value model's auto-range, built by `rt_items_range_int` (a float bound is rounded up first), so `for i in n` walks the ints below `n`. Every string -- a literal or one that only arrives at run time -- supports `len`, indexing, `slice`, `reverse`, `enumerate`, `split(text, "")` and `find`/`index_of` counted in grapheme clusters, through the runtime's cluster engine: `src/runtime/text.rs` carries the class of every scalar (16-byte records generated at build time by probing the host's `unicode-segmentation`, Unicode 16 with GB9c, so no rule logic is written by hand) and one packed `next state << 1 | boundary` u16 row per reachable state, so `rt_cluster_walk` applies the rules and the value model's Myanmar overlay (an attaching mark never starts a cluster, and neither does the consonant after a virama). `rt_cluster_scan` returns each cluster's byte start, keeping the value model's ASCII fast path (one character per byte, so `
` is two), `rt_clusters_list` turns the offsets into a fresh list of arena strings, and the other operations are that list plus an existing list routine, which is why their panic texts match; an out-of-range read keeps the value model's `E049`, line included. A heterogeneous collection compiles, and an element read keeps the address of its `{ tag, word }` pair in the temporary: printing dispatches on the stored tag through `rt_print_dynamic`, a new literal copies the tag and word, `==`/`!=` use `rt_value_eq` on the two tags, a `for` loop reads each element the same way, and `pop`/`remove` answer a fresh pair built by `rt_pair_make` from the word and tag the runtime hands back. Arithmetic and ordering on one go to `rt_dyn_arith`/`rt_dyn_cmp` (the operator and the line travel in `rdi`/`r9`, the two tags and words on the stack, and the helper answers a fresh pair or a bool), `sum` to `rt_dyn_sum` and `sort` to `rt_dyn_sort`; a mismatched pair raises `E040`, `E042` or `E110` through `rt_raise_panic`, and `gen` jumps to the instruction's `target` when the error identity slot is set, so a clause for the code catches it. |
| `runtime` | The code linked into that executable: `write`/`exit` shims (`print.rs`, syscalls on Linux and `kernel32` on Windows), `rt_print_int` / `rt_print_bool` / `rt_print_str`, `rt_cmp_str` for lexicographic string comparison, `rt_concat_str` for joining two strings on the heap, `rt_sb_init`/`rt_sb_append`/`rt_sb_finish` for the growable string builder `join` appends to (its block doubles and copies, and the result is copied once into a string of the exact length), `rt_cluster_scan`/`rt_clusters_list`/`rt_find_str` for grapheme clusters (the class table and packed transition rows are generated at build time from `unicode-segmentation`'s rules, with the value model's Myanmar overlay), `rt_trim_str`/`rt_ws_len` for the whitespace `str::trim` removes (the set is emitted as byte comparisons generated from `char::is_whitespace`), `rt_upper_str`/`rt_upper_char` for `upper` and `rt_lower_str`/`rt_case_map` for `lower` (sorted records generated from `char::to_uppercase`/`char::to_lowercase`, searched by halving the range, with a two-walk size-then-copy; `lower` decides each capital sigma with `Final_Sigma`, tracking a word start and looking ahead over case-ignorable scalars, and its two property range tables `rt_range_has` searches are generated from the host's own `str::to_lowercase`), `rt_str_int` / `rt_str_bool` / `rt_str_float` for `str(x)` (the float one reuses the print formatter and copies its bytes into an arena string when a `.data` flag is set), `rt_sqrt_neg_int`/`rt_sqrt_neg_float` for a negative square root's `E111` (its sentence quotes the number, rendered by the int or float writer, and `rt_raise_panic` marks it as the pending error), `rt_raise_panic` for turning a run-time failure into a catchable one (the identity slot names the code, the payload its sentence, and no prefix, because a panic is not a named raise), `rt_panic_destructure_count` for a `[a, b] = value` whose items are counted only at run time (`E155`, line and both numbers) and `rt_panic_zero` for a compound `%=` by zero (a plain `/` or `%` needs no runtime routine: its `GuardZero` raises the code itself), and the collection runtime (`collections.rs`): a growable heap whose first chunk is a zeroed 256 KiB arena in the image, descriptor indexing/printing/reversing/popping/insertion/removal/sorting (`rt_reverse_seq`, `rt_pop_seq`, `rt_insert_seq`, `rt_remove_seq`, `rt_sort_seq`, `rt_slice_seq`, `rt_contains_seq`, `rt_contains_dict`, `rt_contains_str`, `rt_join_seq`, `rt_split_str`, `rt_starts_str`, `rt_ends_str`, `rt_replace_str`, `rt_enumerate_seq`), `E049`/`E053` with the lowered line and the line-free variants a call site uses, and an honest `E177` exit when the system will not give the heap more memory. Values are one 64-bit word; a string is the address of `{ length, bytes }` in the constant pool, and a collection is a descriptor with explicit element tags. Since step 1 of the native plan, it also carries the socket layer (`net.rs`): `rt_net_startup` / `rt_net_listen` / `rt_net_accept` / `rt_net_recv` / `rt_net_send` / `rt_net_close` over `ws2_32.dll` on Windows and the `socket`/`bind`/`listen`/`accept`/`read`/`write`/`close` syscalls on Linux. Since step 4 `serve` reaches them: the listener, the accept loop and every send are the runtime's, and the layer's own unit test still builds a small program out of them, connects to it over TCP and compares the bytes that come back. Step 2 adds the HTTP/1.1 reader (`http.rs`): `rt_http_request` turns the bytes on a connection into a six-word record (method, path, query, body, headers, status), with `rt_http_find`, `rt_http_slice`, `rt_http_headers` and `rt_http_length` behind it, answering status `400` for a head it cannot read and `413` for a body larger than the buffer; the request object the `server` library hands a handler is assembled on top of that record in step 3. Step 3 adds that object (`request.rs`): `rt_server_request` builds the value model's `server-request` with both spellings of its seven fields, `rt_server_decode_range` / `rt_server_decode` undo percent escapes, `rt_server_query_pairs` splits and decodes a query, and `rt_server_dict_from_pairs` turns a parameter block into a dict; the routes a program registers are a build-time table (`backend/routes.rs`), checked with the value model's `E130` sentences and read by `serve`. Step 4 adds the serving loop (`serve.rs`): `rt_serve` listens, accepts, parses, matches a route, builds the request object, dispatches, writes the response and logs the value model's line, one connection at a time; `rt_serve_write` writes `stdlib::server::response_head`'s head and body (with `HEAD` keeping the length and dropping the body), `rt_serve_answer` reads a handler's answer the way `server_response_of` does, `rt_serve_allow` builds the sorted `Allow` from the table, and `rt_route_match` matches a pattern the way `match_route` does. The two facts only the program knows are generated in `backend/x86_64/dispatch.rs`: `native_match` names the route (literal paths before patterns) and `native_dispatch` calls its compiled handler. A route's handler has its first parameter typed as that request object, so `req ၏ path` and `req ၏ path_params["id"]` are text (and the two parameter dicts and the headers are dicts of text) instead of dynamic pairs -- `learn_instruction`'s `Field` arm knows the seven field names, and the generator takes a typed field's word out of the pair `rt_obj_get` answers; a field the object does not carry stays dynamic and is refused with `E177`. Step 5 adds the HTTP client: `backend/request_url.rs` reads the URL written where the call is -- `http://` only, a dotted IPv4 address only -- and builds the request line (`GET <target> HTTP/1.1`, `Host:`, `Connection: close`) and the sixteen-byte `sockaddr_in` before the program runs, so a URL known only at run time is refused with `E177` and a `https://` URL or a DNS name with the same code, naming what to write instead; the URL checks themselves are `stdlib::request::check_url`, so a build reports the value model's own `E079`. `runtime/request_client.rs`'s `rt_http_get` connects through `rt_net_connect` (`net.rs`: `connect` from `ws2_32.dll`, the `connect` syscall on Linux), sends that request, reads until the server closes the connection, splits the status out of the head and the body out of what follows it, and builds the value model's `request-response` object with `rt_obj_new`/`rt_obj_set` -- `အခြေအနေကုဒ်`, `အကြောင်းအရာ` and `အောင်မြင်မှု` (true below 400), the same field names the interpreter uses. A network failure becomes the pending `E080` through `rt_raise_panic`, so a `try` clause catches what an interpreted run reports; `Content-Length`/chunked bodies are not decoded, an answer over 32 KiB fails, and there is no time limit. Step 6 adds the `App` window (`app.rs`): `rt_app_screen` registers the class and creates the window (`RegisterClassExW`/`CreateWindowExW` from `user32.dll`), `rt_app_label`/`rt_app_button` create the `STATIC`/`BUTTON` controls Windows paints itself (so `gdi32` is not imported) and answer the value model's handle objects, `rt_app_utf16` converts text with `MultiByteToWideChar`, `rt_app_run` shows the window and runs `GetMessageW`'s loop, `rt_app_close` posts `WM_CLOSE`, and `rt_app_wndproc` answers a click through `native_app_click` (`backend/app.rs`), which binds each button's callback name to its compiled function (`100 + its index`) and stops the loop when one leaves a run-time failure pending; a program owns one window, and Linux refuses the library with `E177`. |
| `cli` | Every command, plus the terminal `ui` and `progress` helpers. |

## Native calling convention

Compiled programs may have any number of top-level `fn`s. `<main>` stays the
entry point and must take no parameters; it is emitted first, so its offset is
the image's entry point. Inside a call, the caller and the callee agree on:

| | |
| --- | --- |
| Arguments | The first six travel in `rdi`, `rsi`, `rdx`, `rcx`, `r8`, `r9`, in order. A function with more than six parameters, or a call with more than six arguments, is refused with `E177`. |
| Order of evaluation | Arguments are evaluated left to right, the order the language defines. Each result is stored in a scratch area the caller reserves (rounded to 16 bytes) and only then loaded into the argument registers, so a call nested inside an argument cannot disturb the registers still to be filled. |
| Result | `rax`. A function that returns nothing leaves whatever `return` last stored there; callers only read `rax` when the callee returns a value, which the analysis checks. |
| Callee-saved | `rbp` only: the prologue pushes it and the epilogue is `leave; ret`. Every other register is caller-saved, so the generated code keeps every live value in a frame slot and never relies on a register across a call. |
| Frame | One 64-bit slot per parameter, binding and temporary, at `[rbp - 8 * (n + 1)]`; the frame size is `align16(8 * slots)`, at least 16. Parameters are stored into their slots by the prologue. |
| Stack alignment | `rsp` is 16-byte aligned before every `call`: the prologue's `push rbp` plus a frame of a multiple of 16 keeps every deeper call aligned, and the scratch area is a multiple of 16 too. |
| Teardown | The callee restores `rsp` and `rbp` itself (`leave`); arguments live in registers, so the caller has nothing to pop. |

A value is one 64-bit word: an `int` or a `bool` is its value, a string is the
address of `{ length: u64, bytes }` in the constant pool, and a `float` is the
raw `f64` bit pattern, so the calling convention does not change for it -- the
same registers and slots carry a float, and arithmetic moves the word into
`xmm0`/`xmm1` with `movq` and back with `movq` before storing. `+ - *` on two
ints stays in general-purpose registers; `+ - * /` with a float on either side
(and `/` even for two ints, which the value model computes as a division of
doubles) runs on SSE (`cvtsi2sd` promotes an int operand, `addsd`, `subsd`,
`mulsd`, `divsd`), and both operands are promoted before the operation. Float
comparisons use `ucomisd`; the unordered (NaN) case is branched first, and
`==`/`!=` keep the value model's structural rule -- an int and a float are
never equal, and `-0.0 != 0.0` -- while ordering promotes a mixed pair.

Every `/` and `%` is preceded by `MirInst::GuardZero`, which checks its divisor
before the operation runs: an int divisor against zero, a float one against
`ucomisd` zero with the unordered (NaN) case skipped first. A zero divisor
raises the value model's code -- `E036` for two ints and `E037` with a float in
it for `/`, `E038` and `E039` likewise for `%` -- as a *raise*, so it travels
the same unwinding path: the identity slot holds the code, the payload is the
exact message including the operator's line, no prefix is set, and the check
jumps to the innermost enclosing handler (or the function's escape). So
`E036 ကို ဖမ်းပါ။` and `E ကို ဖမ်းပါ။` catch it, the clause binds the code
rather than a message, a `finally` runs, and an uncaught one prints the
interpreter's stderr line and exits 1. Keeping the check out of the arithmetic
itself also means the hardware never traps or produces an infinity. `%` of two
ints is the value model's Euclidean int remainder; a `%` with a float on either
side promotes both operands and calls the runtime's `rt_rem_float`, which
computes the same `rem_euclid` with the x87 `fprem` (repeating while C2 reports
an incomplete reduction, then adding `|divisor|` to a negative result), because
SSE has no remainder instruction. A compound remainder assignment (`x %= 0`)
has no guard of its own and keeps the older `rt_panic_zero`, which exits 1 with
`E038` and no line. Float
parameters, returns and locals are one word like any other,
and a float result comes back in `rax` as its bits.

A raise (`ပစ်ပါ` / `throw`) and its `try/catch` clause are part of the slice.
A pending error lives in three slots of the data section -- its identity, the
`E178 လိုင်း ...` prefix and the message -- so the `check_error` emitted after
every call can unwind it out of a callee into the caller; the identity slot is
the flag, non-zero for a raise and for a run-time panic alike. The clause is
chosen by comparing the identity (interned strings make that a pointer
compare), `E178` selects a raise only (a panic has no prefix), and `E` takes
anything; a clause that does not match runs its `finally` before passing the
error on, and a matched one clears it before running its body. What a clause
binds is a raise's message, or the code of a run-time panic (`E036`). The
message of a raise must be a string. A clause may name one of the value model's
own codes only when the program can actually produce it -- `E036`/`E037` when it
divides, `E038`/`E039` when it takes a remainder -- because a clause for a code
this program never raises could never match. A `break`, `continue` or `return`
that would leave a `finally` without running it is refused with `E177`.
`<main>` reports an error nothing caught through `rt_report_error`: the
interpreter's exact stderr line, then exit 1.

A failed `akk build` also leaves a diagnostics file holding the static
warnings the program has and the error that stopped the build:
`<file_name>_info.akop` beside the source for `akk build <file>`, and
`<output>_info.akop` beside the executable in `out_dir` for the project
build. A successful build writes only the executable and removes an info file
an earlier failed build left; both paths write the same format.

Printing a float is the value model's formatting, computed without floating
point: the runtime turns the exact binary value into decimal digits in a
base-10 bignum (`m * 5^-e` or `m * 2^e` depending on the exponent's sign), then
works out whether the value is integral (print the exact digits and `.0`, the
`{:.1}` form) or not, and in the latter case finds the shortest digit string
that round-trips to the same bits by testing candidate lengths 1..17 against
the rounding interval `(2m-1, 2m+1) * 2^(e-1)` with round-half-to-even. The
result is positional with no exponent (`0.0000001`), plus `inf`/`-inf`/`NaN`
and `-0.0`, exactly as the value model spells them.

The backend works out whether each temporary and binding is an int, float,
bool or string across the whole program (a call teaches its callee's parameter
kinds and its result kind, in both directions, until nothing changes) and
refuses with `E177` rather than guessing when a kind cannot be settled. A
collection's contents are typed by a shape: a list or set has one element
shape, a dict one value shape, and a tuple one shape per position, so an
`enumerate` pair's int index and string value are both settled. Once
that fixpoint settles, anything still unlabelled in a numeric position is
`int` -- that is what a bare `a + b` means -- which is then fed back through
another round so the rest of the program can learn from it. A builtin's result
is never defaulted: `abs` keeps its argument's kind and `min`/`max` keep the
one kind their candidates share, so their kinds settle only once the arguments
do (which is why `fn low(a, b) { return min(a, b) }` learns float from a float
call site); `floor`/`ceil`/`round` always produce an `int`, whatever number
they are given.

## Scaffolding

These modules exist so the planned pipeline has a fixed shape. They compile
only where `src/main.rs` declares them, and none of them affects how a program
runs today.

| Module | Status |
| --- | --- |
| `types` per-type folders | `types/{int,uint,float,...}/` hold design notes only (`ops`, `lower`, `error`). The `Type` enum itself is real and used by the IR. |
| `opt` per-pass files | `inline.rs` is not written yet; `const_fold.rs`, `dce.rs` and the string lowering in `strings.rs` are. |
| `backend::x86_64::aarch64` | Not written: only x86-64 is a target today. |
| `backend::object::macho` | Planned: a note only; macOS needs an aarch64 backend first. |
| `runtime` allocation and collection kinds | There is no GC: strings and collections come from a growable heap
(`src/runtime/heap.rs`), the image's 256 KiB chunk plus whatever the
operating system hands out, with size-class free lists and a documented
`E177` when it will not grow. Only the `join` builder's scratch block is
freed, because every other allocation is a value in its own right. A heterogeneous collection is compiled and a read of one of its elements keeps its tag at run time (see the backend row); the collection kinds outside the slice are refused. A `null` is its own kind: it prints, it is equal to another `null`, and arithmetic, an order or `len` on it compiles into the value model's `E040`, `E042` or `E110` raised at run time, with the line for the first two. |
| `sema::infer`, `sema::error` | Planned: type inference and typed diagnostics. The language is dynamically typed. |
| `diagnostics::span`, `diagnostics::render` | Planned: spans with columns and a single renderer. Messages currently carry a line and are formatted where they are produced. |

`backend` and `runtime` are declared in `src/main.rs` and hold real code: the
rows above are what is still missing inside them.

## Tests

- Unit tests live beside the code they test (`#[cfg(test)] mod tests`).
- `tests/cli.rs`, `tests/cli_project.rs` and `tests/build.rs` drive the built
  `akk` binary end to end; fixtures are under `tests/fixtures/`.
- `tests/native/main.rs` builds the programs in `tests/native/fixtures/` with
  `akk build`, runs the executables, and compares their stdout and exit status
  with the value model's -- twice each, with and without `--no-opt`. The
  fixtures cover arithmetic, branches, strings, calls through a two-argument
  function, self-recursion (`factorial`, `fib`), mutual recursion, a frame with
  several locals and prints around calls, arguments that are themselves
  calls, float literals and their exact spelling (`0.30000000000000004`), true
  division and mixed int/float arithmetic, float ordering and equality, floats
  through parameters and returns, string equality and ordering (including a
  proper prefix), a list grown with `push`/`append` (inside a `while` loop too,
  with a second binding keeping its own contents) and reversed with `reverse`
  (in place for a variable, as a value for a tuple and a literal),   `pop`, `insert`, `remove` and a stable `sort` over
  ints, floats and strings (with a dropped result still changing the list),
  `switch` over ints, strings, floats and bools (a default written first, only
  the first match, case expressions evaluated in written order, no
  fall-through, a `break` that stops the switch and not its loop, a `continue`
  that reaches that loop, and the Myanmar spelling), destructuring a list, a
  tuple (one kind per position), names that already exist, a collection from a
  call, a tuple returned through a binding, a nested list read through one of
  the names and the Myanmar spelling (with a count only known at run time
  pinned to the value model's `E155`, line included), `str()` over ints, floats,
  bools and strings and `{…}` interpolation (with an escaped brace pair and a
  parameter filled by a string and by an int call site),   `sum` over a list, tuple, set and a parameter (int and float elements, an
  int list that saturates) and `keys` printed, indexed and iterated, a
  heterogeneous collection printed, counted, compared, widened by a store and
  a `push`, a nested widening, a set with a run-time member and a dict with a
  run-time key, `values()`/`entries()` printed, counted, indexed, iterated and
  read through a string-valued dict's entry or a list-valued dict's nested
  shape,
  that a zero divisor is catchable there exactly like a raise (a named code and
  `E` both take it, the clause binds the code, a matching clause still runs its
  `finally`, `E178` takes no panic, and an uncaught one prints the
  interpreter's line and exits 1), and the
  numeric builtins `abs`/`min`/`max` over ints and
  floats, including a float `min` reached through a function's parameters,
  `floor`/`ceil`/`round` over positives, negatives, exact halves, an int
  argument, an int beyond 2^53 and a call through a parameter, `sqrt` over an
  int, a float, `-0.0`, a nested root and a call through a parameter (with a
  negative value's `E111` pinned for an int, a float and a parameter), `null`
  printed and printed as text while staying equal only to another `null` (its
  zero word is a float `0.0`'s too, so the kinds answer, not the words), a
  lambda and a named function kept as values and called through a binding
  (`lambda_value`, `lambda_arg` and `functions`),
  raising and
  catching (an identity clause, `E178`, `E`, and a raise from inside a function
  that crosses a clause which does not match it). It also checks
  that `%` by zero, a float remainder by zero and a float division by zero
  panic with the value model's `E038`, `E039` and `E037`, that an uncaught
  raise writes the value model's exact
  `E178` line (line number, identity and message) and exits 1,   that a builtin
  misused with the wrong kind or arity is
  refused with the value model's `E110` (including the `sqrt` arity and
  non-number, the `push`, `reverse`,
  `insert`, `sort`, `slice`, `contains`, `join`, `split`, `starts_with`,
  `ends_with`, `replace` and `enumerate` arities, a `slice` of a dict, a
  `contains` of an int or of text for an int, a `join` of a dict, a `split` of
  an int, a `starts_with` of an int, a `replace` of an int and an `enumerate`
  of a dict), and that the
  constructs outside the slice
  (a read of a heterogeneous element, iteration over one, `pop` over one, a
  `contains` whose value or needle is only known at run time, a `split` with
  an empty separator, a
  `starts_with` whose part is only known at run time, a `replace` whose piece
  is only known at run time, a `trim` of an int,
  `enumerate` of a string or of a run-time value,
  `len`/index/iteration/slice over a run-time string, two call sites that disagree
  over one parameter's shape, `min` mixing an int and a float, a closure, a
  class and a catch clause for a code the compiled program cannot produce) are
  refused by
  `E177` in both build modes without
  leaving a file behind, while the interpreter runs each of them. It also grows the heap past the image's
  256 KiB chunk -- a 16400-item and a 40000-item literal print what the
  interpreter prints, and 6000 `join`s reuse the blocks the builder gave
  back -- a negative square root's `E111` and an empty `pop`'s `E110` are taken
  by a clause, and it pins the one native limit that only shows at run time: a
  separator that is empty only when the program runs ends with a documented
  `E177` and exit 1, while a set or dict literal with a run-time member or
  key rebuilt thousands of times allocates one descriptor per evaluation
  and finishes normally. It needs an x86-64 host to mean anything, and skips elsewhere.

`benchmarks/` does not exist yet: no harness is checked in.

```sh
cargo build
cargo test --all-targets
```
