# Changelog

## 3.1.18

### Added

- Native backend: a store through a dynamic base with a dynamic key now handles
  the key by its tag: text stores into a dict, int and integral float become a
  sequence position, and another tag raises `E185` for a dict or `E048` for a
  sequence or set, each catchable with the base unchanged.
- Native backend: a method without a `self` parameter now compiles through a
  dynamic receiver; the dispatcher calls it by its class name with the call's
  own arguments, raises `E033` with the passed count for a wrong count, and
  `E031` for a class without the method.
- Native backend: comparing two settled values of different kinds compiles;
  equality answers false (true for `!=`) and ordering raises `E042` with the
  statement line and both kind names.
- Native backend: `min`/`max` with a settled non-number candidate and the
  numeric builtins `abs`, `floor`, `ceil`, `round` and `sqrt` with a settled
  non-number argument now compile and raise `E110` at run time with the call
  line and kind name.
- Native backend: a call to a user function with the wrong argument count now
  compiles and raises `E033` at run time with the call line, routine name and
  both counts; arguments are evaluated first and default parameters still fill
  a valid call.
- Native fixtures for the above (`dynamic_nested_store`, `dynamic_method_no_self`,
  `compare_mixed_kinds`, `minmax_nonnumber_error`, `numeric_builtin_kind_error`,
  `call_arity_error`) with matching `tests/native/main.rs` cases, `unsupported.md`
  bullets and updated `README.md` / `knowledge.md`.

### Changed

- `akk --version` reports `3.1.18`.

### Tests

- `cargo build --bin akk` passed.
- `cargo test --bin akk`: 304 passed.
- New fixtures checked with `akk`, `akk build` and `akk build --no-opt`.

## 3.1.17

### Added

- Native backend: wrong-kind operations on settled values and dynamic collection
  operations now compile and raise canonical catchable runtime errors: non-bool
  conditions (`E043`), unary `!`/`-` (`E043`/`E040`), wrong call arity through
  function values and class constructors/methods (`E033`), non-variable
  `push`/`pop`/`insert`/`remove`/`sort` receivers (`E110`), `sort` on any list
  element shape (`E110`), non-text `file` paths (`E144`), `json.parse` inputs
  (`E129`), route paths (`E130`) and request URLs (`E079`).
- Non-text dict key handling: dict literal keys raise `E185`; dict index reads
  raise `E053` and writes raise `E185` at run time with the statement line and
  catchable code; `json.get` with a non-text key answers the default; dynamic
  value stores into collections widen the element shape to mixed.
- `file.write`/`file.append` of any value spells it with display rules.
- Native fixtures for the above, with matching `tests/native/main.rs` cases,
  `unsupported.md` bullets and updated `README.md` / `knowledge.md`.

### Changed

- `akk --version` reports `3.1.17`.

### Tests

- `cargo build --bin akk` passed.
- `cargo test --bin akk`: 304 passed.
- New fixtures checked with `akk`, `akk build` and `akk build --no-opt`.

## 3.1.16

### Added

- Native backend: wrong-kind operations on settled values now compile and raise
  the value model's canonical runtime error at the statement or call line,
  catchable by a clause: wrong index operands in index reads/writes, `slice`,
  `insert` and `remove` raise `E048`; `len()` of an int, float, bool or function
  value raises `E110`; iterating a bool, null or function value raises `E045`;
  ordering a bool (or a bool against another kind) raises `E042`.
- Native fixtures `index_object_error`, `index_noncollection_error`,
  `len_noncollection_error`, `iter_noncollection_error` and `order_bool_error`,
  with matching `tests/native/main.rs` cases and `unsupported.md` bullets.
- Project knowledge file `knowledge.md`.

### Changed

- `akk --version` reports `3.1.16`.

## 3.1.15

### Added

- Cross-compilation `--target <triple>` / `--target=<triple>` for `akk build`
  (file and project). `backend_for` selects by triple and refuses unknown
  triples with `E177`. Output suffix follows the target. A non-host target
  prints `Cross-compiled for ...; this host (...) cannot run the result.` and
  still writes the file. Tests: 2 new CLI cases.
- macOS / Mach-O support: complete `MH_EXECUTE` writer in
  `src/backend/object/macho.rs`, `x86_64-apple-darwin` in `backends()`,
  Darwin syscalls in the runtime (read/write/exit/mmap/gettimeofday/select),
  and `E177` refusals for `App`, `file`, `request`, `server` and HTTP get.
- Windows console UTF-8: `rt_console_init` sets `SetConsoleOutputCP`/
  `SetConsoleCP` to 65001 on Windows; Linux emits none of it.

### Tests

- `cargo test --bin akk`: 285 passed.
- `cargo test --test cli`: 11 passed.
- `cargo test --test build`: 42 passed.


## 3.1.14

### Added

- TS-1 type model and annotations: `Type` is now a recursive model with
  primitive, collection (`List<T>`, `Tuple<...>`, `Set<T>`, `Dict<K,V>`,
  `Table`), function, `Option<T>`, `Result<T,E>`, `Dynamic` and `Named` types,
  readable and writable in Myanmar and `eng` spellings. Optional annotations
  parse on variables, function parameters and returns, class constructor
  parameters and lambdas (`src/frontend/parser/ty.rs`). Other annotations are
  recorded for now; TS-2 will check them. Untyped programs and the existing
  `E101`/`E103` rules do not change.
- `tests/fixtures/type_annotations.akk` and its CLI case.
- Backend pipeline B-2..B-9: `TargetTriple`; expanded `Backend` trait
  (`name`, `triple`, `image`, `executable`) with `backends()`/`host()`;
  `Pass` trait pipeline (`LowerStrings` -> `Analyze` -> `Optimize`); x86-64
  split into `inst.rs`, `sel.rs`, `regalloc.rs` and `encode.rs`;
  `ObjectWriter` trait with `writer(target)`; `Linker` trait with
  `linker(target)`; registered `aarch64` target skeleton that refuses every
  program with `E177`.
- `Backend.md` (backend and interop plan), `type_plan.md` (TS-1 done).

### Changed

- `akk --version` reports `3.1.14`.

## 3.1.13

### Added

- Arguments-first calls through a library or class:
  `<arg> ကို <lib or class> ၏ <fn>။` and
  `<var> အတွက် <arg> ကို <lib or class> ၏ <fn>။`. They lower to
  `LibCall` / `LibCallAssign`, the same nodes as
  `<lib or class> ၏ <arg> ကို <fn>။`.
- If-structure diagnostics: `E097` (`ဖြစ်ရင်` with no condition before it),
  `E098` (else with no earlier condition branch), and `E099` (another branch
  after else). All problems are reported one per line in line order, with line
  numbers in Myanmar digits; errors stop the program before it runs.
- `W009`: warning for an if branch with no command, reported on the branch's
  header line. The program still runs after the warning prints.

### Changed

- Myanmar if-chains: a later `(condition) ဖြစ်ရင်` or `(condition) မဖြစ်ရင်`
  branch after the first branch is an else-if without `အခြား`. A bare
  `မဖြစ်ရင်` line stays the else branch, and the explicit `အခြား` /
  `သို့မဟုတ်` spelling still works.
- `akk --version` reports `3.1.13`.

## 3.1.12

### Added

- Linux `App` (N4-2): `App.label` and `App.button` are drawn on the raw-X11
  window, a `ButtonRelease` inside a button runs its compiled callback
  (`native_app_click`), `App.set` changes a label and redraws it at once, and
  `App.title` on a running window re-sends `WM_NAME`. The window asks for
  `ExposureMask | ButtonReleaseMask`; `Expose` redraws every widget.
- `tests/app/x11check.py` checks the button pixel with `XGetImage` (the
  button is `0xC8C8C8`, the background `0xFFFFFF`). Checks that need a later
  step print `skip`.

### Fixed

- Linux `App`: the screen width and height no longer overwrite the window
  size (`App.screen` 320x200 opened as 800x600).
- Linux `App`: graphics-context and font ids now fall inside the client's X
  resource range (`base + n*4`); they were `1,2,3,4` and drew nothing
  (`BadIDChoice`).
- Linux `App`: the text graphics context carries `GCFont`, because
  `ImageText8` reads the font from the GC.

### Limits

- Linux `App` still refuses `input`, `textarea`, `checkbox`, `get`, `move`,
  `size`, `show`, `hide`, `enable`, `disable` and the later widgets with
  `E177` (N4-2b, N4-3..N4-5). The core X font is 8-bit, so captions are Latin
  only.

## 3.1.11

### Added

- The native backend compiles the constructs `plan.md` listed as refused:
  `str` of a value read out of a mixed collection; `pin` reassignment as the
  run-time `E104`; a library alias statement (`ကျပန်း အဖြစ် r2။`) with no
  `use` line; `print`/`str` of a function value (a named function writes its
  name, a lambda `<fn>`); iterating a mixed collection, `==`/`!=` on its
  elements and `pop`/`remove` from it; arithmetic, ordering, `sum` and `sort`
  over mixed elements with the value model's `E040`/`E042`/`E110` at run
  time; `null` in arithmetic, ordering and `len` as run-time `E040`/`E042`/
  `E110`.
- More statements and expressions compile: `wait`, function aliases, the HTTP
  POST statement, `xs[i] += n`, `(x သည် <type>)`, a loop used as a value and
  `break <value>`, `map`/`filter`/`reduce` (also `ပြောင်းလဲ`/`စစ်ထုတ်`/
  `စုစည်း`), `input`/`မေးပါ။`, lambdas that capture a binding (by copy),
  nested writes (`g[0][1] = v`) with each index evaluated once,
  `{အတု <field>}` in a constructor, and `break`/`continue`/`return` that run
  the enclosing `finally` blocks first.
- Default parameter values are filled at a named call in a native build, and
  each default is evaluated in the call's frame, so it can read the
  parameters before it.
- A wrong argument count is refused at build time with `E177` for a
  constructor, a plain function, a class method (`Point.twice(p)`) and a
  method call through an object (`p.twice()`). The message gives both counts;
  a function with defaults says `at least R, at most N`.
- `request` sends `https://` URLs on Windows (constant or computed at run
  time) through WinHTTP (`winhttp.dll`), with the system trust store; a Linux
  build still refuses a constant `https://` URL with `E177` (naming TLS) and
  fails a run-time one with `E080`/`E081`.
- `min(null)`/`max(null)` raise the run-time `E110` (catchable), and a mixed
  value compared with `null` works with `==`/`!=` and raises line-bearing
  `E042` for ordering (N1).
- App callbacks (button, `on_key`, `every`) read top-level bindings: `App.run`
  builds a capture descriptor per callback and passes it in `r11` (N2).
- Linux resolves `request` host names at run time: a raw-syscall resolver
  checks `/etc/hosts`, reads the first `nameserver` in `/etc/resolv.conf`,
  falls back to `8.8.8.8`/`1.1.1.1`, and sends a UDP DNS A query (N3).
- Linux `App` spike (N4-1): `src/runtime/app_x11.rs` speaks raw X11 with
  syscalls only (connect to `/tmp/.X11-unix/X<n>`, setup, `CreateWindow`,
  `WM_NAME`, `MapWindow`, 32-byte event loop until a `ClientMessage`).
  Only `screen`, `title`, `label`, `button`, `set`, `close` and `run`
  compile on Linux; other `App.*` calls are `E177`. Widgets draw nothing,
  one window only, local `DISPLAY=:N` only. `tests/app/x11check.py
  window_close` passes under `Xvfb`.
- Native fixtures and build tests for every case above.

### Fixed

- `build_is_current` treated a source with the same modification time as the
  output as current, so a quick edit in the same clock tick could run the
  stale executable; it now rebuilds on a tie.
- The `legacy_bundle` test helper now sets mode 755 on Unix so the legacy
  bundle tests run on Linux.

### Changed

- `akk --version` reports `3.1.11`.

## 3.1.10

### Changed

- The version is `3.1.10`, no longer an `alpha`: `akk` compiles and runs
  `.akk` programs as native machine code (`akk build`, `akk <file>`), and the
  bytecode VM was removed in `3.1.9-alpha.16`.
- `akk --version` reports `3.1.10`.

### Added

- Regression test `a_runtime_parsed_json_tree_is_read_at_run_time`
  (`tests/native/fixtures/json_runtime_get.akk`).

### Fixed

- A JSON tree parsed at run time and read with `json.get` left the `default`
  on the stack when the key was found, so the native program crashed with a
  segmentation fault (exit 139) after printing correct output.
- Importing `json` and calling the other spelling (`ဂျေဆန် ၏ …`) was refused
  with `E177` ("not imported"); both spellings now reach the one import.

## 3.1.9-alpha.14

### Added

- The App (GUI) library has native widgets beyond `label` and `button`:
  `input` and `textarea` (`EDIT`, the latter multiline) and `checkbox`
  (`BUTTON`, auto checkbox). A handle is kept in a 56-byte record table
  (64 slots), and one `rt_app_widget` routine (kind 1-5) builds every widget.
- `App.get` returns the text of an input/textarea or `မှန်`/`မှား` for a
  checkbox as a dynamic value, so printing and `ရေးပါ` work on it. `App.set`
  takes text, a number or a boolean.
- `move`, `size` (native `resize`), `show`, `hide`, `enable` and `disable`
  move, resize and enable or disable a widget window.
- `tests/app/probe_values.akk` writes and reads its own widgets and prints
  `Aung`, `42`, `False`, `done`; `tests/app/appcheck.py` builds and runs it.
- `akk --version` reports `3.1.9-alpha.14`.

### Not yet

- `table`, `image`, `canvas`, `choice`, `listbox`, `items`, `cell`, `number`,
  `color`, `font`, `on_key`, `every` and `dialog` are still refused with
  `E177`.

## 3.1.9-alpha.13

### Added

- `ဂျေဆန် ၏ ဖတ်` reads text that is only known when the program runs: the
  native backend's own reader (strings with `\uXXXX` and surrogate pairs,
  numbers, arrays, objects keeping the first place and the last value of a
  duplicate key, depth 128) builds a dynamic value, and `len`, `value[key]`,
  printing, `ရေးပါ`/`လှပစွာ` and `ရယူ` work on it. A malformed text is `E132`
  with the reason and the offset; a constant text is still read at build time.
- `request.post(url, body)` compiles. The URL is a constant, like `request`'s
  `get` idiom; the body is written at run time as
  `Content-Type: application/x-www-form-urlencoded` with its byte length.
  `ပို့` is the Myanmar spelling, and the dot form `request.get(url)` compiles
  too. A failed request raises `E081` for `post` and `E080` for `get`; a URL
  known only at run time, a non-text body, `https://` and a host name are the
  documented `E177` refusals (there is no TLS stack or DNS resolver).

### Fixed

- A statement that starts with `<name> အတွက်` and is followed by an `if`
  block was read as one conditional-value declaration when the block's body
  ended with a Myanmar statement (`"ge" ကို ဖော်ပြပါ။`). The scan now refuses a
  condition that holds a `။`, so `<name> အတွက် <statement>။` and the following
  `အကယ်၍ ... ပြီး။` are two statements again (`E012` no longer reported on the
  earlier line). The `random` library cases and the `အချိန်`/`ဂျေဆန်` cases in
  `cargo test --test native` pass again.
- Two native tests whose reference was the removed interpreter now run their
  reference program with `akk --vm`. The run-time `ဂျေဆန် ၏ ဖတ်` case is now
  `json_parse_of_runtime_text_matches_the_vm`: the backend reads the text itself
  and the built program prints what the VM prints. `cargo test --test native`
  is 26 of 27; the remaining failure is the `closure` refusal case, where the
  VM itself reports `E032` for `inner` instead of accepting the program.
- `akk --version` reports `3.1.9-alpha.13`.

## 3.1.9-alpha.12

### Added

- Arguments-first function calls: `<arg1>, <arg2> ကို <fn>။` calls `<fn>` with
  the arguments written before the particle. It is the same call as
  `<fn> ကို လုပ်ရန် <arg1>, <arg2> ဖြင့်။` (and `<fn>(<arg1>, <arg2>);`), so
  only the parser changed: both the native backend and the bytecode VM get it
  from the same `Stmt::FuncCall` / `Stmt::FuncCallAssign` node. The assigning
  form puts `<var> အတွက်` in front: `<var> အတွက် <arg1>, <arg2> ကို <fn>။`. One
  argument needs no comma: `<arg> ကို <fn>။`. The verbs that already end a
  `... ကို <verb>။` sentence -- `ဖော်ပြပါ`, `ပြပါ`, `မေးပါ`, `ရပ်ပါ`, `ဆက်ပါ`,
  `လုပ်ပါ`, `လုပ်ရန်` and `ပစ်ပါ` -- are not function names there, so print,
  input, break, continue and raise sentences are unchanged.
- A function body's last expression is its value (no `return` needed): the
  example's `add` is `a + b` alone.

### Changed

- `akk build` writes compiled instructions, and `[build] mode` accepts only
  `"bytecode"`; `bundle` and `interpreter` are refused with `E147`, because
  the tree-walking interpreter they embedded source for is gone.
- `akk --version` reports `3.1.9-alpha.12`.

## 3.1.9-alpha.11

### Added

- A conditional value in a variable: `<name> အတွက် (<cond>) ဖြစ်ရင် <value>။` with
  `မဖြစ်ရင်` / `ဖြစ်ရင်` branches and their else-if chains. The chain becomes
  one if/elseif/else statement, so only the picked branch is evaluated, and a
  chain with no else keeps the name's previous value. `split_statements` reads
  the whole chain as one statement, so the `။` between its branches does not
  end it, and the statement after it is still a statement of its own.

### Changed

- `akk --version` reports `3.1.9-alpha.11`.

## 3.1.9-alpha.10

### Added

- The `App` library's window in compiled programs, step 6 of the native plan
  (`Step.md`): `App.screen`, `title`, `label`, `button`, `run` and `close` now
  build and run on Windows through `user32.dll` -- `RegisterClassExW` and
  `CreateWindowExW` for the window and its controls, `GetMessageW` /
  `TranslateMessage` / `DispatchMessageW` for the loop `App.run` blocks in,
  and `PostMessageW` / `PostQuitMessage` for a closing window
  (`runtime/app.rs`'s `rt_app_*` routines).
- A button's callback is bound at build time, by the name written where the
  button is made (`backend/app.rs`): `native_app_click` compares the control's
  id (`100 + the callback's index`) and calls the compiled function, and the
  window procedure ends the loop when that callback leaves a run-time failure
  pending, so `App.run`'s generated check reports it exactly as the
  interpreter hands a raising callback back.
- The handles are the interpreter's objects: `App-window {id, class:
  "window"}` and `App-widget {id, class: "widget", kind}`.
- `tests/app/appcheck.py` with `probe_app.akk`: the compiled probe is built
  and its button clicked headlessly -- `FindWindowW`, `FindWindowExW` for the
  `BUTTON` control, `GetDlgCtrlID`, then the system's own `WM_COMMAND`
  through `PostMessageW` -- and the check closes the window with `WM_CLOSE`
  and expects the callback's line, then `done`, exit 0. No mouse and no
  keyboard are used. `the_app_library_builds_a_window_program` (in
  `cargo test --test native`) builds the same probe and holds a button whose
  callback names no function to the `E177` refusal.

### Changed

- Linux refuses a program that uses `App` with `E177` before a byte is
  emitted (`x86_64::compile`), rather than linking a window that cannot
  exist. A compiled program owns **one window**: a second `App.screen` call
  prints a line and exits 1 where the interpreter opens a second window. The
  widgets are the system's `STATIC` and `BUTTON` controls, which Windows
  paints itself, so `gdi32` is not imported (the interpreter draws with
  `egui`); both differences are documented in `runtime/app.rs` and
  `Step.md`.
- The rest of the `App` library -- `get` / `set` / `number`, the other
  widgets, `on_key` / `every`, colours and fonts, the canvas and the dialogs
  -- is still refused function by function (`E177`), as is an argument whose
  kind is not settled.

## 3.1.9-alpha.9

### Added

- The `request` library's `get` in compiled programs, step 5 of the native
  plan (`Step.md`): a program that writes `request ၏ "http://127.0.0.1/path"`
  now sends that `GET` itself, over the socket layer step 1 put in place, and
  reads the answer back as the interpreter's `request-response` object --
  `အခြေအနေကုဒ်` (int), `အကြောင်းအရာ` (body) and `အောင်မြင်မှု` (true below
  400). `rt_net_connect` adds the connecting half of the socket layer for both
  targets (`ws2_32.dll`'s `connect` on Windows, the `connect` syscall on
  Linux).
- `backend/request_url.rs` reads the URL where the call is written and builds
  the request line and the `sockaddr_in` before the program runs, so
  `runtime/request_client.rs`'s `rt_http_get` only sends bytes and parses what
  comes back. The URL checks are the interpreter's own
  (`stdlib::request::check_url`), so a build reports the `E079` sentence a run
  reports.
- `tests/request/requestcheck.py` together with `probe_request.akk`: the same
  probe is interpreted and built, and the two runs must print identical lines
  for a `200` and a `404` (status, body, `အောင်မြင်မှု`). Its last request goes
  to a port nothing answers, so both engines stop with `E080` and exit 1 -- the
  network's failure path.

### Changed

- `https://` is still refused (no TLS stack is linked in), and so is a host
  name that would need a resolver: a compiled URL has to name a dotted IPv4
  address. Both refusals are `E177`, naming what to write instead
  (`tests/native/fixtures/request_https.akk`,
  `request_dynamic_refused.akk`). A URL computed at run time is refused by the
  middle end with the same `E177`, because the address and the request line
  are built before the program runs.
- The compiled client reads the answer until the server closes the connection
  (the request sends `Connection: close`), so `Content-Length` and chunked
  bodies are not decoded, an answer over 32 KiB fails with `E080`, and there is
  no time limit (the interpreter's client gives up after twenty seconds).
- `akk --version` reports `3.1.9-alpha.9`.

## 3.1.9-alpha.8

### Added

- A compiled handler can read the request object. A route names its handler, so
  the analyzer types that function's first parameter as the object
  `rt_server_request` builds, and `req ၏ <field>` as the kind that field holds:
  `method` / `path` / `query` / `body` (and `နည်းလမ်း` / `လမ်း` / `မေးခွန်း` /
  `ကိုယ်ထည်`) are text, and `headers` / `path_params` / `query_params` (and
  `ခေါင်းစီး` / `လမ်းအပိုင်း` / `မေးခွန်းအပိုင်း`) are dicts of text. So
  `"မင်္ဂလာပါ " + req ၏ လမ်း`, `req ၏ လမ်းအပိုင်း["id"]` and
  `"a=" + req ၏ မေးခွန်းအပိုင်း["a"]` compile and answer what they answer when
  interpreted, with no interpreter in the process. A typed field read takes its
  word out of the pair `rt_obj_get` answers (`backend/x86_64/gen.rs`), and its
  kind is what the route's answer is tagged with.
- `tests/server/nativecheck.py` now drives the compiled probes through the very
  request set the interpreter's driver uses: it imports `SHAPES` and
  `LOG_LINES` from `servercheck.py`, so both engines are held to one list of 21
  requests -- path parameters, two parameters, a literal path beating a pattern,
  a query, a body, a `405` with `Allow`, a redirect, JSON, a `HEAD`, a `500` --
  and their two spellings must answer alike. 42 requests, every check passing.

### Changed

- `tests/server/probe_native.akk` and `probe_native_eng.akk` are now the
  compiled twins of `probe_my.akk` and `probe_eng.akk` (same routes, handlers
  and bodies) instead of literal-answer stand-ins.
- A handler that reads the request object used to be refused with `E177`; it
  builds now. A field the object does not carry is still refused, because its
  kind is unknown (`tests/native/fixtures/server_field_refused.akk`).
- `akk --version` reports `3.1.9-alpha.8`.

## 3.1.9-alpha.7

### Added

- `serve` / `ဆောင်ရွက်` in compiled programs, step 4 of the native plan
  (`Step.md`): a `ဆာဗာ` program now starts a listener and answers over TCP with
  no interpreter in process. `src/runtime/serve.rs` owns the loop -- listen,
  accept, parse (step 2), match a route, build the request object (step 3), call
  the handler, write the response, log the line -- and only the two facts the
  program itself knows are generated, in `src/backend/x86_64/dispatch.rs`:
  `native_match(method, path)` answers the route index and its `path_params`
  (literal paths before patterns, in registration order, like the interpreter's
  `find_server_route`), and `native_dispatch(index, request)` calls that route's
  compiled function and answers its word and tag, or `0xFFFF` when a run-time
  failure is pending. The loop is emitted only for a program that calls `serve`.
- `rt_serve_write` writes a response the way `stdlib::server::response_head`
  does: the status line with the interpreter's reason phrases, `Content-Type`
  when it is not empty, `Content-Length` except for `204`/`304`, the program's
  own headers in their order, `Connection: close`, then the body -- which a
  `HEAD` answer drops while keeping the length. `rt_serve_answer` reads a
  handler's answer the way `server_response_of` does (nothing is an empty 200,
  text is a 200 body, a `server-response` carries its own status, body, type and
  headers, anything else is its display text at 200), `rt_serve_allow` builds
  the sorted `Allow` list straight from the route table (adding `HEAD` when
  `GET` is there), and `rt_route_match` matches a pattern the way `match_route`
  does, decoding each captured segment.
- `404` answers `no route: METHOD PATH` and `405` answers
  `method not allowed: … (allowed: …)` with the same log lines the interpreter
  writes (`server listening on port N`, `METHOD path -> status`,
  `bad request -> N`, `handler error: …`); a raising handler answers `500` with
  the pending error's text and the server keeps listening.
- `tests/server/nativecheck.py` with `probe_native.akk` (Myanmar spellings) and
  `probe_native_eng.akk` (english): each probe is built with `akk build`, the
  executable is started, and 21 requests are checked for status, body,
  `Content-Type`, `Allow`, `Location`, `HEAD`'s `Content-Length` and 23 log
  lines -- 42 requests, every check passing.
- `runtime::serve::writer_check`: three tests that build a program calling the
  writer and read what it sends (status, headers and body; `HEAD`; `204`).

### Changed

- A program that calls `serve` now builds and serves; `serve` was refused with
  `E177` before. `tests/server/servercheck.py` gained `--compiled`, which builds
  its probes and drives the executables the same way.
- `akk --version` reports `3.1.9-alpha.7`.

### Refused

- A handler that reads the request object (`req ၏ လမ်း`, `req ၏ လမ်းအပိုင်း`,
  `req ၏ ကိုယ်ထည်`, a query pair) is still refused with `E177`: the object is
  built at run time, and its fields have no compile-time kind, so the analyzer
  cannot type what a handler would do with them. Routes still match and reach
  the right handler; the handler just cannot look at what it captured yet.

## 3.1.9-alpha.6

### Added

- Route registrations in compiled programs, step 3 of the native plan
  (`Step.md`): `server.get` / `ရယူ`, `post` / `ပို့`, `put` / `အစားထိုး`,
  `delete` / `ဖျက်`, `patch` / `ပြင်ဆင်` and `route` / `လမ်းကြောင်း` are read out
  of the MIR into a build-time table (`src/backend/routes.rs`) and checked with
  the interpreter's `add_server_route` rules and sentences: a method in
  capitals, a path beginning with `/`, a handler the program defines, one name
  per placeholder, and no two routes with one shape -- a broken or duplicate
  route is the interpreter's `E130` with its line. A path, method or handler
  computed at run time is refused with `E177`, because a table built before the
  program runs cannot hold what is only known later. The checked table goes
  into the image's data -- a count, then each route's method, path, shape,
  handler and line, the strings as addresses -- and a registration emits no
  code, so a program that only registers routes answers byte for byte what it
  answers interpreted.
- `src/runtime/request.rs`, the `server-request` object a compiled handler will
  be handed: `rt_server_request` builds it from method, path, query, body,
  headers and the two parameter blocks, with both spellings of all seven fields
  in the interpreter's order; `rt_server_decode_range` / `rt_server_decode`
  undo `%XX` (and `+` as a space for query text), `rt_server_query_pairs`
  splits a query on `&` and `=` and decodes both sides, and
  `rt_server_dict_from_pairs` turns a parameter block into its dict. The
  step's check parses a real request over TCP and compares the object's `repr`
  with the interpreter's own `server_request_value`, so the field order, both
  spellings, the two dicts and the decoding are held to the engine a program
  runs on today.

### Changed

- A program that registers routes now builds (`route`, `get` and the rest were
  `E177` before); the Native slice of the `ဆာဗာ` README lists them.
- `akk --version` reports `3.1.9-alpha.6`.

### Refused

- `serve` / `ဆောင်ရွက်` stays refused with `E177`: a compiled executable has no
  dispatcher yet (step 4), so a listener with nothing to call would be half a
  server.

## 3.1.9-alpha.5

### Added

- The `server` / `ဆာဗာ` library's value half in compiled programs:
  `reply(status, body[, content_type])` / `အဖြေ`, `header(response, name,
  value)` / `ခေါင်းစီးထည့်` and `redirect(url[, status])` / `ပြန်ညွှန်း`.
  Each builds the interpreter's `server-response` object with both
  spellings of every field (`status`/`အခြေအနေကုဒ်`, `body`/`အကြောင်းအရာ`,
  `content_type`/`အမျိုးအစား`, `headers`/`ခေါင်းစီး`), so `print`, `str`,
  `{…}` and `response ၏ body` answer byte for byte what an interpreting run
  answers. A non-text body becomes its `display` text, `header` hands back a
  copy with one more header (a repeated name keeps its place and takes the
  new value), and `redirect` a bodyless response with `Location`. A status
  outside 100-599 (300-399 for a redirect) or a `header` of something that
  is not a response raises the interpreter's `E129` sentence with its line,
  catchable with `စမ်းရန်`/`ဖမ်းပါ` and exit 1 when it escapes.
- `src/runtime/server.rs`: `rt_server_reply`, `rt_server_redirect` and
  `rt_server_header`.
- `tests/server/servercheck.py` with `probe_my.akk` and `probe_eng.akk`: the
  cross-check the library README used to describe as missing. It sends 21
  request shapes in both spellings (42 requests) to two running probes and
  checks status, body, `Content-Type`, a handler's own header, `Allow`,
  `Location`, `HEAD`'s `Content-Length` and the server's log lines; the two
  probes must answer alike, so the spellings cannot drift apart.
- `server_values.akk` and `server_bad_status.akk` under `tests/fixtures/`,
  both marked `match` in `tests/parity/expectations.txt` (match 29, refuse
  32, fixtures 61). A `server_values` case in `tests/native/main.rs` (both
  optimiser modes), `server_values`/`server_bad_status` cases in
  `tests/cli.rs`, and a build-only
  `the_server_library_refuses_serving` test for the refused half.

### Added

- `src/runtime/net.rs`, step 1 of the native plan (`Step.md`): the socket
  layer a compiled `serve` will stand on. `rt_net_startup`, `rt_net_listen`,
  `rt_net_accept`, `rt_net_recv`, `rt_net_send` and `rt_net_close` go through
  `ws2_32.dll` (`WSAStartup`, `socket`, `bind`, `listen`, `accept`, `recv`,
  `send`, `closesocket`) on Windows and the
  `socket`/`bind`/`listen`/`accept`/`read`/`write`/`close` syscalls on Linux,
  so a compiled program still needs no libc. No language feature reaches them
  yet: `serve` stays refused with `E177` until the route table and dispatch
  land. The step's check builds a program out of these routines, runs it,
  connects over TCP and compares the bytes it echoes back; on this host the
  Linux path is compiled but not run.
- The PE writer now emits one import descriptor per DLL (`kernel32.dll` and
  `ws2_32.dll`), each with its own contiguous `FirstThunk` run. A descriptor
  is 20 bytes, so the old 40-byte spacing is gone -- with it, the loader read
  the first descriptor's second half as the terminator and left every later
  DLL unbound.

### Added

- `src/runtime/http.rs`, step 2 of the native plan (`Step.md`): the HTTP/1.1
  reader a compiled `serve` will call once a connection is accepted.
  `rt_http_request` reads the head up to `\r\n\r\n`, splits the request line
  into method, target and query, reads the body by `Content-Length` (case
  insensitive, decimal digits only) and answers a six-word record -- method,
  path, query, body, headers and a status -- where a status of `400` (a head
  or request line it cannot read) or `413` (a body larger than the buffer)
  comes back on its own with every string empty. Helpers `rt_http_find`,
  `rt_http_slice` (allocate and copy a byte range), `rt_http_headers` (drop
  the `\r` of every line, one `\n` per line, as the interpreter's request
  object carries them) and `rt_http_length`. The step's check builds a
  program out of these routines for each of four requests -- a GET with a
  query and a header, a POST with a `Content-Length` body, an unreadable
  request line, and a body larger than the buffer -- runs it, sends the
  request over TCP and compares the bytes it prints.

### Changed

- `ဆာဗာ` / `server` is accepted as an import (`E176` before) and
  `native_library_function` now answers `reply`, `header` and `redirect`,
  with one optional trailing argument for `reply` and `redirect`.

### Refused

- Route registration (`get`, `post`, `put`, `delete`, `patch`, `route`) and
  `serve` are refused with `E177`: a compiled program has no listening
  socket, and a runtime loop cannot call a compiled handler by name yet.
  That refusal keeps a program from silently starting a server that would
  never answer a request.

## 3.1.9-alpha.4

### Added

- Classes and objects in compiled programs: `ပုံသေ Point(x, y) သည် … ပြီး။`
  with its constructor (the class's first method), `အတု x သည် x ဖြစ်၏။`
  inside it, `p သည် Point(3, 4) ဖြစ်၏။`, and `p ၏ x` field reads, which
  answer a dynamic pair exactly as a heterogeneous collection's element does.
  An object is one four-word heap block (`tag`, class name, first field, last
  field) and its fields a linked list in the order the constructor set them,
  so `print`, `str(object)` and `{object}` interpolation all write the
  interpreter's `repr` (`Point {x: 3, y: 4}`, with a nested string quoted)
  byte for byte; that repr is built into a string once and reused by all
  three. A field the object does not hold raises the interpreter's `E082` and
  a field read off a value that is not an object raises its `E083`, both as
  catchable raises at the read's own `CheckError`, and an uncaught one keeps
  the interpreter's sentence, `လိုင်း N တွင်` clause and exit 1. Arithmetic on
  a field's dynamic value, calling a method by name, and putting an object in
  a collection or comparing one with `==` are refused with `E177` instead of
  guessed at.
- `objects.akk` and `object_errors.akk` under `tests/fixtures/`, both marked
  `match` in `tests/parity/expectations.txt` (match 27, refuse 32, fixtures
  59), plus an `objects` case in `tests/native/main.rs` (both optimiser
  modes) and `objects`/`object_errors` cases in `tests/cli.rs`.
- `src/runtime/object.rs`: `rt_obj_new`, `rt_obj_get`, `rt_obj_set`,
  `rt_obj_append_repr`, `rt_obj_to_str` and the two printers.

### Changed

- `src/backend/x86_64/mod.rs` gains `Kind::Object`; `MirInst::Field` and
  `MirInst::StoreField` are no longer refused, and `str` of an object is one
  more accepted argument.
- `rt_join_repr`, `rt_print_value` and `rt_print_dynamic` print an object's
  `repr` when one reaches them, so a collection holding one displays the same
  text.

## 3.1.9-alpha.3

### Added

- The `ကျပန်း` (random) library in compiled programs: `use ကျပန်း;` (or
  `နည်းပညာများ ကျပန်း ကို အသုံးပြုပါ။`) and the alias it names, with
  `ကျပန်း ၏ ကိန်း(min, max)` and `ကျပန်း ၏ တန်ဖိုး(xs)` drawn from the built
  program's own seeded generator. An empty range (`E064`) and an empty
  collection (`E091`) raise the interpreter's sentence and are catchable;
  `lib_call_forms` and `eng_lib` now match it (parity 21 -> 23 fixtures).
  Every other library is still refused at its `use`.
- Function values in compiled programs: a lambda or a function named
  without calling it can be stored, passed, returned and called through the
  binding (`f(1)`), a function body's last expression is its value, and
  `lambda_value`, `lambda_arg` and `functions` now match the interpreter
  (parity 18 -> 21 fixtures). A lambda that closes over a binding is refused
  with a reason: the interpreter keeps one shared environment, not a copy.
- `null` in compiled programs: a value of its own kind (`Kind::Null`) that
  `print`/`str` write as `null`, that is equal only to another `null`
  (`x == 0.0` stays `False`, although both words are zero), and that travels
  through collections, parameters and results. Arithmetic, ordering, a
  condition, `len` or a mixed-collection comparison involving `null` is
  refused with `E177` rather than guessed at.
- `a_null_value_prints_compares_and_travels` and
  `null_is_refused_where_the_language_has_no_meaning` in
  `tests/native/main.rs`.
- Run-time panics in compiled programs are raises, not exits: `sqrt` of a
  negative number raises the interpreter's `E111` and `pop` of an empty list
  raises `E110` (`rt_raise_panic` in `src/runtime/raise.rs`), so a `try` with a
  clause for that code takes it, binds the code and carries on, and a `finally`
  still runs. An uncaught one keeps the interpreter's sentence and exit 1.
- `runtime_errors_are_catchable` in `tests/native/main.rs`: a caught `E111` and
  `E110` in both optimiser modes, and the uncaught sentence, which differs from
  the interpreter's only by the `လိုင်း N တွင် ` clause a compiled call has no
  span for.

### Changed

- `eng_builtin` matches the interpreter instead of being refused: the catch
  clause for `E111` compiles now, so parity is 18 match / 40 refuse.

- A growable heap for the native runtime (`src/runtime/heap.rs`): the fixed
  256 KiB arena is now only the first chunk. `rt_alloc` hands out zeroed
  blocks of a size class from 16 bytes to 1 MiB, `rt_free` puts one back on its
  class's free list, and a chunk that fills is followed by another from the
  operating system (`mmap` on Linux, `VirtualAlloc` on Windows), the step
  doubling each time up to 64 MiB. A program is therefore bounded by memory,
  not by the image, and the only exhaustion path left is the system refusing
  that memory: `E177` on stderr and exit 1.
- `join`'s builder scratch is freed: `rt_sb_append` returns the block it
  replaces and `rt_sb_finish` returns the block it has copied out of, so a
  long run of `join`s reuses a handful of blocks.
- `rep stosb` in `src/backend/x86_64/encode.rs`, used to clear a payload, and
  `VirtualAlloc` in the Windows import table.
- `a_large_collection_grows_the_heap_past_the_image` and
  `the_heap_reuses_freed_builder_blocks` in `tests/native/main.rs` compare the
  compiled programs with the interpreter in both optimiser modes.

### Changed

- `the_collection_arena_reports_exhaustion_honestly` is gone: the 16400-item
  literal it built now runs and prints what the interpreter prints, and the
  same test also covers a literal past the first grown chunk.
- `src/runtime/collections.rs` no longer emits `rt_alloc`: allocation belongs
  to `src/runtime/heap.rs`, and `collections::emit` takes no arena offsets.
- `rt_items_range_int` keeps its 16384-element cap, now documented as keeping
  the descriptor size from wrapping instead of as an arena limit.

- Destructuring (`[a, b] = value`, also `(a, b) = value`) in compiled
  programs. The value is evaluated once, then each name takes its item in
  order: a list gives every name its element kind, and a tuple gives each name
  its own position's kind, so `[n, s] = (1, "x")` types both names. A name
  that already exists keeps its binding -- it is the interpreter's assignment,
  not a fresh declaration -- and a name read afterwards is typed from the item
  it was given.
- A count the build cannot know is checked when the program runs: the native
  runtime writes the interpreter's `E155` with the statement's line and both
  numbers and exits 1 (`rt_panic_destructure_count` in
  `src/runtime/collections.rs`). A value that is statically not a list or a
  tuple is the interpreter's `E154`, refused at build time; a tuple whose
  length is already known to disagree is its `E155`.
- `tests/native/fixtures/destructure.akk` compares both optimiser modes with
  the interpreter: a list, a tuple, names that already exist, a `?:` result,
  a parameter's collection, a tuple returned through a binding, a nested list
  read through one of the names, mixed int/string tuple positions and the
  Myanmar spelling. `destructure_count.akk` pins the run-time `E155` message
  byte for byte (line included; the interpreter then adds a caret block
  quoting the source, which a compiled program does not print because it
  carries no source text at run time), and the analyzer's `E154`/`E155`
  refusals have unit tests.

### Changed

- Version bumped to `3.1.9-alpha.3`.
- The `destructure_forms` parity fixture now matches instead of being refused
  by the IR (`E176`): destructuring is lowered to a MIR instruction of its own
  (`MirInst::Destructure`) rather than an opaque statement.
- `E154`/`E155` moved to `src/shared/errors.rs`, so the interpreter, the VM
  and the native build spell a destructuring failure the same way.
- Constant folding records every name a destructuring writes, so `x = 0;`
  before `[x, y] = ...` no longer folds a later read of `x` to its old value.

## 3.1.8-alpha.3

### Added

- `join(xs, sep)` in compiled programs now accepts a collection of
  collections. An element that is itself a list, tuple, set or dict is spelled
  with the interpreter's printed form -- brackets, strings quoted inside the
  collection, `, ` between elements and `key: value` for a dict -- so
  `join([[1, 2], [3]], ";")` is `[1, 2];[3]`, `join([(1, 2), (3, 4)], " / ")`
  is `(1, 2) / (3, 4)` and a dict element keeps its `{"a": 1}` form. A
  heterogeneous collection joins too: each element is spelled by its stored tag.
- A string builder in the native runtime (`rt_sb_init`, `rt_sb_append`,
  `rt_sb_finish` in `src/runtime/string.rs`): a block in the collection arena
  that doubles and copies when full, and copies once more into a string of the
  exact length at the end. `join` uses it, so building a long result no longer
  allocates a fresh string per piece (the old `rt_concat_str` chain was
  quadratic), and a run that outgrows the 256 KiB arena still reports the
  documented `E177` and exits 1.
- `tests/native/fixtures/join_split.akk` gains nested joins in both optimiser
  modes: lists of lists, tuples, sets and dicts, floats and bools, an empty
  nested collection and a three-level list.

### Changed

- Version bumped to `3.1.8-alpha.3`.
- The `join_of_collections` `E177` refusal is gone, and with it the last
  run-time-only `E177` limit other than arena exhaustion: the
  `native_only_limits_end_with_a_documented_e177` test is removed because the
  program it built now runs and prints the interpreter's answer.

## 3.1.7-alpha.3

### Added

- `lower(text)` in compiled programs: the text with every scalar replaced by
  its Unicode lowercase mapping, which is the interpreter's
  `str::to_lowercase`, including the one contextual rule Unicode's case data
  has. A word-final capital sigma becomes a final sigma (`ΑΣ` is `ας`) and one
  inside a word stays `σ` (`ΑΣΑ` is `ασα`), decided from the text around it: a
  cased scalar before it, case-ignorable scalars in between, and no cased
  scalar after the ignorables. So `1Σ` is `1σ`, a sigma followed only by a
  combining mark still ends the word, and `ΐ`/`İ` keep their multi-scalar
  mappings while `ß` and Myanmar are unchanged. The mapping table is generated
  at build time from the host's `char::to_lowercase`; `σ` and `ς` are both two
  bytes, so the length walk needs no context and `rt_lower_str` copies exactly
  the bytes it sized.
- The `Cased` and `Case_Ignorable` ranges the rule needs are generated from the
  host's own `str::to_lowercase` by a test that regenerates
  `src/runtime/case_table.rs` (`AKKHARA_DUMP_CASE_TABLE=1`) and fails when the
  checked-in table is stale, so the runtime cannot drift from the interpreter.
- `tests/native/fixtures/lower.akk` compares both optimiser modes with the
  interpreter: ASCII, Greek word-final and in-word sigmas, Cyrillic, `İ`, `ß`,
  Myanmar, a binding, a parameter, a list element and a join, plus
  `lower_arity`/`lower_of_int` pinning the `E110` refusals.

### Changed

- Version bumped to `3.1.7-alpha.3`.
- The `E177` summary now names `lower`.
- The `lower_text` `E177` refusal is gone. `eng_builtin` now refuses at its
  catch clause for `E111`, which the runtime's square root writes and exits
  instead of raising, so parity stays at match 16 / refuse 42.

## 3.1.6-alpha.3

### Added

- Grapheme-cluster text in compiled programs. `len(text)`, `text[i]`, `slice`,
  `reverse`, `enumerate`, `split(text, "")` and the new `find`/`index_of` count
  and cut by character, so `len("မြန်မာ")` is 3, `"မြန်မာ"[1]` is `န်`,
  `slice("မြန်မာ", 1, 3)` is `န်မာ`, `reverse("မြန်မာ")` is `မာန်မြ` and
  `find("မြန်မာ", "မာ")` is 2, exactly as the interpreter answers. This works
  for a literal and for a text that only arrives at run time.
- The rules are the interpreter's own, generated rather than typed:
  `src/runtime/text.rs` holds a class table and packed transition rows probed at
  build time from the host's `unicode-segmentation` (Unicode 16, GB9c), plus the
  interpreter's Myanmar overlay. `rt_cluster_walk` applies them,
  `rt_cluster_scan` keeps the interpreter's ASCII fast path, and
  `rt_clusters_list` reuses the list routines, so `E049` and `E110` read the
  same as before (`E049` still carries the source line). `split(text, "")` at
  run time no longer ends with `E177`; it answers the cluster list.

### Changed

- Version bumped to `3.1.6-alpha.3`.
- The `E177` summary now names `find`/`index_of`.
- `lower(text)` is still refused on purpose: a final sigma depends on the
  word's context.

## 3.1.5-alpha.3

### Added

- `upper(text)` in compiled programs: the text with every scalar replaced by
  its Unicode uppercase mapping, which is the interpreter's
  `str::to_uppercase`. The mapping is generated at build time from the host's
  own `char::to_uppercase` and written to the constant pool as sorted 16-byte
  records (code point, mapped length, mapped bytes); `rt_upper_char` halves the
  range for each scalar and `rt_upper_str` walks the text twice -- once for the
  exact length, once to copy -- so a mapping that is longer than its input
  (`ß` to `SS`) or that grows past one scalar (a Greek `ΐ`) answers exactly as
  the interpreter does, with no bound ever assumed. Myanmar, having no case, is
  unchanged, and an empty text is the empty string. `lower` stays refused by
  its own `E177`: `str::to_lowercase` turns a word-final capital sigma into a
  final sigma (`ΑΣ` is `ας`), which needs the word's context.
  `tests/native/fixtures/upper.akk` covers both optimiser modes, and
  `upper_arity`/`upper_of_int` pin the `E110` refusals while `lower_text` pins
  the refusal.

### Changed

- Version bumped to `3.1.5-alpha.3`.
- The `E177` summary now names `upper`.

## 3.1.4-alpha.3

### Added

- `upper(text)` in compiled programs: the text with every scalar replaced by
  its Unicode uppercase mapping, which is the interpreter's
  `str::to_uppercase`. The mapping is generated at build time from the host's
  own `char::to_uppercase` and written to the constant pool as sorted records
  (code point, mapped bytes); `rt_upper_char` halves the range for each scalar
  and `rt_upper_str` walks the text twice -- once for the exact length, once to
  copy -- so a mapping that is longer than its input (`ß` to `SS`) or that
  grows past one scalar (a Greek `ΐ`) answers exactly as the interpreter does,
  with no bound ever assumed. Myanmar, having no case, is unchanged. `lower`
  stays refused by its own `E177`: `str::to_lowercase` turns a word-final
  capital sigma into a final sigma (`ΑΣ` is `ας`), which needs the word's
  context. `tests/native/fixtures/upper.akk` covers both optimiser modes, and
  `upper_arity`/`upper_of_int` pin the `E110` refusals while `lower_text` pins
  the refusal.
- `trim(text)` in compiled programs: the text without the Unicode whitespace at
  either end, which is the interpreter's `str::trim`. The runtime walks the
  UTF-8 forwards and backwards one scalar at a time through `rt_trim_str`, and
  `rt_ws_len` recognises the scalars `char::is_whitespace` names -- generated
  at build time from the host's own table, so the set is the interpreter's
  exactly (an ASCII space or tab, a no-break space, an ideographic space, and
  the rest) with no Unicode data of its own. A multi-byte scalar is only ever
  dropped whole, so a Myanmar syllable is never cut; the bytes between the two
  ends are copied unchanged into a fresh arena string, and a text with nothing
  to trim answers itself. A wrong arity and a non-text argument keep the
  interpreter's `E110`. `tests/native/fixtures/trim.akk` covers both optimiser
  modes (spaces, a tab and a newline, an empty text, a text of spaces, a
  binding, a parameter, a list element, a no-break space and an ideographic
  space), and `trim_arity`/`trim_of_int` pin the `E110` refusals.

### Changed

- Version bumped to `3.1.4-alpha.3`.
- The `E177` summary now names `trim`.

## 3.1.3-alpha.3

### Added

- `sqrt(x)` in compiled programs: the square root as a float, whatever the
  argument is. An int is converted to a double first, the way the interpreter's
  `as_f64` does, so `sqrt(16)` prints `4.0` and `sqrt(6.25)` is `2.5`. The
  routine is one `sqrtsd`, the instruction `f64::sqrt` compiles to, so every
  result is bit-for-bit the interpreter's, `-0.0` keeps its sign and a NaN is
  only a NaN (an unordered `ucomisd` is never a negative). A negative value is
  the interpreter's `E111`, whose sentence quotes the offending number: the
  runtime renders it with the writer `print` uses (the int writer for an int,
  the float formatter for a float), writes the sentence without the line
  clause a compiled call cannot carry, and exits 1, so a compiled program never
  goes on with a value the interpreter refuses to produce. A wrong arity or a
  non-number argument keeps the interpreter's `E110`.
  `tests/native/fixtures/sqrt.akk` covers both optimiser modes, and
  `a_negative_square_root_panics_like_the_interpreter` pins the `E111` line of
  an int, a float and a parameter.
- A tuple's shape is now per position. The analyzer's flat element shape (a
  chain of kinds) became a tree -- `Shape::Scalar`, `Seq` (a list or set),
  `Dict` and `Tuple(positions)`, plus `Unsettled` and `Mixed` -- so a tuple no
  longer has to be one kind all the way through. `t[0]` is the int and `t[1]`
  the string of `(1, "a")`, an `enumerate` pair is read at both positions even
  when the source mixes kinds, and `entries(d)`'s key and value are both typed.
  An indexing step resolves a constant position; any other index answers what
  all the positions agree on, and a mixed position is the usual run-time read.
  A store into a tuple updates the position it names, `reverse` reverses them
  with the elements, and a parameter or a returned tuple keeps them across a
  call (`Shape::refines` lets a later round tighten an unsettled shape). The
  runtime is untouched: every element word already carries its tag, so a
  positionally typed read is the same word read.
  `tests/native/fixtures/positional.akk` covers both optimiser modes.
- `enumerate(xs)` in compiled programs: one `(index, value)` tuple per element
  of a list, tuple or set, in order, through `rt_enumerate_seq`. The index is an
  int and the value keeps its own stored tag, so a heterogeneous collection
  enumerates too, and an empty list answers an empty list. A pair is an ordinary
  tuple, so it prints, compares and iterates, and (since the shape became
  positional) both halves of a pair are read by index. `enumerate` of a string
  counts grapheme clusters, which needs the syllable table, so it is refused
  with `E177`; a dict keeps the interpreter's `E110`.
  `tests/native/fixtures/enumerate.akk` covers both optimiser modes.
- `replace(text, from, to)` in compiled programs: the text with every
  non-overlapping occurrence of `from` replaced by `to`. The runtime counts the
  occurrences, allocates the exact result
  (`len(text) - count * len(from) + count * len(to)`) and copies the pieces
  around each replacement through `rt_replace_str`, which is the interpreter's
  `str::replace`. An empty `from` answers the text unchanged, the interpreter's
  own rule, so no Unicode table is needed; a Myanmar piece is replaced wherever
  its bytes appear. The interpreter's `E110` is kept for a wrong arity and for
  a non-text argument, and a value whose kind is only known at run time is
  refused with `E177`. `tests/native/fixtures/replace.akk` covers both
  optimiser modes.
- `starts_with(text, part)` and `ends_with(text, part)` in compiled programs:
  the part's bytes are compared with the front (or back) of the text through
  `rt_starts_str`/`rt_ends_str`, which is the interpreter's
  `str::starts_with`/`str::ends_with`. An empty part is `True`, a part longer
  than the text is `False`, and no Unicode table is needed -- a prefix of a text
  is still text, so a Myanmar prefix matches while a piece that cuts into the
  text does not. The interpreter's `E110` is kept for a wrong arity and a
  non-text argument, and a part whose kind is only known at run time is refused
  with `E177`. `tests/native/fixtures/starts_ends.akk` covers both optimiser
  modes.
- `join(xs, sep)` and `split(text, sep)` in compiled programs. `join` spells
  each element of a list, tuple or set the way `print` does -- by the element's
  stored tag, so a heterogeneous collection joins -- and concatenates the
  pieces with the separator into one fresh arena string, through `rt_join_seq`;
  an empty collection is the empty string. `split` is the interpreter's
  byte-wise `str::split`: it counts the non-overlapping occurrences, allocates
  the list at its exact size and copies one string per piece, through
  `rt_split_str`, so `"a,,b"` keeps its empty middle piece and a Myanmar
  separator matches wherever its bytes appear. A `join` of a collection of
  collections (which would need the interpreter's nested rendering) and a
  `split` on an empty separator (which means grapheme clusters) are refused
  with `E177`: a literal empty separator at build time, one that only turns out
  empty at run time with a documented `E177` exit. The interpreter's `E110`
  wording is kept for a wrong arity, a non-text separator, a first argument
  that is not a list/tuple/set, and a `split` of non-text.
  `tests/native/fixtures/join_split.akk` covers both optimiser modes.
- `contains(hay, needle)` in compiled programs: over a list, tuple or set it
  asks whether any element equals the needle, over a dict whether it is a key,
  and over text whether the needle's bytes are a substring. The collection scan
  runs through the runtime's own `rt_value_eq` (`rt_contains_seq`,
  `rt_contains_dict`), so a heterogeneous collection answers by each element's
  stored tag; text is a byte scan (`rt_contains_str`), which is what the
  interpreter's `str::contains` does, so a Myanmar substring is found wherever
  its UTF-8 bytes appear and an empty needle is found. `contains` of something
  that is neither text nor a collection, a text search for a non-text value and
  a wrong arity keep the interpreter's `E110`; a value whose kind is only known
  at run time is refused with `E177` by name.
  `tests/native/fixtures/contains.akk` covers both optimiser modes, and
  `contains_arity`/`contains_of_int`/`contains_text_needle` pin the `E110`
  refusals.

### Changed

- Version bumped to `3.1.3-alpha.3`.
- The `E177` summary now names `sqrt` beside `abs`/`min`/`max` and the
  rounding builtins.

### Fixed

- Element equality now compares both tags. `rt_value_eq` used to look at the
  left tag only, so `[0] == [False]` and `[0.0] == [0]` answered `True` where
  the interpreter answers `False`, and a set built at run time from `0` and
  `False` dropped one of them. The helper takes the right tag in `rsi` and all
  five call sites (collection equality, the run-time set member and the set
  write) pass it, so a value of another kind is never equal however its word
  looks.

## 3.1.2-alpha.3

### Added

- `slice(xs, start[, end])` in compiled programs, over a list, tuple or set.
  The runtime copies the selected elements' `{ tag, word }` pairs into a fresh
  list through `rt_slice_seq`, so a heterogeneous collection slices and the
  result keeps each element's own tag and nested shape; a tuple or a set slices
  into a list, which is what the interpreter answers for every source. The
  interpreter's bounds rules are kept: both ends clamp to the length, a start
  past the end is an empty result, and only a negative start or end fails --
  the interpreter's `E110`, written without the line clause a call cannot
  carry. A dict is not a sequence (its `E110`), text slices by grapheme cluster
  and needs the Unicode tables (refused with `E177`), and a wrong arity keeps
  the interpreter's `E110` wording. `tests/native/fixtures/slice.akk` covers
  both optimiser modes, `slice_arity`/`slice_of_dict` pin the `E110` refusals,
  `string_slice` pins the `E177`, and
  `a_slice_with_a_negative_bound_panics_like_the_interpreter` checks the
  panic's exact sentence.

### Changed

- Version bumped to `3.1.2-alpha.3`.
- The `E177` slice summary now names `slice` beside the other collection
  builtins.

## 3.1.1-alpha.3

### Added

- `values(d)` and `entries(d)` compile beside `keys(d)`: the runtime copies the
  dict's stored tags into a fresh list, so both views print, count, index,
  compare and iterate as ordinary lists, and an entry is a `(key, value)`
  tuple whose value keeps its own tag. `tests/native/fixtures/dict_views.akk`
  covers both optimiser modes, and `values_of_list`/`entries_arity` pin the
  interpreter's `E110`.
- Heterogeneous collections (`[1, "two", 3.5, True]`) compile: the descriptor
  already stores a tag beside every element word, so printing, `len`,
  equality, copying, an element store and `push`/`insert` all read each
  element's own tag. The analyzer's element shape gained `Dynamic` for exactly
  this case; an element *read* has no static kind and is still refused with
  `E177` by name. `tests/native/fixtures/dynamic_collections.akk` pins the
  supported forms and `dynamic_read`/`dynamic_iteration`/`dynamic_pop` the
  refusals.
- A set with a run-time member or a dict with a run-time key allocates its
  descriptor once and fills it in place through the new `rt_fill_set` and
  `rt_fill_dict`, keeping the interpreter's insertion-ordered deduplication
  and a key's first position / last value. A literal rebuilt in a loop no
  longer allocates (and copies) once per member, which is what could exhaust
  the fixed arena for a small literal;
  `a_runtime_member_literal_allocates_once_per_evaluation` pins it.

- An element read out of a heterogeneous collection compiles: the temporary
  keeps the address of the element's own `{ tag, word }` pair, so printing
  dispatches on the stored tag through `rt_print_dynamic`, and a literal, set
  member or dict value copies both words with `Gen::load_tagged`. The value
  keeps its kind through a binding, a function parameter and a new literal;
  `str`, arithmetic, comparison, a condition, iteration and
  `pop`/`remove`/`sort`/`sum` on it are refused by name with `E177`.
  `tests/native/fixtures/dynamic_reads.akk` covers both optimiser modes and
  `dynamic_str`/`dynamic_arithmetic` pin the refusals.

### Changed

- Version bumped to `3.1.1-alpha.3`.
- `docs/COLLECTIONS.md` now says mixed-kind element stores are supported (only
  an element read is refused), as Step 15 landed.

## 3.1.0-alpha.3

### Added (heterogeneous collections)

- A collection whose elements are not all one kind now compiles. The runtime
  descriptor already carried a tag beside every element word, so a literal
  such as `[1, "two", 3.5, True]` is one ordinary descriptor: printing, `len`,
  equality, copying and iteration-free use all read each element's own tag, and
  the output is the interpreter's, byte for byte. The analyzer's element shape
  gained a `Dynamic` marker for exactly this case.
- An element write and a `push`/`insert` of another kind widen the element
  shape to `Dynamic` instead of being refused, at any nesting depth: a list of
  int lists takes a list of strings (`grid[0] = ["nine"]`), and an inner list
  that started empty settles from the value written into it.
- A set with a run-time member (`{n, 2}`) and a dict with a run-time key are
  now built into one pre-sized descriptor: the code generator allocates room
  for every written member once, and `rt_fill_set`/`rt_fill_dict` fill it in
  place with the interpreter's insertion-ordered deduplication and a key's
  first position / last value. A literal rebuilt inside a loop therefore costs
  one allocation per evaluation instead of one per member (each of which also
  copied the whole collection so far), which is what used to exhaust the fixed
  arena for a small literal in a long loop.
  `a_runtime_member_literal_allocates_once_per_evaluation` in
  `tests/native/main.rs` loops over both literal forms enough that the old
  per-member allocation would have exhausted the 256 KiB arena.
- A read of a `Dynamic` element (indexing or iterating the collection), and a
  builtin that answers one element of it (`pop`, `remove`, `sort`, `sum`), are
  refused with `E177` by name: the value's kind is only known at run time, and
  compiled code must not guess it. `tests/native/fixtures/dynamic_collections.akk`
  pins the supported forms in both optimiser modes, and `dynamic_read`,
  `dynamic_iteration` and `dynamic_pop` pin the refusals.

### Added (dict views)

- `values(d)` and `entries(d)` now compile beside `keys(d)`. A dict descriptor
  already stores each value's own tag, so the runtime copies the pairs into an
  ordinary list: `values` copies every value word with its tag, and `entries`
  builds one `(key, value)` tuple per pair, in insertion order. The result
  types as a list, so it prints, counts, indexes, compares and iterates with
  the rest of the collection slice; a dict of strings keeps every entry
  element a string (so an entry position is readable), a dict of lists keeps
  its nested shape readable, and a tuple of mixed kinds settles as `Dynamic`
  exactly as a written tuple of the same kinds would. A non-dict argument and
  a wrong arity reproduce the interpreter's `E110`, without the line number
  compiled code cannot carry. `tests/native/fixtures/dict_views.akk` pins the
  supported forms in both optimiser modes, and `values_of_list` and
  `entries_arity` pin the `E110` refusals.

### Added

- `push`/`append` in compiled programs. The first argument has to be the
  variable that names a list, as in the interpreter (a value is a copy, so
  appending to a literal could not write anything back). The append itself is
  the collection runtime's indexed write with the index set to the descriptor's
  length word, so it grows the list by allocating a descriptor of one more
  element, copying the old elements and adding the value -- the same code an
  `xs[len(xs)] = v` store uses. The binding takes the fresh descriptor, which
  keeps the interpreter's value semantics (a second binding of the same list
  still prints its own contents), and the builtin answers the new length.
  `push` joins the list's element shape, so a value of another kind is refused
  with `E177` and the same wording an element write of it gets; a wrong arity,
  a first argument that is not a variable and a non-list value reproduce the
  interpreter's `E110`, minus the line number compiled code cannot carry.
  `tests/native/fixtures/list_builtins.akk` covers the returned length, a list
  growing inside a `while` loop, a mixed float list, a nested list, value
  semantics across a second binding, and both build modes.
- `reverse` in compiled programs. A list or tuple becomes a fresh descriptor
  with its elements in the opposite order, built by the new `rt_reverse_seq`
  (allocate, copy the header, place each element at `len - 1 - i`; the source
  is never written). A list held in a variable is reversed in place -- the
  binding takes the fresh descriptor -- while any other list or a tuple is
  reversed as a value and its binding stays as it was, exactly as the
  interpreter's `call_reverse` does. Reversing text is still refused with
  `E177` because it goes by grapheme cluster and needs the Unicode tables; a
  wrong arity or a value that is neither a list nor a tuple keeps the
  interpreter's `E110`. `list_builtins` also covers a tuple and a list literal,
  and `push_arity`/`reverse_arity` pin the two `E110` cases.

### Added (sum and keys)

- `sum(xs)` in compiled programs, over a list, tuple or set of numbers. The
  element shape the analyzer already tracks picks the result: an int list sums
  into a double and comes back through the interpreter's saturating `as i64`
  cast (`sum([9223372036854775807, 1])` is `9223372036854775807`), a float list
  answers the double. The walk is emitted in line: the loop adds each element
  word as a double, in descriptor order, which is the interpreter's `f64`
  accumulation. A collection of another element kind, or one whose element
  kind never settled, is refused with `E177` by name instead of compiled into
  an `E110` the interpreter would report at run time.
- `keys(d)` in compiled programs: a dict's keys, in insertion order, as a
  list. It is the same list a `for` loop over the dict already built
  (`rt_items_dict`), so the builtin is that call and needs no new runtime
  code; the analyzer types the result as a list of strings, which makes
  printing, indexing, `len` and iteration over it work. A non-dict argument is
  refused with `E177`.
- `tests/native/fixtures/reducers.akk` covers both in both optimiser modes: an
  int list, a float list, a tuple, a set, a literal and a one-off int list that
  saturates, `sum` through two parameters (one int call site, one float), and
  `keys()` printed, indexed with `len` and walked by `for`.

### Added (catchable arithmetic errors)

- A zero divisor for `/` or `%` now unwinds like a raise instead of ending the
  process, so the interpreter's `E036`/`E037` (division) and `E038`/`E039`
  (remainder) are catchable in a compiled program. Lowering emits a new
  `GuardZero` instruction before each of those operators, carrying the
  operator's line and the block the error travels to (the innermost `try`, or
  the function's escape), and codegen picks the code from the operand kinds the
  way the interpreter does: two ints give the int code, any float operand the
  float one, and a `NaN` divisor is not zero. The message is the interpreter's
  own, with its line number; the identity slot holds the code and no prefix is
  set, because a panic is not a named raise.
- The unwinding protocol now treats the identity slot as the pending flag, so a
  call that panics unwinds out of a callee exactly as a raise does:
  `check_error` tests the identity, `clear_error` empties it, and a clause whose
  error has no prefix binds the code (`E036`) rather than a message. `E178`
  takes a raise only -- a panic has no prefix -- while `E` takes both, matching
  the interpreter's `error_matches`. `rt_report_error` skips an empty slot, so
  an uncaught panic prints just its message and exits 1.
- A clause may name an interpreter code only when the program can produce it:
  `/` puts `E036` and `E037` in the set a clause may select, `%` puts `E038`
  and `E039`; a clause for any other code (`E104`, `E049`) is still refused
  with `E177`.
- `HirExpr::Binary` keeps the operator's line, which lowering had been dropping;
  that is what lets the native message match the interpreter's byte for byte.
  The unused `rt_panic_div_int`/`rt_panic_div_float` routines are gone, and a
  compound `x %= 0` still reports `E038` through `rt_panic_zero` (it has no
  guard and no line).
- Parity moved to **15 match / 41 refuse**: `div_zero` and `mod_zero` now build
  and match the interpreter's stdout, stderr (line numbers included) and exit
  status. `tests/native/fixtures/arith_catch.akk` covers `E` binding `E036`, a
  named `E037`/`E038`/`E039` clause, a `finally` on a panic, `E178` letting a
  panic through, and an uncaught panic's exact line, in both optimiser modes.

### Added (str conversion and interpolation)

- `str(x)` -- and its Myanmar spellings `စာ`/`စာသား` -- in compiled programs.
  An int becomes its decimal text (`rt_str_int`), a bool one of the interned
  `True`/`False` descriptors the printer already uses (`rt_str_bool`), a
  string is itself, and a float reuses the exact print formatter: the
  formatter's final step now copies its rendered bytes into a fresh arena
  string when a `.data` flag says `rt_str_float` is running, instead of
  writing them to stdout. So `str(2.5)` is `2.5`, `str(3.0)` is `3.0` and a
  whole, zero, negative or very large value keeps the interpreter's spelling.
- `{name}` interpolation inside a string literal, in both spellings. Lowering
  reads the literal exactly as `interpolate_text` does (`\{`/`\}` are literal
  braces, a trimmed name between braces, placeholders in source order) and
  builds `str(name)` pieces joined with `+`, so interpolation and the explicit
  conversion share one implementation and one display rule. `MIR` gained a
  `ToStr` instruction (rather than a `Call`, so a user function named `str`
  cannot shadow it), the analyzer types it as a string and refuses a
  collection argument, and the optimizer passes carry it.
- `tests/native/fixtures/stringify.akk` covers `str()` of positive, negative
  and zero ints, a fractional, whole and `-0.0` float, both bools and a
  Myanmar string; interpolation with the same values, an escaped brace pair, a
  concatenated conversion, and a parameter filled by a string and by an int
  call site, in both optimiser modes. The parity corpus moved to **13 match /
  43 refuse**: `native_interpolation`, `eng_print` and `switch_forms` now
  compile and match the interpreter byte for byte.

### Added (switch)

- `switch` in compiled programs, in both the eng and the Myanmar spelling.
  Lowering turns it into a `Move` of the subject, one `Compare`/`Branch` per
  `case` in written order, and a jump per arm body, so no new MIR instruction,
  backend rule or runtime helper was needed. The interpreter's evaluation
  order is kept exactly: the subject once, the case expressions in written
  order until one is equal to it (a later case is never evaluated, so its
  side effects never happen), the first matching arm only, and the `default`
  arm only when no case matched -- wherever that arm is written. A float
  subject never equals an `int` case, because the comparison is the
  language's own `==`. A `break` inside an arm leaves the switch and not the
  loop around it: lowering keeps a break-target stack separate from the
  continue targets, so a `continue` in an arm still reaches the enclosing
  loop. `tests/native/fixtures/switch.akk` covers default-first, only the
  first match, no match without a default, a default-only switch, the
  evaluation order of the case expressions, a float-versus-int case, a nested
  switch, bool and string subjects, a `break` and a `continue` inside a loop,
  and the Myanmar form, in both optimiser modes.

### Added (list editing)

- `pop`, `insert`, `remove` and `sort` in compiled programs. Each works on a
  fresh descriptor the collection runtime builds and rebinds the list variable
  to, so a second binding keeps its own contents (value semantics).
  `rt_pop_seq` copies the list without its last element and answers that
  element, `rt_insert_seq` copies it with everything from the position shifted
  one place and answers the new length (the position may equal the length,
  which appends), `rt_remove_seq` copies it without the element at the
  position and answers that element, and `rt_sort_seq` is a stable insertion
  sort whose comparison -- int, float or `rt_cmp_str` for strings -- is picked
  from the element kind the analyzer settled. A list of any other element kind
  is refused with `E177`, because the interpreter orders those through its
  collection rules (`E042`).
- The two run-time failures these builtins can hit carry no line clause,
  because a compiled call carries no span (the rule the arithmetic panics
  already follow): adding `E110` for popping an empty list and `E049` for a
  position outside it. Compile-time misuse keeps the interpreter's `E110`
  wording, and `tests/native/fixtures/list_edits.akk` covers the returned
  values, all three insert positions, a discarded result, value semantics and
  int/float/string sorts in both build modes; `pop_empty` pins the panic and
  `insert_arity`/`sort_extra` pin `E110`.

### Changed

- The `E177` slice summary in a refusal now names `push`/`append`, `reverse`
  and `pop`/`insert`/`remove`/`sort`. Parity is **10 match / 46 refuse**: the
  corpus fixture `mutating` now compiles and matches the interpreter byte for
  byte, and `remaining_forms` still refuses at `reverse("abc")`.
- Version bumped to `3.1.0-alpha.3`.

## 3.0.0-alpha.3

### Added

- Float remainder in compiled programs: `%` with a float on either side
  promotes both operands and computes the interpreter's `f64::rem_euclid` -- the
  truncated remainder made non-negative -- so `-7.5 % 2.0` is `0.5` and
  `7.5 % -2.0` is `1.5`. SSE has no remainder instruction, so the runtime's
  `rt_rem_float` uses the x87 `fprem` (repeated while C2 reports an incomplete
  reduction) and then adds `|divisor|` to a negative result; `-0.0`, NaN and a
  positive result pass through. A zero divisor writes the interpreter's `E039`
  and exits 1, a NaN divisor returns NaN, and `%=` works on float and int
  bindings alike. `tests/native/fixtures/remainder.akk` covers int, float and
  mixed remainders, the sign rules, a zero result, a call and both `%=` forms
  with and without `--no-opt`; `float_rem_zero` pins the panic.
- `floor`, `ceil` and `round` in compiled programs: each takes one number and
  returns an `int` exactly as the interpreter's `as i64` cast does, so a NaN is
  `0`, a value at or past `2^63` is `i64::MAX`, one below `-2^63` is `i64::MIN`,
  and an int argument is converted to a double first (so
  `floor(9007199254740993)` is `9007199254740992`, as the interpreter has it).
  Truncation is `cvttsd2si` after branching away the out-of-range values, and
  the fraction decides the adjustment (negative for `floor`, positive for
  `ceil`, half away from zero for `round`). A builtin called with the wrong
  kind or number of arguments is refused with the interpreter's own `E110` and
  wording, minus the line number compiled code cannot carry; `min`/`max` over
  one kind and the `E177` refusals for constructs outside the slice are
  unchanged. `sqrt` stays outside the slice because its `E111` message quotes
  the offending value. `tests/native/fixtures/rounding.akk` covers positives,
  negatives, exact halves, an int argument, an int beyond 2^53 and a call
  through a parameter, with and without `--no-opt`;
  `builtin_misuse_reports_the_interpreters_code` checks `E110` parity for four
  misuses.
- The numeric builtins `abs`, `min` and `max` in compiled programs. `abs(x)`
  keeps its argument's kind: an int is negated when it is negative, and a float
  has its sign bit cleared, so `abs(-0.0)` is `0.0` and a NaN stays a NaN.
  `min`/`max` take one to six candidates, evaluate them left to right (a call
  inside an argument runs in order), and keep the first, replacing it only on a
  strict comparison -- the interpreter's ordering treats a NaN pair as equal, so
  an unordered compare never replaces. Their result is the candidates' kind, so
  the slice requires one kind: `min(3, 1, 2)` is an int while `min(1, 2.5)` is
  refused with `E177` (the interpreter would return whichever won, and the
  slice settles kinds statically). A user function named `abs`/`min`/`max`
  still wins, as it does in the interpreter. `tests/native/fixtures/builtins.akk`
  covers all three over ints and floats, with and without `--no-opt`, and the
  refusal test covers the mixed `min`.
- String comparison in compiled programs: `akk build <file>` now compiles
  `==`, `!=`, `<`, `<=`, `>` and `>=` on two strings, comparing them the way the
  interpreter does -- byte-wise over the common prefix, and the shorter string
  is smaller when one is a proper prefix of the other. A new `rt_cmp_str`
  runtime routine returns -1, 0 or 1 and the generated comparison tests it
  against zero. Comparing a string with a non-string is still refused with
  `E177`. `tests/native/fixtures/strcmp.akk` covers all six operators,
  including a proper prefix, with and without `--no-opt`.
- Floats and true division in compiled programs: `akk build` now compiles
  float literals, float bindings, parameters and results, `+ - * /` (an int
  operand is promoted, and `/` of two ints divides instead of truncating),
  float comparisons and float printing. A float travels as its raw `f64` bits in
  the same one-word slot as any other value, so the calling convention is
  unchanged; the arithmetic moves the word into `xmm` registers and runs on SSE
  (`cvtsi2sd`, `addsd`, `subsd`, `mulsd`, `divsd`). `==`/`!=` keep the
  interpreter's structural rule (an int never equals a float, `-0.0` is not
  `0.0`) while ordering promotes a mixed pair. A zero divisor panics with the
  interpreter's code (`E036` for two ints, `E037` with a float) instead of
  trapping. Printing is
  byte-identical to the interpreter: the runtime renders the exact decimal
  digits from the bits in a base-10 bignum and picks the shortest string that
  round-trips, so `0.1 + 0.2` prints `0.30000000000000004`. The kind analysis
  can now learn `float` in both directions, and once it settles it defaults
  what is left to `int` before running another round, so `fn add(a, b) { return
  a + b }` still compiles without any type annotation.
- Functions in compiled programs: `akk build <file>` now compiles programs with
  any number of top-level `fn`s. Each function gets its own stack frame with a
  slot per parameter, binding and temporary, takes up to six arguments, returns
  a value in `rax`, and calls may be nested as arguments, refer to a function
  defined later in the file, recurse, or be mutually recursive. The convention
  is documented in `docs/ARCHITECTURE.md` (arguments in
  `rdi`/`rsi`/`rdx`/`rcx`/`r8`/`r9`, result in `rax`, only `rbp` callee-saved,
  `rsp` 16-byte aligned at every call, `leave; ret` teardown). The backend works
  out each parameter and result's kind across the whole program and refuses
  with `E177` when it cannot, instead of guessing. `tests/native/` covers calls,
  self-recursion, mutual recursion, several locals with interleaved prints and
  nested call arguments, with and without `--no-opt`.
- The slice is now decided before `opt` runs, so the optimiser cannot fold a
  construct the backend cannot emit (constant folding can turn a refused
  expression into a value) into something that then builds: `--opt` and
  `--no-opt` refuse the same programs with `E177`. A program the middle end will not model (`E176`,
  e.g. a class) is reported by `akk build` as `E177`, quoting the reason.
- `akk build <file>` writes a real native executable beside the source: no
  assembler and no linker are used, the x86-64 machine code is encoded directly
  and a static Linux executable (or a Windows `.exe` on Windows) is written byte
  by byte. The supported slice is `fn <main>()` over `int`, `bool`, string
  literals and `print`, with `+ - * %`, comparisons, branches and jumps; `--no-opt`
  builds without the MIR passes. Anything else -- floats, `/`, calls, closures,
  classes, lists, dicts, string comparison -- is refused with the new code `E177`
  naming the construct, and no file is written. The produced program prints what
  the interpreter prints and exits with the same status, including the `E038`
  panic for `%` by zero; compiled code carries no spans, so that message has no
  line number. `tests/native/` proves it by running the binaries.
- `akk ir --opt <file>`: the MIR is printed again after `opt::const_fold` and
  `opt::dce` ran, with a one-line summary of what changed. Folding follows the
  interpreter's arithmetic exactly (two ints divided give a float, `%` is
  `rem_euclid`) and skips division by zero, int overflow and mixed int/float
  pairs; elimination removes unreachable blocks and unused definitions that
  cannot fail or have an effect.
- `akk ir <file>`: the compiler's middle end can now be inspected. It prints the
  symbol table, the resolved HIR and the MIR basic blocks for a program without
  running it. Nothing executes the IR yet -- the interpreter is still the
  meaning of an Akkhara program -- and a construct MIR does not model is
  refused with the new code `E176` instead of being approximated.

### Fixed

- A statement after an `if` could fall into the `if` body: the block holding it
  was left without a terminator, and `Builder::finish` gave it a fall-through to
  the next *created* block, which is the body when the block was created before
  it. The end of a function body is now closed explicitly with `exit` (or
  `return`), so `akk ir` prints it and the native backend executes it correctly.

### Changed

- `akk run <file>` keeps its compiled file in a `build` folder beside the
  source (`build/<file_name>.exe`), created on demand, and runs that file
  instead of the source: a missing `build` folder, a missing executable, or an
  executable older than its inputs all compile first, then run. `Interpreted in
  ...` is no longer printed by any run.
- The `Compiling`/`Building`/`Finished` header is styled on a terminal: the
  words and the folder are bold, the version bold blue, every number bold cyan,
  and `Finished` bold green. A piped stream gets the same lines as plain text,
  so nothing that reads the output has to strip escape codes. `Compiled in ...`
  now comes before `Finished ...`.
- `akk --vm` now honours `--no-warn`. This is an intentional behaviour change:
  the flag used to be accepted but ignored on the bytecode path, because it was
  read from `env::args()` *after* being removed from the filtered argument
  list, so `akk --vm --no-warn prog.akk` still printed static warnings. Both
  global flags are now read once, before filtering, and every command receives
  the same value (see the comment in `src/cli/mod.rs`).

### Internal

- `types`, `scope` and `ir` are real modules now: the `Type` enum and its
  lookup table, a name resolver (bindings, frames, captures) and the HIR/MIR
  lowering with a dumper. `opt`, `backend` and `runtime` remain design notes and
  stay undeclared in `src/main.rs`.
- The source tree is split into modules (`frontend`, `interp`, `vm`, `sema`,
  `project`, `stdlib`, `diagnostics`, `text`, `cli`) with scaffolding for the
  planned compiler pipeline. No behaviour changes beyond the `--no-warn` fix
  above.
- The built-in libraries moved from `libraries/<name>/main.rs` to
  `src/stdlib/<name>/mod.rs`. `akk install` still downloads packages into a
  `libraries/` folder beside the executable.
- Documentation no longer links `benchmarks/`, `examples/` or `tests/native/`:
  those parts of the intended layout hold no content yet, so the README,
  `docs/ARCHITECTURE.md` and the stdlib READMEs say so instead of pointing at
  missing paths. The workspace is also `cargo fmt`-clean.
