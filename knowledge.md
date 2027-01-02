# Akkhara (`akk`) — project knowledge

## What this is

Akkhara is a programming language with Myanmar and English (`eng`) syntax.
This repository is its Rust compiler (`akk`, version in `Cargo.toml`, currently
3.1.18). It compiles source to native x86-64 machine code (PE on Windows, ELF
on Linux, Mach-O on macOS x86-64) with its own MIR, encoder, object writers and
linker. No assembler or linker tool is called. There is no separate runtime
interpreter: `akk file.akk` compiles then runs the executable, and `akk build`
writes it. The old test suite and fixtures compare against the removed
interpreter's saved output.

## Where the code lives

| Path | Role |
|---|---|
| `src/main.rs` | entry point; calls `cli::run` |
| `src/cli/` | `run`, `build`, `fmt`, `lint`, `lsp`, `test`, `check`, `new`, `install`, `update`, `ui`, `progress` |
| `src/frontend/` | lexer and parser (`ast/`, `lexer/`, `parser/`) for Myanmar and `eng` syntax |
| `src/scope/`, `src/sema/`, `src/types/` | names/captures, warnings, type checker; several `types/*` files are placeholders |
| `src/ir/` | AST → HIR → MIR (`lower.rs`), MIR types (`mir.rs`), dump |
| `src/opt/` | MIR optimizer: const fold, DCE, inline, strings (`--no-opt` skips them) |
| `src/backend/` | `Backend` trait; `x86_64/` analyzer (`mod.rs`), selection (`sel.rs`), codegen (`gen.rs`), encoder; `object/` PE/ELF/Mach-O; `link/`; `aarch64/` skeleton; `app`, `routes`, `request_url` |
| `src/project/` | `akk.toml` manifest, projects, `use` library resolution, bundle probe |
| `src/runtime/` | machine-code routines emitted into images (printing, heap, dynamic values, collections, http, app, raise) |
| `src/value/` | value model and canonical `E0xx` sentences |
| `src/text/` | grapheme-cluster rules for string count/index/slice |
| `src/stdlib/` | `request`, `ကျပန်း`, `အချိန်`, `json`, `file`, `server`, `App` |
| `src/diagnostics/`, `src/shared/` | error code registry (`codes.rs`), rendering, shared error text and `E177` refusal wording |
| `tests/native/` | `main.rs` (`CASES` + exact stdout), `fixtures/*.akk` |
| `tests/parity/` | `expectations.txt` (`match` or `refuse <keywords>`), `golden/` |
| `tests/build.rs` | build/project tests |
| `tests/app/`, `tests/server/` | Windows App driver `tests/app/appcheck.py`; server probes (saved `.akop`); `tests/fixtures/` holds saved `.akop` transcripts only |
| `docs/` | `ARCHITECTURE.md`, `COLLECTIONS.md` (samples are tested), `adr/`, `releases/` |
| `unsupported.md`, `Backend.md`, `CHANGELOG.md`, `Step.md`, `type_plan.md`, `plan.md`, `error.md` | gaps, design, history, plans, error reference |

Language reference: `README.md`. Keywords: `KEYWORDS_AND_FUNCTIONS.md`.

## Commands

On this Windows machine use the GNU toolchain:

```bash
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
cargo build --bin akk       # ~10 s; debug binary at target/debug/akk.exe
cargo build --release       # LTO, stripped, target/release/akk.exe
./target/debug/akk.exe path/to/prog.akk
./target/debug/akk.exe run path/to/prog.akk
./target/debug/akk.exe build path/to/prog.akk [--no-opt]
./target/debug/akk.exe ir path/to/prog.akk
./target/debug/akk.exe test [dir] [--filter <name>]
./target/debug/akk.exe lint path/to/prog.akk [--deny]
./target/debug/akk.exe fmt path/to/prog.akk [--check]
./target/debug/akk.exe check path/to/prog.akk
./target/debug/akk.exe lsp
./target/debug/akk.exe report | install | update | uninstall
```

Flags accepted anywhere: `--no-warn`, `--no-opt` (both build forms),
`--stacktrace`. `--vm` is refused by name.

Tests:

| Command | Covers |
|---|---|
| `cargo test --bin akk` | unit tests (~304: analyzer, backend, runtime) |
| `cargo test --bin akk backend::x86_64::tests` | fast analyzer unit tests |
| `cargo test --test build` | build/project tests |
| `cargo test --test native <name>` | one native fixture group |
| `cargo test --test native` | long native fixture suite (run in background to a log; do not run for a small change) |
| `python tests/app/appcheck.py` | Windows App driver (see the script's header; `tests/app/` is untracked on this host) |

- In the current working tree `tests/native/fixtures/catch_code.akk` is missing,
  so `built_programs_match_the_interpreter` stops before its first case. There
  are 95 native `.akk` fixtures. Verify a new fixture directly with `akk`,
  `akk build`, and `akk build --no-opt`, removing the `.exe` and `.akop` it
  leaves (`.akop` is gitignored; `.exe` beside a fixture is untracked).
- `tests/fixtures/` holds only `.akop` transcripts now; a parity entry must
  point at a real fixture.
- `CARGO_TARGET_DIR=D:/akk-target-win` can move the target cache if `C:` is
  small. After moving it, `touch tests/build.rs` if test binaries keep an old
  `CARGO_BIN_EXE_akk` path.
- Linux checks run under WSL Kali via a login shell with
  `PATH=$HOME/.cargo/bin:$PATH` and a Linux `CARGO_TARGET_DIR`; Linux `App`
  tests need Xvfb (`DISPLAY=:99`).
- CI (`.github/workflows/ci.yml`) runs `cargo test` on Ubuntu/macOS/Windows;
  `macos.yml` runs it on `macos-15-intel` for the Mach-O backend; `release.yml`
  builds release archives. `.cargo/config.toml` delays Windows DLL loads.

## Conventions and gotchas

- **Plan-driven work.** Read `type_plan.md`, `Step.md`, `unsupported.md` for the
  current step. When a step lands, record its check in `Step.md` and keep
  `unsupported.md`, `CHANGELOG.md` and plan docs in sync. Do not break untyped
  programs or existing `E101`/`E103` behavior; the type checker stays permissive
  when no annotations exist. `unsupported.md` has a "Next step" section and an
  "Already addressed" list.
- **Refusals are `E177`.** Backend refusals go through `unsupported(...)` in
  `src/backend/x86_64/mod.rs`; wording lives in `src/shared/errors.rs`. Build
  refusals exit non-zero and write no executable.
- **Runtime errors match the value model.** Native runtime errors use the
  canonical `E0xx` sentence from `src/value/` (builtin detail text in
  `src/shared/errors.rs`) with the source or call line, and are catchable (a
  `try`/`catch` clause takes the code). A wrong-kind use on a settled value is
  a run-time error, not a build refusal: ordering a bool or object raises
  `E042`; a non-bool condition or `!` raises `E043`; arithmetic on an
  object/null raises `E040`; non-collection index/store raises `E051`;
  iterating a non-iterable raises `E045`; `len()` of a non-collection raises
  `E110` (`null` keeps its no-line form); a bad index operand raises `E048`.
  `min`/`max` with a non-number raise `E110`; `abs`, `floor`, `ceil`, `round`
  and `sqrt` of a settled non-number compile and raise `E110` at run time with
  the call line and kind name. A call through a function value with too few or
  too many arguments raises `E033` with the call line and both counts
  (arguments are not evaluated). `file.write`/`file.append` spell any value
  with display rules (`to_str` in `gen.rs`). A non-text `json.parse` argument
  raises `E129`; a non-text file write path raises `E144`; a non-text route
  path raises `E130`; a non-text `request` URL raises `E079`. Each checks a
  run-time value by its tag first.
- **Non-text dict keys.** Native dicts store text keys only. A non-text dict
  literal raises `E185` with the literal line. A dict index read with a
  non-text key raises `E053` with the key's `repr`; a dict index write with a
  non-text key raises `E185` with the key's kind name. Both are catchable with
  the statement line, and the dict stays unchanged. A run-time key is handled
  by its tag: text keys look up/store normally, non-text raises the same errors.
  A store through a dynamic base with a dynamic key handles the key by its tag:
  text stores into a dict, int and integral float become a sequence position,
  and another tag raises `E185` for a dict or `E048` for a sequence or set.
- **Pattern for a run-time raise on an expression**: add `line` and `target` to
  the `MirInst` variant (`mir.rs`), set `target = raise_target(builder, ctx)` in
  `lower.rs`, remap `target` for reachability and renumbering in `src/opt/dce.rs`
  (`MirInst::Not { target, .. }` arms), in the analyzer (`mod.rs`
  `learn_instruction`) learn the operand's settled kind and still learn a result
  kind, in `gen.rs` emit `raise_static` (or a runtime helper for dynamic tags)
  then `mov_imm32_zero(RAX, 0)` and `jmp fn{}.bb{target}`. Optimizer matches use
  `..` so new fields are fine.
- **Dynamic values.** `Kind::Dynamic` values are `{ tag, word }` pairs;
  `load_pair` puts tag in `r9`, word in `r10`. The analyzer
  (`src/backend/x86_64/mod.rs`) is a fixpoint over `Kind` (`Int`, `Float`,
  `Bool`, `Str`, `List`, `Tuple`, `Set`, `Dict`, `Object`, `Dynamic`, `Null`,
  `Fn`) and collection `Shape`; different kinds widen to `Dynamic`, different
  element shapes to `Mixed`. Dynamic arithmetic/ordering go through
  `rt_dyn_arith`/`rt_dyn_cmp`, conditions through `rt_dyn_condition_err`, and
  dynamic builtins dispatch on the stored tag in `gen.rs`, raising `E110` with
  the kind name for other tags. Dynamic helpers live in
  `src/runtime/dynamic.rs` (`Text`, `rt_dyn_e040`/`rt_dyn_e042`,
  `rt_dyn_kind_name`, `rt_raise_panic`).
- **Running native code.** `rt_raise_panic` clobbers `r8`/`r11`; jump past the
  operation on failure with a skip label. First 6 call arguments travel in
  registers, the rest on the stack; stack offsets use 32-bit displacements.
  Windows `main` calls `rt_console_init` first for UTF-8 console output.
- **Classes/objects.** Class instances use a heap block (`rt_obj_new`,
  `rt_obj_set` in `src/runtime/object.rs`); fields are `{tag, word}` pairs.
  `{အတု <field>}` reads the receiver's field inside a method (`class_self`);
  outside a class it raises `E060` (`E058` fieldless, `E059` empty name).
  Method calls on run-time receivers use a generated dispatcher
  (`ensure_dyn_method_dispatcher` in `lower.rs`): missing method `E031`, wrong
  arity `E033`, non-object `E083`. A method declared without `self` can be
  called through a dynamic receiver. Object equality compares printed forms
  (`rt_obj_eq`); ordering an object raises `E042`.
- **Enums.** `enum Name { Variant, Variant(Type) }` or
  `အမျိုးအစားခွဲ Name သည် ... ပြီး။`; variants are `Name.Variant(args)`
  (also `Option.Some`/`None`, `Result.Ok`/`Err`). At run time an enum value is
  an object with class `Name`, field `variant`, payload fields `arg0`, `arg1`,…
  Bad arity is `E182`, bad type `E181`.
- **Conversions** (`str`/`စာ`/`စာသား`, `int`/`ကိန်းပြည့်`, `float`/`ဒဿမ`,
  `bool`, `ကိန်း`) follow `convert_value` in `src/value/` via
  `src/runtime/convert.rs`; a failed conversion raises `E055` with the call
  line. Float text parsing uses an x87 path and `convert_table.rs`.
- **Myanmar syntax.** Statements end at `။` or `;`, not at a line break.
  Blocks use `ပြီး။`; `အစမ်း`/`စမ်းရန်` starts a `try`, `... ကို ဖမ်းပါ။`
  a catch clause. English `eng` spellings are also parsed. Exact syntax error
  wording lives in `src/frontend/parser/error.rs`; codes in
  `src/diagnostics/codes.rs`; `error.md` is the error reference.
- **Fixtures and tests.** Native `CASES` in `tests/native/main.rs` name a
  fixture under `tests/native/fixtures/<name>.akk` and its exact stdout. A case
  removed from `REFUSED` needs a positive fixture and a `CASES` entry. Parity
  fixtures are listed in `tests/parity/expectations.txt` as `match` or
  `refuse` with keywords.
- **Fixture outputs.** Running `akk` on a fixture leaves untracked executables
  under `tests/native/fixtures/build/` or beside the fixture, plus a `.akop`
  transcript; remove them after manual runs. Do not delete tracked `.exe`
  fixtures such as `tests/native/fixtures/build/methods.exe`.
- **Build freshness.** `build_is_current` treats equal mtimes as stale
  (`out_time > newest`), so quick edits still rebuild.
- **Exit codes.** Refusal: non-zero, no executable. Uncaught runtime error:
  exit 1 with `E0xx လိုင်း N တွင် ...`. Warnings print before running.
- **Platform limits.** `https://` works on Windows via WinHTTP only; Linux
  refuses TLS (`E177` at build, `E080`/`E081` at run time). Linux `App` has a
  small X11 subset (`screen`, `title`, `label`, `button`, `set`, `close`,
  `run`); other App calls are `E177`. macOS x86-64 has a Mach-O writer but is
  not verified locally; macOS arm64 and other aarch64 targets have no backend
  (`E165`). Built files from older versions that carry source are refused with
  `E159`/`E160`/`E179`. Test counts and fixture lists drift; trust `ls` and
  the code over old notes.
- **Warnings/style.** Many compiler warnings are pre-existing; do not treat
  them as new breakage. `cargo fmt` is not enforced by tests; match nearby code.
