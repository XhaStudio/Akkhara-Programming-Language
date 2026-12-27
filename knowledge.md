# Akkhara (`akk`) — project knowledge

## What this is

Akkhara is a programming language with Myanmar and English (`eng`) syntax.
This repository is its Rust compiler (`akk`). It compiles source to native
x86-64 machine code (PE on Windows, ELF on Linux, Mach-O on macOS x86-64) with
its own MIR, encoder and object writers. There is no interpreter: `akk file.akk`
compiles then runs the executable, and `akk build` writes it.

- Binary: `akk` (`src/main.rs`), version in `Cargo.toml` (currently 3.1.16).
- Language reference: `README.md`. Keywords: `KEYWORDS_AND_FUNCTIONS.md`.
- Plans/status: `unsupported.md` (native backend gaps), `type_plan.md`,
  `Backend.md`, `Step.md`, `Release.md`, `CHANGELOG.md`. `Step.md` records each
  completed step and its check results.
- Current type plan: TS-1..TS-5 and PM-1..PM-4 done (match + patterns, exhaustiveness, lowering/codegen). T-1 `akk fmt` initial (token normalizer + --check). T-2 `akk lint` complete (import resolution + library prefix + --deny). T-3 `akk test` complete (helpers `expect_eq`, `expect_true`, `expect_error`, pass/fail summary, filter, exit codes). T-4 `akk lsp` initial (stdio JSON-RPC, document sync, diagnostics, warnings). T-5 runtime stack trace initial (`--stacktrace` flag prints function chain; default unchanged). Next: T-4 completion (hover/definition/completion), improve T-1 fmt.
  Enums use `enum Name { Variant, Variant(Type) }` or Myanmar
  `အမျိုးအစားခွဲ Name သည် Variant, Variant(Type) ပြီး။`; variants are constructed
  as `Name.Variant` / `Name.Variant(args)` (including `Option.Some`, `Option.None`,
  `Result.Ok`, `Result.Err`). At runtime an enum value is an object with class
  `Name`, field `variant`, and payload fields `arg0`, `arg1`, ... .

## Where the code lives

| Path | Role |
|---|---|
| `src/frontend/` | lexer and parser (Myanmar and `eng` spellings) |
| `src/scope/`, `src/types/`, `src/sema/` | names/captures, type model and checker, warnings |
| `src/ir/` | AST → HIR → MIR (`lower.rs`), MIR types (`mir.rs`), dump |
| `src/opt/` | MIR optimizer passes (`--no-opt` skips them) |
| `src/backend/` | `Backend` trait and pipeline; `x86_64/` analyzer (`mod.rs`), selection (`sel.rs`), lowering (`gen.rs`), encoder; `object/` PE/ELF/Mach-O; `link/`; aarch64 skeleton |
| `src/runtime/` | runtime routines emitted into images (printing, heap, dynamic values, collections, http, app) |
| `src/value/` | value model and canonical `E0xx` sentences |
| `src/stdlib/` | `request`, `ကျပန်း`, `အချိန်`, `json`, `file`, `server`, `App` |
| `src/cli/` | `run`, `build`, `new`, `install`, `report`, `ir`, `lint`, `test`, etc. |
| `src/diagnostics/` | error codes and rendering |
| `src/shared/errors.rs` | shared error text and `E177` refusal wording |
| `tests/` | `build.rs`, `cli.rs`, `cli_project.rs`, `docs_collections.rs`, `parity/`, `native/`, fixtures, Python drivers |
| `docs/` | `ARCHITECTURE.md`, `COLLECTIONS.md` (samples are tested) |
| `.github/workflows/` | `ci.yml` (matrix), `macos.yml` (`macos-15-intel` native test), `release.yml` |
| `unsupported.md` | native backend unsupported list, addressed items and next step |

## Commands

On this Windows machine use the GNU toolchain:

```bash
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
cargo build --bin akk       # or: cargo build --release
./target/debug/akk.exe path/to/prog.akk
./target/debug/akk.exe build path/to/prog.akk
./target/debug/akk.exe ir path/to/prog.akk
./target/debug/akk.exe test [dir] [--filter <name>]
./target/debug/akk.exe lint path/to/prog.akk [--deny]
```

Tests:

| Command | Covers |
|---|---|
| `cargo test --bin akk` | unit tests (~304, includes analyzer/backend/runtime tests) |
| `cargo test --test cli` | CLI behavior (~11) |
| `cargo test --test build` | build/project tests (~42) |
| `cargo test --test parity` | fixture native-vs-golden checks (~3 tests, ~95 s) |
| `cargo test --test docs_collections` | every sample in `docs/COLLECTIONS.md` |
| `cargo test --test native` | long native fixture suite (~18 min on this Windows host; 31 tests) |
| `cargo test --bin akk backend::x86_64::tests` | fast analyzer unit tests |
| `python tests/app/appcheck.py` | Windows App driver (needs a built `akk`) |
| `python tests/request/requestcheck.py` | request/HTTP/TLS probes |
| `python tests/server/servercheck.py`, `nativecheck.py` | server probes |

- The native suite is slow; run it in the background with output to a log and
  poll the log (a terminal call times out at ~290 s).
- On this Windows host the C: drive is small; `CARGO_TARGET_DIR=D:/akk-target-win`
  can move the target cache. After moving it, `touch tests/build.rs` if test
  binaries keep an old `CARGO_BIN_EXE_akk` path.
- Linux checks run under WSL Kali. The Windows PATH breaks its bash, so invoke
  through a login shell with `PATH=$HOME/.cargo/bin:$PATH` and a Linux
  `CARGO_TARGET_DIR`. Linux `App` tests need Xvfb (`DISPLAY=:99`).
- Python drivers take `AKK=path/to/akk` (default `target/debug/akk.exe`).
- CI (`.github/workflows/ci.yml`) runs plain `cargo test` on Ubuntu, macOS and
  Windows. `.github/workflows/macos.yml` runs `cargo test` on
  `macos-15-intel` (the x86_64 Mach-O backend). Use
  `export RUSTUP_TOOLCHAIN=...` on this machine as shown above.

## Conventions and gotchas

- **Plan-driven work.** Read `type_plan.md` and `Step.md` for the current step.
  Record the check in `Step.md` when a step lands and keep the plan/status docs
  in sync. Do not break untyped programs or existing `E101`/`E103` behavior;
  the type checker must remain permissive when no annotations exist.
- **Refusals are `E177`.** Backend refusals go through `unsupported(...)` in
  `src/backend/x86_64/mod.rs`; wording lives in `src/shared/errors.rs`. Runtime
  errors must use the value model's canonical `E0xx` sentences so native and
  reference behavior match. Dynamic builtins dispatch on the stored tag
  (`TAG_LIST`, `TAG_DICT`, `TAG_STR`, `TAG_INT`, `TAG_FLOAT`, ...) in `gen.rs`,
  wrap the answer in a tagged pair when the result is `Dynamic`, and raise
  `E110` with the kind name for other tags. Supported dynamic operations include
  collection store/for/reverse/slice/push/pop/remove/insert/sort/keys/values/
  entries/sum plus text `trim`/`upper`/`lower` and numeric `abs`/`floor`/`ceil`/
  `round`. A method call on a run-time receiver goes through a generated
  dispatcher (`ensure_dyn_method_dispatcher` in `src/ir/lower.rs`): a class with
  the method and matching arity is called, another arity raises `E033`, a
  missing method raises `E031`, and an unknown/null receiver raises `E031`.
  A method whose first parameter is `self`/`အတု` binds `class_self` while its
  body is lowered, so `အတု <field> သည် ...` writes the receiver's field; the
  same path works through a dynamic receiver, where a non-object raises `E083`.
  A known-class receiver that lacks the method also falls through to this
  dispatcher, so it raises `E031` at run time with the call line instead of a
  build refusal. A void method is detected by scanning its body for a `return`
  with a value; the dispatcher returns `null` on void branches when some other
  fitting method returns a value, so mixed return/no-return paths do not trip
  the analyzer.
  A condition that is an object is the value model's `E043` at run time, and a
  dynamic condition checks its tag for `TAG_BOOL` and raises `E043` with the
  kind name through `rt_dyn_condition_err` for any other tag.
  `{အတု <field>}` in a constructor reads the object being built; in a method
  it reads the receiver's field (`class_self`), including through a run-time
  receiver. Outside a class it raises `E060` at run time (catchable); the
  fieldless `{အတု}` raises `E058` (`E059` for an empty field name). Object
  equality compares printed forms (`rt_obj_eq`), used by `rt_value_eq` and
  direct `==`/`!=`; ordering an object raises `E042` at run time.
  Conversion builtins (`str`/`စာ`/`စာသား`, `int`/`ကိန်းပြည့်`,
  `float`/`ဒဿမ`/`ဒဿမကိန်း`, `bool`/`ဘူလ်`/`ဘူးလ်`/`ဘူ`, `ကိန်း`/`digits`)
  follow the value model's `convert_value`; `MIR` `Call` carries its source
  line so a failed conversion raises the canonical `E055` sentence (catchable),
  and `src/runtime/convert.rs` implements the parsing/dispatch and error text.
  Float text parsing uses an x87 extended-precision path plus the generated
  power-of-ten table `src/runtime/convert_table.rs` to match Rust's
  `str::parse::<f64>()` rounding. `ကိန်း` returns a dynamic tagged pair (int or
  float); `str` also renders collections through `rt_str_dynamic`.
  `HirStmt::Panic` and `HirExpr::Panic` lower to `MirInst::Panic` (catchable,
  canonical uncaught sentence with no `E178` wrapper) and are the path for
  these runtime errors.
  Wrong-kind uses on settled values now compile and raise the value model's
  runtime error at the statement/call line: indexing/slice/insert/remove with
  a non-int index raises `E048` (integral float and dynamic int still work),
  `len()` of a non-collection raises `E110` (`null` keeps its no-line form),
  iterating a non-iterable raises `E045`, and ordering a bool or a bool against
  another kind raises `E042`. Index operands in analysis (`learn_index_operand`)
  are never forced to int; keep the runtime-raise skip label so failed checks
  do not run the operation or clobber live registers (`rt_raise_panic` uses
  `r8`/`r11`). Update `unsupported.md` after each item and add a fixture plus
  `CASES` entry in `tests/native/main.rs`.
- **Mixed-kind returns are boxed.** A function that returns different kinds
  on different paths (for example an object on one path and `null` on another)
  has a `Dynamic` result. Each return path with a settled kind is boxed into a
  `{ tag, word }` pair in `sel.rs` (`Terminator::Return`), and the caller reads
  it as dynamic. `rt_print_dynamic` writes the dynamic tags it knows, including
  `null` and `True`/`False`.
- **Fixtures and tests.** Native `CASES` in `tests/native/main.rs` name a
  fixture under `tests/native/fixtures/<name>.akk` and its exact stdout. A case
  removed from `REFUSED` needs a positive fixture and a `CASES` entry. Parity
  fixtures under `tests/fixtures/` are listed in
  `tests/parity/expectations.txt` as `match` or `refuse`.
- **Myanmar syntax.** Statements end at `။` or `;`, not at a line break. Blocks
  use `ပြီး။`; `အကယ်၍`/`ဖြစ်လျှင်` form conditionals. English `eng` spellings
  are also parsed. Parser helpers normalize bare else-if chains and check
  if-statement structure (`E097`–`E099`, `W009`).
- **Analyzer model.** `Kind` (`Int`, `Float`, `Bool`, `Str`, `List`, `Tuple`,
  `Set`, `Dict`, `Object`, `Dynamic`, `Null`, `Fn`) and collection `Shape` are
  solved by a fixpoint in `src/backend/x86_64/mod.rs`. Different kinds widen to
  `Dynamic`; different element shapes widen to `Mixed`. Dynamic values use
  `{ tag, word }` pairs; `load_pair` puts tag in `r9`, word in `r10`.
  `store_typed` boxes settled values when the destination is dynamic.
  Function-value sets are checked for matching arity/captures/result.
- **`null` is a runtime error, not a refusal.** `if (null)` raises `E043` with
  the condition line; builtins on static `null` raise no-line `E110`; dynamic
  `null` comparisons use the run-time tag (`E042` for ordering). All are
  catchable. Min/max evaluate arguments before raising.
- **Runtime and backend.** Values are tagged; printing takes the descriptor or
  tagged pair as emitted by the backend. `rt_print_str` reads its descriptor in
  `rax`. Windows `main` calls `rt_console_init` first for UTF-8 console output;
  Linux does not. Object/linker output is written by custom writers; no
  assembler or linker is used. Calls pass the first 6 arguments in registers
  and the rest on the stack; stack offsets use 32-bit displacements
  (`load_rsp32`/`store_rsp32`), so there is no fixed argument count limit.
- **Platform limits.** `https://` works on Windows via WinHTTP only; Linux
  refuses TLS (`E177` at build, `E080`/`E081` at run time). Linux `App` supports
  a small X11 subset (`screen`, `title`, `label`, `button`, `set`, `close`,
  `run`); other App calls are `E177`. macOS x86-64 has a Mach-O writer and is
  checked by `.github/workflows/macos.yml` on `macos-15-intel`; local execution
  is not verified yet and macOS arm64 has no backend (`E165`). `unsupported.md`
  lists the current gaps.
- **Fixture outputs.** Running `akk` directly on a fixture can leave an
  untracked executable under `tests/native/fixtures/build/` or beside the
  fixture; remove untracked outputs after manual runs. Do not delete tracked
  `.exe` files.
- **Build freshness.** `build_is_current` treats equal mtimes as stale
  (`out_time > newest`), so quick edits still rebuild.
- **Exit codes.** Refusal: non-zero and no executable. Uncaught runtime error:
  exit 1 with `E0xx လိုင်း N တွင် ...`. Warnings print before running.
- **Warnings/style.** Many compiler warnings are pre-existing; do not treat
  them as new breakage. `cargo fmt` is not enforced by tests; match nearby code.
