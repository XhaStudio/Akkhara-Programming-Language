# Akkhara (`akk`) — project knowledge

## What this is

A compiler for Akkhara, a programming language with Myanmar syntax, keywords and
error messages. It is a Rust binary (`akk`) that writes **native x86-64 machine
code** (PE on Windows, ELF on Linux) for the program. There is no interpreter
left: `akk file.akk` and `akk build` both compile, then run or write the
executable.

Binary: `akk` (`src/main.rs` → `target/{debug,release}/akk.exe`).
Version lives in `Cargo.toml` (3.1.13) and is printed by `akk --version`.
`akk file.akk` is `akk run`: it reuses a current executable and compiles a
stale one. A few test helpers still say "interpret", but they just run
`akk <source>` (no interpreter code exists).

## Where the code lives

| Path | Role |
|---|---|
| `src/frontend/` | lexer and parser (Myanmar and `eng` spellings) |
| `src/scope/`, `src/types/`, `src/sema/` | name resolution and captures, the type lattice, warnings |
| `src/ir/` | `hir.rs`, `mir.rs`, `lower.rs` (front-end AST → HIR → MIR), `dump.rs` |
| `src/opt/` | `mod.rs` (`Pass` trait), `const_fold.rs`, `dce.rs` and other MIR passes |
| `src/cli/` | `run`, `build`, `new`, `install`, progress and prompt output |
| `src/diagnostics/` | `codes.rs` (`E0xx`), `render.rs` (the printed error) |
| `src/backend/x86_64/` | `mod.rs` = analyzer (`analyze`, `Kind`, `Shape`, refusals); `inst.rs` = `Inst`/`Code`; `sel.rs` = `compile` selection; `gen.rs` = per-instruction lowering (`Gen`); `regalloc.rs` = `RegAlloc`, `ARGS`, result register; `encode.rs` = the only byte writer |
| `src/backend/` | `mod.rs` = `Backend` trait, `backends()`/`host()`, pass pipeline; `aarch64/` = registered skeleton (`analyze`/`sel`/`encode` stubs, refuses every program with E177); `object/` = `ObjectWriter` trait + `Elf`/`Pe`; `link/` = `Linker` trait + `LinuxLinker`/`WindowsLinker`; `routes`, `request_url`, `app` |
| `src/runtime/` | runtime routines emitted into the image (`value.rs` tags, `dynamic.rs`, `strconv.rs`, `collections.rs`, Unicode tables) |
| `src/value/` | the value model: `binary_op`, conversions, the canonical `E0xx` sentences |
| `src/stdlib/` | `request`, `ကျပန်း`, `အချိန်`, `json`, `file`, `server`, `App` |
| `src/text/` | grapheme-cluster indexing, case tables |
| `src/project/` | `akk.toml` manifest, builds, install |
| `src/shared/errors.rs` | refusal wording (`E177`) and shared error text |
| `docs/` | `ARCHITECTURE.md`, `COLLECTIONS.md` (every `akk` sample in `COLLECTIONS.md` is run by a test) |
| `tests/` | `build.rs`, `cli.rs`, `cli_project.rs`, `docs_collections.rs`, the tests `parity/main.rs` and `native/main.rs`, fixtures in `fixtures/` and `native/fixtures/`, plus Python drivers in `app/`, `request/`, `server/` |

Language reference: `README.md`. Keyword list: `KEYWORDS_AND_FUNCTIONS.md`.
Release notes: `Release.md`; version history: `CHANGELOG.md`.

## Commands

Build (use the GNU toolchain on this Windows machine):

```bash
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
cargo build --bin akk            # or: cargo build --release
```

Build and test on Linux (WSL Kali only; the Windows PATH breaks bash, so
call it through a login shell that resets `PATH`):

```bash
wsl.exe -d kali-linux -e bash -lc 'cd /mnt/c/Users/<user>/Downloads/Akkhara-compiler-research && \
  export PATH=$HOME/.cargo/bin:$PATH CARGO_TARGET_DIR=/home/Ko/akk-target && \
  cargo build --bin akk'
```

Linux `App` checks need a headless X server. As root in WSL:
`mount -o remount,rw /tmp/.X11-unix`, then
`Xvfb :99 -screen 0 800x600x24 -nolisten tcp -ac &`; run the driver with
`DISPLAY=:99 AKK=<linux akk> python3 tests/app/x11check.py`.

Run a program: `./target/debug/akk.exe path/to/prog.akk`
Write an executable: `./target/debug/akk.exe build path/to/prog.akk`
(`-o` is not supported; the output path is printed.)

Tests:

| Command | What it covers |
|---|---|
| `cargo test --test build` | 42 build tests (~25 s Linux, ~35 s Windows); passes on Windows and WSL Kali |
| `cargo test --test parity` | 3 compiled-vs-expected checks (~75 s Windows) |
| `cargo test --test native` | 31 tests, builds and runs native fixtures (measured ~1200 s on this Windows host, ~620 s Linux; App window test skips on Linux) |
| `cargo test --bin akk` | 281 tests (Windows; WSL Kali not re-run since 260), includes analyzer unit tests, `backend::tests`, `object::tests`, `link::tests`, `runtime::print::tests`, and `backend::request_url` |
| `cargo test --bin akk backend::x86_64::tests` | analyzer unit tests (fast) |
| `cargo test --test cli` / `--test cli_project` | CLI and project commands (11 tests in `cli`: 9 + cross-target build + unknown target) |
| `cargo test --test docs_collections` | runs every `akk`/`akk-build` sample in `docs/COLLECTIONS.md` and compares output (~35–65 s) |
| `python tests/app/appcheck.py` | Windows desktop only: App windows, widgets, dialogs, events (~30 s; needs `target/debug/akk.exe`) |
| `python tests/app/x11check.py [check]` | Linux driver (ctypes `libX11` under `Xvfb`, `DISPLAY=:99`); `window_close` and `app_click` pass (N4-1/N4-2), other checks print `skip` until their step lands |
| `python tests/request/requestcheck.py` | local HTTP and TLS servers: request probes, DNS, run-time URLs, Windows https (self-signed refused, trusted URL read) |
| `python tests/server/servercheck.py`, `python tests/server/nativecheck.py` | local server probes and compiled server checks |
| `./check.sh` | full sweep, logs to `/tmp/akk-check`; writes files under a temp dir. It still calls `cargo test --test bundle`, which no longer exists (no `tests/bundle.rs`), so that step always fails; read the other steps |

Python drivers take `AKK=path/to/akk` (default `target/debug/akk.exe`, then `akk`).
They are not part of `cargo test`. CI (`.github/workflows/ci.yml`) runs plain
`cargo test` on ubuntu, macos and windows.

The native suite is long. Run it in the background with output to a log, then
poll the log; a terminal call times out at ~290 s.

On this Windows machine the C: drive is small. Keep the Windows build cache on
`D:/akk-target-win` with `CARGO_TARGET_DIR=D:/akk-target-win`.

## Conventions and gotchas

- **Myanmar if-chain later branches.** After the first branch of a block
  if-chain, a bare `(condition) ဖြစ်ရင်` / `(condition) မဖြစ်ရင်` header is an
  else-if; `အခြား` / `သို့မဟုတ်` is optional. `parser::normalize_bare_elif`
  inserts `အခြား` before the splitter sees the chain; conditional-value
  chains, guards, switch arms and nested blocks are skipped.
- **If-structure checks.** `parser::check_if_statements` runs on the normalised
  tokens in `parse` and reports all problems in line order: `E097` (`ဖြစ်ရင်`
  with no condition), `E098` (else with no earlier condition branch), `E099`
  (another branch after else), and `W009` (branch with no command, emitted by
  `sema::warnings` from the empty `IfBranch` body). If messages use Myanmar
  digits (`error::myanmar_digits`) and the `E###: ` shape; errors stop the run,
  warnings print then the program runs. Tests: parser unit tests, `sema::warnings`,
  and CLI `if_structure_problems_report_and_control_execution`.
- **Argument-first calls.** `<arg>[, <arg>] ကို <fn>။` and
  `<var> အတွက် <arg>[, <arg>] ကို <fn>။` lower to `FuncCall` /
  `FuncCallAssign`. With `၏` after the particle --
  `<arg> ကို <lib or class> ၏ <fn>။` and the `<var> အတွက်` form -- they lower
  to `LibCall` / `LibCallAssign` through `lib_call_stmt` (same path as
  `<lib or class> ၏ <arg> ကို <fn>။`). Reserved end verbs (`ဖော်ပြပါ`, `ပြပါ`,
  `မေးပါ`, `ရပ်ပါ`, `ဆက်ပါ`, `လုပ်ပါ`, `လုပ်ရန်`, `ပစ်ပါ`) stay their own
  statements. Parser tests: `arguments_before_the_particle_call_a_function`,
  `short_member_calls_parse_arguments_and_assignment`; CLI test:
  `argument_first_calls_work_for_functions_classes_and_libraries`.

- **Documented samples are tested.** Each ```` ```akk ```` or ```` ```akk-build ````
  fence in `docs/COLLECTIONS.md` needs a `# ရလဒ်:` (stdout) or `# အမှား:`
  (stderr, exit 1) marker. `akk` fences run `akk <source>`; `akk-build` fences
  run `akk build`, and when an error marker is present the test then runs the
  executable the build wrote (its path is the last line of build output) and
  checks its stdout, stderr and exit 1. Line numbers in messages are the
  program's lines inside the fence (markers are comments and count as lines).
- **Every test case needs a fixture.** `tests/native/main.rs` has `CASES`
  (name → expected stdout lines; the fixture is
  `tests/native/fixtures/<name>.akk`) and `REFUSED`/`MISUSE` tables. A case
  removed from `REFUSED` needs a positive fixture and a `CASES` entry.
- **A refusal is `E177`.** Every rejection in the backend goes through
  `unsupported(...)` in `src/backend/x86_64/mod.rs`, which reads the wording
  from `src/shared/errors.rs`. Run-time errors must use the value model's
  `E0xx` sentences so messages match.
- **Work through the plan files.** `plan.md` has no open step (1–7, 8A–8L
  and the 8I fixes are done). In `plan[NEXT].md`, N1 (null handling), N2 (App
  callback captures), N3 (Linux DNS), N5 (Windows `https` through WinHTTP,
  including N5-4 docs) are done. N4 (Linux `App`) is a spike: N4-1 (X11
  window) and N4-2 (label/button drawing, button click callbacks, `App.set`)
  are done; N4-2b (input/textarea/checkbox) and N4-3..N4-5 are open. Each step
  writes its check into `Step.md` **before** the code, then records the
  result. Keep `plan.md`, `plan[NEXT].md`, `Step.md`, `Release.md` §၅ and the
  ADR in sync with the code.
- **Type and backend plans.** `type_plan.md` has TS-1 done (recursive `Type`
  model, generic/optional annotations); TS-2+ type checker is open. Untyped
  programs and existing `E101`/`E103` behavior must not break.
  `Backend.md` plans the LLVM-like pipeline (B-1..B-11) and interoperability
  with other languages (CP-1..CP-6, 24 ordered steps). B-1..B-11 are done
  (B-11: macOS / Mach-O writer, Darwin syscalls, `E177` refusals for the
  unsupported libraries). No CP step is started.
  Pipeline now: `TargetTriple` (`src/runtime/mod.rs`); `Backend` trait
  (`name`, `triple`, `image`, `executable`); `passes(optimize)` runs
  `LowerStrings` -> `Analyze` -> `Optimize` (skipped with `--no-opt`);
  x86-64 has separate `inst.rs`/`sel.rs`/`regalloc.rs`/`encode.rs` (fixed
  registers, so `RegAlloc::run` is an identity pass); object output goes
  through `ObjectWriter` + `writer(target)`; disk output goes through
  `Linker` + `linker(target)`; `backends()` also lists the `aarch64` skeleton
  (`aarch64-unknown-linux-gnu`, refuses every program with `E177`);
  `akk build --target <triple>` selects a backend by triple through
  `backend_for` (unknown triple = `E177`), uses the target suffix, and
  prints a "Cross-compiled ... cannot run the result" note when the target
  is not the host. Runtime   test helpers use the same factories. On Windows, `main` calls
  `rt_console_init` first (`SetConsoleOutputCP`/`SetConsoleCP` 65001) so
  console text is UTF-8 (Myanmar included); Linux emits none of it.
  It keeps the custom backend: MIR, raw encoder, direct PE/ELF writers, no
  external assembler or linker. Interop (FFI, exports, embedding) is not
  available yet; backend refactor alone does not add it. The old
  `Call_plan.md` was merged into `Backend.md` and deleted.
- **Release state (as of 2026-12-22).** `3.1.15` covers TS-1 (type model
  and annotations), backend pipeline B-1..B-11 (cross-compilation and macOS /
  Mach-O), and the Windows console UTF-8 fix. `Cargo.toml`, `Cargo.lock`,
  `Release.md` and `CHANGELOG.md` say so. Previous release is `3.1.13`
  (if-chain and if-structure checks, arguments-first calls). Before a tag: run Windows `cargo test --bin akk` and WSL
  `cargo test --test native`.
- **`https://` works on Windows only.** Windows sends it through WinHTTP, for
  constant and run-time URLs. Linux links no TLS stack: a constant URL stops at
  build time with `E177` (names TLS), and a run-time URL fails with
  `E080`/`E081`. WinHTTP validates certificates with the system store; there is
  no cert-ignore option.
- **Linux `App` is N4-2.** `src/runtime/app_x11.rs` speaks raw X11
  (syscalls only). `App.screen` stores the size and makes the handle without
  touching X; `App.title` stores the title (and sends `WM_NAME` when the
  window runs); `App.close` marks the window closed; `App.run` returns at once
  for a closed window (so `tests/fixtures/app_run_closed.akk` passes without a
  display). Otherwise `run` connects to `/tmp/.X11-unix/X<n>` (display number
  from `DISPLAY` in `/proc/self/environ`), reads the setup reply, sends
  CreateWindow (event mask `ExposureMask | ButtonReleaseMask`), ChangeProperty
  `WM_NAME` (atom 39, STRING 31) and MapWindow, opens the core font `fixed`
  and three GCs, draws every recorded widget, then loops on 32-byte events:
  `Expose` (12) redraws, a `ButtonRelease` (5) inside a button's rectangle
  calls `native_app_click(id)`, and a `ClientMessage` (33) ends the loop.
  Only `screen`, `title`, `label`, `button`, `set`, `close` and `run` compile
  on Linux; other `App.*` calls are `E177`. The core X font is 8-bit, so only
  Latin captions show; one window only, `DISPLAY=:N` only.
- **X11 ids and sizes on Linux.** Every GC and font id must fall inside the
  client's range (`rt_x11_new_id` hands out `base + n*4`; the window took
  `base | 1`), or the server answers `BadIDChoice`. `ImageText8` takes its
  font from the GC (`GCFont`), not from the request. `rt_x11_connect` must not
  write the screen's width and height over the window's `App.screen` size.
  Test with `DISPLAY=:99 Xvfb :99 -screen 0 800x600x24 -nolisten tcp` in WSL
  and `python3 tests/app/x11check.py window_close`. In WSL, `/tmp/.X11-unix`
  can be a read-only tmpfs: as root, `mount -o remount,rw /tmp/.X11-unix`.
- **Small remaining limits:** using a dynamic element in `min`/`max`
  (`min(ys[0], 1)`) is still `E177`. Linux DNS names are resolved at run time
  (see the request bullet below). On Linux, `https://` is still refused
  (`E177` constant, `E080`/`E081` run time).
- **`Terminator::Branch` carries `line` and `target`.** `line` is the
  condition's line (a `null` condition raises `E043` with it); `target` is the
  block the raise leaves through (the innermost handler or the function's
  escape block). A new `Branch` constructor must set both, and `dce.rs` must
  keep `target` reachable or the label is undefined.
- **A `null` is a run-time error, not a refusal.** `if (null)` raises `E043`
  with the line; `abs`/`sqrt`/`floor`/`ceil`/`round`/`sum`/`min`/`max` of a
  static `null` raise the no-line `E110`. All are catchable. A dynamic value
  compared with `null` compiles: equality uses the run-time tag (`True` only
  for `TAG_NULL`); ordering raises line-bearing `E042` from `rt_dyn_cmp` /
  `rt_dyn_e042`. In `gen.rs` the dynamic compare branch must come before the
  static `null` shortcut (`left == Kind::Null` etc.). `min`/`max` evaluate
  every argument left to right before the raise (`Null` args are accepted
  only as `Kind::Null`; a dynamic element is still refused).
- **The route table is filled while the program runs.** `routes::collect`
  checks literal paths at build time and returns only those; `routes::handlers`
  lists every handler name in first-seen order (used by `request_params` and
  `native_dispatch`). Every registration statement emits a call to
  `rt_route_add` (`runtime/route_add.rs`), which checks and appends to the
  `.data` arena (`1 + 5 * MAX_ROUTES` words, `MAX_ROUTES = 256`). `shape` is the path with each `:name` removed; `native_match` walks the table (literal
  paths first, then patterns). `rt_http_find` takes raw bytes, not an interned
  descriptor: pass a `data.blob(b":")` (the `Allow` pattern check had this bug
  and was fixed in 8J-1).
- **Windows dialogs (8K-1).** `MessageBoxW`/`GetOpenFileNameW` take wide
  strings; `rt_app_utf16` returns `{len, units}` so text is `rax + 8`, while
  `data.blob(&wide(...))` titles are raw wide bytes (no prefix).
  `OPENFILENAMEW` is 152 bytes on x86_64 (`lpstrFile` 48, `nMaxFile` 56,
  `lpstrTitle` 88, `Flags` 96); `lstrlenW` is imported from kernel32 and
  `GetOpenFileNameW` from comdlg32. A MessageBox's OK button has control id 2
  (same as IDCANCEL); its buttons are clicked with `BM_CLICK` on the child
  `Button` window, not by posting `WM_COMMAND` to the dialog without `lParam`.
- **`rt_print_str` reads its descriptor in `rax`, not `rdi`.** `rt_app_fail`
  takes the line in `rdi` and has to `mov rax, rdi` before calling it
  (fixed in 8J-2; the pre-existing fail path segfaulted).
- **`rt_app_widget` stack slots start uninitialized.** The caption wide
  block at `-64` must be zeroed on every path that skips the caption (kind
  >= 6, a `0` caption): `CreateWindowExW` reads it and a stale pointer can
  crash the process (fixed in 8K-2).
- **List widgets (8K-2).** `choice` = kind 6 → `ComboBox` (`CBS_DROPDOWNLIST`,
  150x26), `listbox` = kind 7 → `ListBox` (`LBS_NOTIFY`, min 24x24); the item
  list descriptor travels in the caption slot (`rdx`) with len at `+8` and
  pairs `{tag, word}` at `+16`. `SendMessageW(hwnd, msg, wParam, lParam)`:
  CB_ADDSTRING 0x143, CB_RESETCONTENT 0x14B, CB_GETCOUNT 0x146, CB_GETCURSEL
  0x147, CB_GETLBTEXT 0x148, CB_GETLBTEXTLEN 0x149, CB_SETCURSEL 0x14E;
  LB_ADDSTRING 0x180, LB_RESETCONTENT 0x184, LB_SETCURSEL 0x186, LB_GETCURSEL
  0x188, LB_GETTEXT 0x189, LB_GETTEXTLEN 0x18A, LB_GETCOUNT 0x18B. A list
  descriptor's length is at `+8` (word 0 is `TAG_LIST`), unlike a string
  descriptor's length at `+0`.   `rt_app_get` must send kinds 6 and 7 to the
  selected-item path (`CC_L` for kind 6, not `CC_NE`).
- **Tables (8K-3).** Kind 8 is a `ListBox` whose lines are the header (when
  non-empty) then the rows joined by `" | "` via `rt_join_seq`. Widget record
  is `WIDGET_RECORD = 64` bytes: `{ id, hwnd, kind, x, y, w, h, data }`, where
  `+56` points to a 16-byte `{ headers, rows }` block (0 for other kinds).
  Rows are normalized by `rt_app_table_rows` into list-of-lists of text
  descriptors; a flat element becomes a one-cell row. `set(table, value)`
  accepts `TAG_INT` only (-1 clears); a selected display line maps to row
  `line - (headers len > 0 ? 1 : 0)`. `get(table)` returns a pair tagged
  `TAG_LIST` (new `app_get_list_pair`), not `TAG_STR`. `items` is typed with
  `Shape::list(Shape::Unsettled)` so choice items and table rows both work.
  appcheck must wait until the child controls exist: the window is created
  before its widgets (a fixed race in `lists_check`/`table_check`).
- **`App` graphics (8K-4).** Widget kinds 9 = `canvas`, 10 = `image`, both
  child windows of class `AkkharaAppWindow` painted in `WM_PAINT` by
  `rt_app_paint` (returns 1 if it painted, 0 → `DefWindowProcW`). Record
  `+56` holds the canvas shape block `{count, capacity, 64-byte shapes}`
  (max 256: type, colorref, a, b, c, d, text desc) or the image block
  `{bitmap, path}`. `rt_app_color` parses names/hex at run time (bad → E125).
  **`FillRect` is in `user32.dll`**, not gdi32; imports must be one contiguous
  run per DLL in PE order (user32 fields before the comdlg32 entry). GDI+
  status is 32-bit: `shl rax, 32` then `test` before jumping. GDI+ calls use
  the Win64 ABI `rcx`/`rdx`/`r8` (GdiplusStartup(token, input, NULL)); the
  24-byte `GdiplusStartupInput` has version 1. `appcheck` probes need picture
  files copied beside the script (`Probe(..., files=("sample.png",))`).
- **`App` style (8K-5).** Widget records are 96 bytes: `+64` fg, `+72` bg
  (`STYLE_UNSET = -1`), `+80` brush, `+88` font; init the two colours to -1
  at creation. Colours reach controls through the parent's `WM_CTLCOLOR*`
  handler (must return a brush). `App.number` returns a fresh dynamic pair
  (`TAG_INT`/`TAG_FLOAT`), so it is usable in arithmetic through the tagged
  runtime path; float printing adds `.0` (`-7.0`). `CreateFontW` takes 14
  arguments (4 registers + 10 stack); height is `-size`. `color` accepts a
  missing last argument (`native_library_optional_last`) and `null` parts.
- **Linux test run (8L).** WSL Kali with rustup (`~/.cargo/bin`) runs
  `cargo test --test native` in ~10 min; set `CARGO_TARGET_DIR=/home/Ko/akk-target`
  and invoke through a script that resets PATH (the Windows PATH breaks bash
  parsing). The App window test skips on Linux. `dyn_into_int` first failed
  only on Linux: `gen.rs` compound dynamic float branch called
  `movq_gpr_xmm(XMM1, R10)` (which moves GPR <- XMM) instead of
  `movq_xmm_gpr(XMM1, R10)`; stale XMM1 gave OS-dependent output. Use
  `movq_xmm_gpr(xmm, gpr)` for xmm <- gpr. Expected output in `main.rs` had
  recorded the broken `3.0`; corrected to `5.5`.
- **`App` events (8K-6).** `on_key`: key table `{hwnd, vk, callback_id}`
  (24 B, 32 max) filled by `rt_app_on_key`, which parses the name against
  `KEY_NAMES` (interned like `COLORS`). `every`: timer table `{hwnd, id, ms,
  callback_id}` (32 B, 32 max, id 300+index) + `SetTimer`; wndproc answers
  `WM_TIMER`. Key presses are handled **in the `rt_app_run` message loop**
  (check `MSG.message` at +8 masked to 16 bits, wParam at +16, hwnd at +0)
  so keys can be consumed before Translate/Dispatch; only the active window's
  bindings/timers run. `backend::app` collects callback names from button arg
  4 and on_key/every arg 2 into one id space (`100 + index`, `native_app_click`).
  App callbacks now read top-level bindings (button, `on_key`, `every`): `App.run`
  builds a capture descriptor per callback from the frame that calls it and
  `native_app_click` passes it in `r11`, so `probe_app.akk` and `probe_events.akk`
  may use `kl`/`w`/`lbl` globals. Compare stdout lines for event tests
  (`probe.lines`); label text is checked with `GetWindowTextW`.
- **`App` windows are records, not one slot (8J-2).** `windows` arena holds
  16-byte `{id, hwnd}` records up to `MAX_WINDOWS = 16`; window and widget
  handle ids share `next_id`; `rt_app_window_lookup` maps a window handle to
  its record. `App.run(w)` sets `active` to w's hwnd, shows every open
  window, and only `WM_DESTROY` of the active hwnd posts the quit; other
  windows' `WM_COMMAND` clicks are ignored.
- **A `request` host name is resolved where the request is sent.**
  `Endpoint` keeps `Host::Address` (image `sockaddr`) or `Host::Name`.
  On Windows names go through `rt_net_lookup` → `gethostbyname`.
  On Linux `rt_net_lookup` resolves names at run time with raw syscalls:
  check `/etc/hosts`, read the first `nameserver` from `/etc/resolv.conf`,
  then fall back to `8.8.8.8` and `1.1.1.1`. Send a UDP DNS A query and parse
  the answer. A Linux build no longer refuses a host name.
  Resolver gotchas: Linux `SOCK_DGRAM` is `2` (`1` is stream); load the saved fd
  into `rdi` before `read` for both `/etc/hosts` and `/etc/resolv.conf`; save
  and restore `R12`–`R15` in `rt_net_lookup`; reset `R9` to the buffer base at
  each digit step (`r_dig`). `tests/request/requestcheck.py` expects a Linux
  host name to resolve.
- **Myanmar block syntax**, e.g. if: `အကယ်၍ (cond) ဖြစ်လျှင် ... မဟုတ်လျှင် ... ပြီး။`
  Terminator is `ပြီး။`; `ပြီးလျှင်` is `E001`. Statements end at `။`/`;`, never
  at a line break.
- **Analyzer shape is a lattice.** `Kind` (`Int`, `Float`, `Bool`, `Str`,
  `List`, `Tuple`, `Set`, `Dict`, `Object`, `Dynamic`, `Null`, `Fn`) and
  `Shape` settle by a fixpoint. Different element shapes widen to `Mixed`
  (dynamic elements); a binding still refuses a mixed kind.
- **Runtime values are tagged pairs** (tag in one register, word in another).
  `load_pair` puts the tag in `r9` and the word in `r10`.
- **Fixtures write executables.** Running `akk build` on a fixture leaves an
  untracked `.exe` (Windows) or extensionless ELF (Linux) under
  `tests/native/fixtures/build/`, and sometimes beside the fixture — delete
  untracked outputs after a manual run. Do not delete tracked `.exe` files in
  that folder.
- **Linux `file.read` buffer.** `emit_linux_read` in `src/runtime/file.rs`
  must allocate the initial 8200-byte buffer (`rt_alloc`) before the read
  loop; starting with a zero pointer gave `EFAULT` (`E140 ... os error 14`).
- **Build cache timestamps.** `build_is_current` (`src/cli/build.rs`) treats
  an input with the same mtime as the output as stale (`out_time > newest`),
  because a quick source edit can share a clock tick with the build. Two
  Linux-only test fixes came with this: `legacy_bundle` in `tests/build.rs`
  sets mode 755 on Unix, and the arity test's rebuild now always runs.
- **Exit codes matter**: a refusal writes no executable and exits non-zero; an
  uncaught run-time error exits 1 and writes `E0xx လိုင်း N တွင် ...`.
- Warnings currently in the tree (unused `HashSet`, `raised_error`, `data`,
  `line`) are pre-existing; do not treat them as new breakage.
- `cargo fmt` is not enforced by the tests; match the surrounding style.
- **Windows WinHTTP imports (N5-1).** A Windows program that sends a request
  (`request_url::uses`: `HttpGet` or a `request` `LibCall`) imports 9
  `winhttp.dll` entry points (`WinHttpOpen`, `WinHttpConnect`,
  `WinHttpOpenRequest`, `WinHttpSendRequest`, `WinHttpReceiveResponse`,
  `WinHttpQueryHeaders`, `WinHttpReadData`, `WinHttpQueryDataAvailable`,
  `WinHttpCloseHandle`), reserved last in `runtime/mod.rs` so slots stay one
  contiguous run. A program without `request` imports no `winhttp.dll`.
  `request_url::parse` splits `https://` (`Scheme::Https`, default port 443,
  `Host` header omits the default port). `runtime/http_url.rs` sets `S_HTTPS`
  (-300); on Windows with `request` it takes the WinHTTP branch, on Linux it
  jumps to `hu_https_stub` (E080/E081). The UTF-16 helper is
  `rt_winhttp_utf16` (uses `file_api.multi_to_wide`).
- **Moved Windows target and integration tests.** With
  `CARGO_TARGET_DIR=D:/akk-target-win`, an already-built integration test
  binary can keep the old `env!("CARGO_BIN_EXE_akk")` path (from when the
  target was on C:), so all tests fail with `read akk: NotFound`. Run
  `touch tests/build.rs` (or `cargo clean --test build`) before rerunning.
- **Windows WinHTTP runtime (N5-2).** `rt_winhttp_request(parts, body)` takes
  a 7-word `parts` block (`method`, `host`, `port`, `target`, `headers` or 0,
  failure message, identity) and a body text descriptor or 0. It calls the 9
  WinHTTP imports in order: `WinHttpOpen` (agent `Akkhara`, access type 0 =
  default proxy), `WinHttpConnect`, `WinHttpOpenRequest` with
  `WINHTTP_FLAG_SECURE` (0x00800000), `WinHttpSendRequest`,
  `WinHttpReceiveResponse`, `WinHttpQueryHeaders` (`0x20000013` = status code
  as a number), `WinHttpQueryDataAvailable`/`WinHttpReadData` (32 KiB cap),
  `WinHttpCloseHandle` (request, connect, session). Success builds the
  `request-response` object (status, body, ok = status < 400); failure closes
  handles and raises `E080`/`E081` through `rt_raise_panic`. Certificate
  validation, proxy and host resolution are WinHTTP's; there is no
  cert-ignore option.
- **Target-aware https (N5-2).** `request_url::check`/`check_post` take a
  `Target`: `Target::WindowsX86_64` accepts `https://` (constant and dynamic
  via WinHTTP), Linux still refuses with `E177` (TLS). The analyzer calls
  `request_url::parse` directly (target unknown there); `gen` does the target
  check with `self.target`. Constant https blocks are built by
  `Gen::winhttp_block`; dynamic https in `runtime/http_url.rs` skips address
  lookup for https and only emits the WinHTTP branch when
  `target == Windows && uses_request` (so plain programs and manual
  `runtime::emit` tests do not reference `rt_winhttp_request`).
  `Endpoint::connect_host()`, `target()` and `winhttp_headers(post)` supply
  the WinHTTP parts; headers carry Basic auth and POST Content-Type.
- **Windows test gotchas.** Git Bash rewrites `/CN=...` in `openssl req -subj`
  into a Windows path; use `MSYS2_ARG_CONV_EXCL='*'` and run openssl from the
  temp directory with relative file names. Native Windows `openssl` does not
  understand `/tmp/...` paths; use `cd` + relative paths or `cygpath -w`.
- **Whatever runs `tests/native/main.rs` is slow but alive.** The long test
  (`built_programs_match_the_interpreter`, 92 cases × 2 modes) prints nothing
  while it works; watch `target/native-tests/` for the newest directory, or
  leave the run in the background and poll its log. Do not kill it because a
  `ps` listing shows no `akk` child: the test-exe only spawns `akk` in short
  bursts.
- **https checks in `requestcheck.py` (N5-3).** The driver writes a one-day
  self-signed certificate with `openssl` into its temp dir and starts an `ssl`
  server on `127.0.0.1:8797` (`TlsRecorder` records the first byte). A compiled
  constant `https://127.0.0.1:8797/a` GET must exit 1 with `E080`, the POST
  with `E081`, and the server must see `0x16` (TLS ClientHello) each time: a
  plain HTTP request never arrives, which shows validation is on. Where no TLS
  stack is linked (Linux) those builds are refused with `E177` (TLS), and the
  driver accepts that branch too. `https_ok.akk` reads a constant public
  `https://` URL (`AKK_HTTPS_URL`, default `https://example.com/`) and must
  print what the interpreter prints; when the interpreter cannot reach it
  either (no network) the check is skipped with a note. The native fixture is
  `tests/native/fixtures/request_https.akk` now (builds on Windows, `E177` on
  Linux), not `request_https_refused.akk`.
