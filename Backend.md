# Backend Plan — LLVM-like Pipeline and Interoperability with Other Languages

This plan has two parts that work together:

1. Restructure Akkhara's existing custom native backend into a modular, target-aware, pass-based pipeline. It does not adopt LLVM. It keeps the current MIR, the raw machine-code encoder, and the direct object writers.
2. Add interoperability with other languages (C, C++, Rust, Python, JavaScript): FFI calls, exports, embedding, marshalling, and callbacks.

The backend restructure does not by itself make Akkhara interoperate with other languages. It makes the interoperability work easier to add. The reasons are listed under "Why the Refactor Alone Is Not Enough".

## Goal

- Make each backend stage a separate module.
- Make targets selectable by a target triple.
- Make optimization and analysis runnable as ordered passes.
- Make adding a new CPU or OS a matter of adding one module.
- Keep the 281 unit tests and 11 CLI tests passing.

## Current State

- MIR is the common middle layer (`src/ir/mir.rs`).
- `src/backend/mod.rs` defines a `Backend` trait with `image()` and `executable()`.
- `src/backend/x86_64/` holds analysis, generation, and encoding in one module.
- `src/backend/object/` holds PE and ELF writers. They write complete executable images, not relocatable object files.
- `src/backend/link/` writes bytes to disk. It is not a symbol linker.
- `src/runtime/mod.rs` defines `Target` with two variants: Linux x86-64 and Windows x86-64.
- `finish()` in `src/backend/mod.rs` runs string lowering, analysis, optimization, then codegen.
- There is no FFI, no exported C ABI, and no embedding API. Native calls use only the hard-coded OS DLLs of built-in libraries (`kernel32`, `ws2_32`, `winhttp`, `user32`).
- A compiled Akkhara program is a standalone native executable (PE/ELF). Another program can only run it as a separate process.

## Pipeline Stages (target shape)

1. MIR (input)
2. Target-independent passes (string lowering, analysis, optimization)
3. Instruction selection (MIR -> target instructions)
4. Register allocation
5. Encoding (target instructions -> raw bytes)
6. Object writing (raw bytes -> PE/ELF/Mach-O)
7. Linking (write to disk, set executable bit)

The encoder still writes raw machine bytes. No external assembler or linker is needed.

## Why the Refactor Alone Is Not Enough

- The object writers produce complete PE/ELF executables. They do not produce relocatable object files that another linker can link.
- Akkhara functions do not follow the C calling convention. There is no `export` and no `extern` call.
- Akkhara string and value types use AKkhara's own tagged value model. There is no marshalling to C types.
- The linker stage only writes bytes to disk. It does not merge symbols.

What the refactor does give:

- The target triple chooses the ABI rules and the object format.
- Separate instruction selection and register allocation make it easier to emit System V AMD64 or Windows x64 calling convention code.
- Separate object writer and linker stages make room for relocatable object files and shared libraries.

The interoperability steps below are still required.

## Backend Steps (easiest to hardest)

### Step B-1: Document the pipeline (this file)

- Difficulty: easiest.
- Status: done (2026-12-22).
- Files: `Backend.md`.
- Actions: describe stages and module boundaries.
- Acceptance: file exists and is readable.

### Step B-2: Add a target triple

- Difficulty: easy.
- Status: done (2026-12-22) in `src/runtime/mod.rs`.
- Files: `src/runtime/mod.rs`, `src/backend/mod.rs`.
- Actions:
  - Add `TargetTriple { arch, vendor, os, abi }`.
  - Map `Target::LinuxX86_64` and `Target::WindowsX86_64` to triples.
  - Add `TargetTriple::host()`.
  - Keep `Target` working for now.
- Result: Linux maps to `x86_64-unknown-linux-gnu`; Windows maps to
  `x86_64-pc-windows-msvc`. `TargetTriple` prints with `Display`.
- Acceptance: `cargo build --bin akk` passes; no behavior change.

### Step B-3: Expand the Backend trait

- Difficulty: easy.
- Status: done (2026-12-22) in `src/backend/mod.rs`.
- Files: `src/backend/mod.rs`.
- Actions:
  - Add `name()` and `triple()` to `Backend`.
  - Add a factory `backends()` returning available backends.
  - Keep `Native` as the only implementation.
- Result: `name()` is `x86_64`; `triple()` returns the target's triple.
  `backends()` lists both Linux and Windows x86-64; `host()` selects one by
  the host triple.
- Acceptance: build passes; tests unchanged.

### Step B-4: Wrap passes in a pipeline

- Difficulty: medium.
- Status: done (2026-12-22) in `src/opt/mod.rs` and `src/backend/mod.rs`.
- Files: `src/backend/mod.rs`, `src/opt/mod.rs`.
- Actions:
  - Define `Pass` trait: `fn run(&mut self, program: &mut MirProgram) -> Result<(), String>`.
  - Wrap `strings::run`, `x86_64::analyze`, and `opt::optimize` as passes.
  - Make `finish()` build and run an ordered `Vec<Box<dyn Pass>>`.
- Result: `passes(optimize)` returns `LowerStrings`, `Analyze`, then
  `Optimize` (skipped with `--no-opt`); `run_passes()` runs them in order.
- Acceptance: `cargo test --bin akk` passes (273 tests).

### Step B-5: Split instruction selection from encoding

- Difficulty: medium.
- Status: done (2026-12-22) in `inst.rs`, `sel.rs`, and `encode.rs`.
- Files: `src/backend/x86_64/mod.rs`, `src/backend/x86_64/gen.rs`, `src/backend/x86_64/encode.rs`, `src/backend/x86_64/inst.rs`, `src/backend/x86_64/sel.rs`.
- Actions:
  - Define a target instruction enum in a new `inst.rs`.
  - Move selection logic out of `gen::compile` into `sel.rs`.
  - Keep `encode.rs` as the only place that writes bytes.
- Result: `inst.rs` holds `Inst` and the `Code` instruction buffer; `sel.rs`
  holds `compile` (typing, per-function selection, runtime routine wiring);
  `encode.rs` turns the `Inst` stream into bytes and resolves labels. Existing
  modules still reach the register and condition constants through `encode`.
  `gen.rs` keeps the per-instruction `Gen` lowering helpers.
- Acceptance: generated bytes identical; full native suite passed (31 tests,
  653.19 s on Windows). Checked with `cargo test --bin akk` (273),
  `--test cli` (9), and `--test build` (42).

### Step B-6: Separate register allocation

- Difficulty: medium.
- Status: done (2026-12-22) in `src/backend/x86_64/regalloc.rs`.
- Files: `src/backend/x86_64/regalloc.rs`, `sel.rs`, `gen.rs`, `mod.rs`.
- Actions:
  - Extract register assignment into `regalloc.rs`.
  - Keep the current simple strategy (fixed registers) first.
- Result: `regalloc.rs` holds `RegAlloc`, the `ARGS` parameter registers
  (`RDI`, `RSI`, `RDX`, `RCX`, `R8`, `R9`), and the `RAX` result register.
  `Run` is an identity pass because selection already writes the fixed
  registers. `sel.rs` asks `RegAlloc` for the parameter and result registers
  and runs allocation before encoding; `gen.rs` takes `ARGS` from `regalloc`.
- Acceptance: native tests pass (31 tests); no output change. Checked with
  `cargo test --bin akk` (276), `--test cli` (9), `--test build` (42), and
  `cargo build --bin akk`.

### Step B-7: Object writer trait

- Difficulty: medium.
- Status: done (2026-12-22) in `src/backend/object/`.
- Files: `src/backend/object/mod.rs`, `pe.rs`, `elf.rs`, `src/backend/mod.rs`.
- Actions:
  - Define `ObjectWriter` trait with `write(image) -> Vec<u8>`.
  - Implement it for PE and ELF.
  - Route `Backend::executable()` through the trait.
- Result: `ObjectWriter::write(&self, image: &mut Image) -> Result<Vec<u8>, String>`
  is the common interface; `Result` is kept because the PE import table can
  fail to lay out. `writer(target)` returns the writer for a target.
  `Elf` and `Pe` implement the trait. `Backend::executable()` and the runtime
  test helpers call `writer(target).write(image)`.
- Acceptance: build tests pass (42 on Windows); native tests passed. Checked
  with `cargo test --bin akk` (277), `--test cli` (9), `--test build` (42),
  and `cargo build --bin akk`. Linux build tests were not run on this host.

### Step B-8: Linker trait

- Difficulty: medium.
- Status: done (2026-12-22) in `src/backend/link/`.
- Files: `src/backend/link/mod.rs`, `windows.rs`, `linux.rs`.
- Actions:
  - Define `Linker` trait with `write(out, bytes)`.
  - Keep current behavior.
- Result: `Linker::write(&self, out: &Path, bytes: &[u8]) -> Result<(), String>`
  is the common interface; `linker(target)` returns the linker for a target.
  `LinuxLinker` writes the bytes and sets the executable bit; `WindowsLinker`
  writes the bytes. The host `write()` and the runtime test helpers call the
  trait.
- Acceptance: CLI build tests pass (9). Checked with `cargo test --bin akk`
  (278), `--test cli` (9), `--test build` (42), `cargo build --bin akk`, and
  `cargo test --test native`.

### Step B-9: Add a second target skeleton

- Difficulty: hard.
- Status: done (2026-12-22) in `src/backend/aarch64/`.
- Files: new `src/backend/aarch64/` (or `riscv/`).
- Actions:
  - Add module stubs for analysis, selection, encoding.
  - Register the target in the factory.
  - Refuse unsupported constructs with the same E177 path.
- Result: `src/backend/aarch64/` holds `mod.rs` (`triple()` returns
  `aarch64-unknown-linux-gnu`, `unsupported()` reads the shared E177 wording),
  `analyze.rs`, `sel.rs` and `encode.rs` stubs. The `AArch64` backend is in
  `backends()`; its `image()` and `executable()` refuse with E177. The target
  is not runnable yet.
- Acceptance: compiles; target not yet runnable. Checked with
  `cargo test --bin akk` (279), `--test cli` (9), `--test build` (42), and
  `cargo build --bin akk`.

### Step B-10: Cross-compilation support

- Difficulty: hard.
- Status: done (2026-12-22) in `src/cli/` and `src/backend/mod.rs`.
- Files: `src/cli/build.rs`, `src/backend/mod.rs`.
- Actions:
  - Add `--target <triple>` to `akk build`.
  - Select backend by triple instead of host.
  - Error clearly when the host cannot run the result.
- Result: `akk build [file] --target <triple>` (and `--target=<triple>`)
  parses the triple in `src/cli/mod.rs`; `backend::backend_for(triple)`
  selects the backend by triple and refuses an unknown triple with `E177`,
  listing the available targets. The output suffix follows the target
  (`.exe` for Windows, nothing for Linux). When the built triple is not the
  host triple, stderr says `Cross-compiled for <triple>; this host
  (<host>) cannot run the result.` The file is still written.
- Acceptance: build for a second target produces a file. Checked with
  `cargo test --bin akk` (280), `--test cli` (11), `--test build` (42), and
  `cargo build --bin akk`. New CLI tests: cross-target ELF on Windows (MZ on
  Linux) and unknown-target `E177`.

### Step B-11: macOS / Mach-O support

- Difficulty: hardest.
- Files: `src/backend/object/macho.rs`, backend modules.
- Actions:
  - Implement Mach-O writer.
  - Add macOS target triple.
  - Wire runtime imports for macOS.
- Acceptance: a complete Mach-O writer (`src/backend/object/macho.rs`), the
  `x86_64-apple-darwin` target in `backends()`, Darwin syscalls in the
  runtime (read/write/exit/mmap/gettimeofday/select), and `E177` refusals for
  `App`, `file`, `request`, `server` and HTTP get. Build and run on macOS still
  needs a macOS host or cross tooling; on a Windows host the produced file is
  a valid Mach-O (`file` reports `Mach-O 64-bit x86_64 executable`) and stderr
  says `Cross-compiled for ...; this host (...) cannot run the result.`
  Checked with `cargo test --bin akk` (285), `--test cli` (11),
  `--test build` (42), and `cargo build --bin akk`.

## Interoperability Work

### Summary of Parts

| Part | Goal | Size | Depends on | Status |
|---|---|---|---|---|
| CP-1 | Foreign function declaration and compile-time import | large | — | not started |
| CP-2 | Run-time shared library load (`dlopen`/`LoadLibrary`) | medium | CP-1 | not started |
| CP-3 | Exported C ABI (shared/static library output) | large | CP-1 | not started |
| CP-4 | Embedding API (call Akkhara from a host language) | large | CP-3 | not started |
| CP-5 | Type marshalling and cross-boundary error handling | medium | CP-1, CP-3 | not started |
| CP-6 | Callback (give an Akkhara function to foreign code) | large | CP-3, CP-5 | not started |

### Work in Brief

1. **FFI calls (CP-1/CP-2):** Declare and call foreign functions from Akkhara code. At build time, emit PE/ELF import descriptors, like the current `ws2_32` path. Add run-time loading (`LoadLibrary`/`dlopen`) for plugins.
2. **Export (CP-3):** Mark a top-level `fn` as `export`, and build a shared library (`.dll`/`.so`) or static library.
3. **Embedding (CP-4):** A host language links the Akkhara runtime and a compiled module, then calls it through a C API.
4. **Marshalling (CP-5):** Define how Akkhara values (64-bit word, string descriptor, collection descriptor) convert to and from C types.
5. **Callback (CP-6):** Build a trampoline so foreign code can call an Akkhara function.

### Code Touchpoints

| Location | Work |
|---|---|
| `src/frontend/lexer/`, `src/frontend/parser/` | Parse foreign declaration and export keyword with signatures |
| `src/frontend/ast/` | Add `ExternFn` and `ExportFn` nodes |
| `src/ir/hir.rs`, `src/ir/lower.rs` | Carry foreign calls and exports into HIR/MIR |
| `src/backend/x86_64/` | Emit import table entries, export symbols, marshalling code |
| `src/backend/object/pe.rs`, `elf.rs` | Add import descriptors and export tables; add relocatable and shared object output |
| `src/runtime/` | `LoadLibrary`/`dlopen` helper, marshalling helper, panic boundary |
| `src/types/` | Foreign signature types (CP-5) |
| `src/project/` | Foreign library paths and link options in `akk.toml` |
| `src/cli/` | `akk build --lib`, `akk build --shared`, target flags |
| `tests/` | Fixtures and CLI/native tests |

### CP-1 — Foreign Function Declaration and Compile-Time Import

**Problem:** Akkhara has no way to call a C ABI function yet. Built-in libraries only use hard-coded OS DLL imports.

#### CP-1.1 — Syntax and declaration

- Allow foreign functions to be declared (both Myanmar and eng spelling):
  - `ပြင်ပ အလုပ် printf(fmt : cstr) -> int;` (Myanmar)
  - `extern fn printf(fmt: cstr) -> int;` (eng)
- The declaration ends with `;` or `။` and has no body.
- The library name can be set in syntax or in `akk.toml`:
  - `ပြင်ပ "msvcrt" အလုပ် ...`
  - a `[ffi]` section in `akk.toml`
- The function name and library name must be known at build time.

#### CP-1.2 — Build-time import generation

- Extend the import descriptor code in `src/backend/object/pe.rs` and `elf.rs` (already used for `ws2_32`) to add user-declared DLL/SO names and symbols to the import table.
- On Linux ELF, emit `.dynsym`/`.rela.plt`. The current ELF output is a static executable, so it needs dynamic linking support.
- Refuse a call to an undeclared or missing symbol at build time with a new error code (for example `E190`).

#### CP-1.3 — Marshalling (C types)

- Conversions between Akkhara types and C types:
  - `int` <-> `int32_t`/`int64_t` (platform-dependent)
  - `float` <-> `double`
  - `bool` <-> `int` (0/1)
  - `str` <-> `const char*` (null-terminated; copy into the arena before the call)
  - add a new `ptr` type for pointers/raw addresses
- When giving a string to C, pass a null-terminated copy. Akkhara strings are length-prefixed and may contain NUL bytes.
- When receiving a C string, convert it with a `str_from_ptr(ptr)` helper.

#### CP-1.4 — Type checker and native backend

- A foreign function call is emitted with the standard calling convention (System V AMD64 / Windows x64), like a normal call.
- Check argument count and types at build time.
- A foreign function does not know the Akkhara value model. It may only send and receive marshalled C types.

**Check:** a fixture that calls `printf`/`MessageBoxA`; passes on Windows and Linux; build refusal for a wrong signature.

### CP-2 — Run-Time Shared Library Load

**Problem:** CP-1 requires the library to be known at build time. A plugin may need to load a separate library at run time.

- Add `load_library(path : str) -> lib` and `get_proc(lib, name : str) -> fnptr` helpers to the core/runtime.
- On Windows use `LoadLibraryA`/`GetProcAddress`; on Linux use `dlopen`/`dlsym`, in the same way `kernel32`/`ws2_32` are used now.
- Calling an `fnptr` follows the CP-1.3 marshalling rules.
- If loading fails, raise a new run-time error code (for example `E191`).

**Check:** a fixture that loads a test DLL/SO and calls a function; an error fixture for a missing library.

### CP-3 — Exported C ABI (Shared/Static Library Output)

**Problem:** A compiled Akkhara program is a standalone executable. Other languages cannot link it.

#### CP-3.1 — Export syntax

- Mark a top-level function as exported:
  - `export အလုပ် add(a : int, b : int) -> int { ... }` (Myanmar)
  - `export fn add(a: int, b: int) -> int { ... }` (eng)
- An exported signature must match the C ABI (only marshalled types are allowed).
- The exported name is the function name as written (no name mangling).

#### CP-3.2 — Output format

- `akk build --lib <file>` writes a static library (`.lib`/`.a`).
- `akk build --shared <file>` writes a shared library (`.dll`/`.so`).
- A shared library does not need a `<main>` entry point (or it is an optional init).

#### CP-3.3 — Object format changes

- `src/backend/object/pe.rs`: add a PE export table (`.edata`).
- `src/backend/object/elf.rs`: add a symbol table and dynamic section. The current ELF output is a static executable only.
- Exported functions use the standard prologue/epilogue for the calling convention.

#### CP-3.4 — Panic boundary

- A panic (raise) inside an exported function must not unwind into the foreign caller. Catch it at the boundary and return an error code (or stop the process).
- Use the same boundary rule as Rust panics.

**Check:** a C program links an Akkhara shared library and calls an exported function; passes on Windows and Linux.

### CP-4 — Embedding API

**Problem:** Akkhara cannot be embedded in another language as a library.

- Produce a C header (`akkhara.h`) and a runtime library (`libakk`).
- Basic API:
  - `akk_init()` — start the runtime
  - `akk_load_module(path)` — load a compiled module
  - `akk_call(module, fn_name, args, n)` — call a function
  - `akk_value_to_int/float/str/bool` — convert a value
  - `akk_last_error()` — get the last error
- The value representation must match the C ABI (64-bit word + tag).
- Each module has its own global state.

**Check:** a Python (ctypes) or C program loads a module and calls a function; errors are caught.

### CP-5 — Type Marshalling and Cross-Boundary Error Handling

- The type checker (TS-2+) must check foreign signatures.
- Refuse non-marshalled types (collection, class, function value) at a foreign boundary at build time (for example `E192`).
- Cross-boundary errors: a foreign function can catch an Akkhara raise (same as CP-3.4).
- A foreign function can turn a C `errno`/return code into an Akkhara error.

### CP-6 — Callback

- An Akkhara function can be given to foreign code as a function pointer.
- Trampoline: when foreign code calls it, marshal arguments, then call the Akkhara function using the Akkhara calling convention.
- Emit the trampoline into the heap or the code section (platform-dependent).
- A panic inside a callback is caught at the boundary.

**Check:** a fixture where a C library calls a callback (for example `qsort`).

## Ordered Implementation Sequence

Complete B-1 through B-8 before the interoperability steps that change codegen or object output. CP-1.1 and CP-3.1 (syntax and AST) can start after B-1. B-9 through B-11 are independent and can run in parallel with the CP work.

| Order | Step | Work | Size | Depends on | Done when |
|---|---|---|---|---|---|
| 1 | B-1 | Document the pipeline | easiest | — | this file exists |
| 2 | B-2 | Target triple | easy | B-1 | build passes |
| 3 | B-3 | Expand `Backend` trait | easy | B-2 | build passes |
| 4 | B-4 | Pass pipeline | medium | B-3 | 273 unit tests pass |
| 5 | B-5 | Instruction selection split | medium | B-4 | native tests pass |
| 6 | B-6 | Register allocation split | medium | B-5 | native tests pass |
| 7 | B-7 | Object writer trait | medium | B-4 | build tests pass |
| 8 | B-8 | Linker trait | medium | B-7 | CLI build tests pass |
| 9 | CP-1.1 | Foreign declaration syntax + AST | medium | B-1 | parser tests pass |
| 10 | CP-1.2 | Build-time import (PE) | large | B-7, CP-1.1 | `printf` fixture passes on Windows |
| 11 | CP-1.2 | Build-time import (ELF) | large | B-7, CP-1.1 | `printf` fixture passes on Linux |
| 12 | CP-1.3 | Marshalling (int/float/bool/str) | medium | CP-1.2 | marshalling fixture passes |
| 13 | CP-1.4 | Type checker + native backend | medium | B-5, B-6, CP-1.3 | native suite passes |
| 14 | CP-2 | Run-time library load | medium | CP-1.4 | plugin fixture passes |
| 15 | CP-3.1 | Export syntax | medium | B-1 | parser tests pass |
| 16 | CP-3.3 | PE export table | large | B-7, CP-3.1 | C program links on Windows |
| 17 | CP-3.3 | ELF export + shared library | large | B-7, CP-3.3 (PE) | C program links on Linux |
| 18 | CP-3.4 | Panic boundary | medium | CP-3.3 | boundary fixture passes |
| 19 | CP-5 | Marshalling safety | medium | CP-1.4, CP-3.4 | type error fixture passes |
| 20 | CP-4 | Embedding API | large | CP-3.4 | Python/C embedding fixture passes |
| 21 | CP-6 | Callback | large | CP-3.4, CP-4 | `qsort` fixture passes |
| 22 | B-9 | Second target skeleton | hard | B-8 | compiles; not runnable |
| 23 | B-10 | Cross-compilation (`--target`) | hard | B-9 | builds a file for a second target |
| 24 | B-11 | macOS / Mach-O | hardest | B-10 | runs on macOS |

## Method (per `Step.md`)

For each step: write its check in `Step.md` first -> define semantics -> parser/AST -> type checker/IR -> backend -> fixture/test -> docs. Both Windows and Linux must pass.

## Testing Policy

- After each step run `cargo test --bin akk`.
- After codegen or object changes run `cargo test --test native`.
- After CLI changes run `cargo test --test cli`.
- For interoperability fixtures, also run the relevant `--test build`, `--test native`, and `--test parity`.
- Run `cargo test --test native` in the background and wait on its log (it is long).
- Every new error code goes into `diagnostics::codes::ALL` and the registry test must pass.
- Keep the 281 unit tests and 11 CLI tests passing at every step.
- When a feature is done, record the result in `Step.md` and sync `README.md` and `CHANGELOG.md`.

## Open Questions

1. Foreign declaration keyword: `ပြင်ပ အလုပ်`/`extern fn` or `နိုင်ငံခြား အလုပ်`/`foreign fn`.
2. Library name in syntax or only in `akk.toml` `[ffi]`.
3. String marshalling: null-terminated copy only, or also a pointer+length pair.
4. Shared library output: link the Akkhara runtime statically or dynamically.
5. Embedding: scope global state per module or per process.
6. Callback trampoline: code section (executable) or heap (watch platform DEP/NX).
7. New error code range: use `E190`–`E199` for FFI.

## Not Included Yet

- Class/object marshalling at the foreign boundary.
- Async/callback-heavy integration and thread safety.
- macOS / aarch64 target (x86-64 only for now).
- Garbage collector or reference counting (the runtime does not have one yet).

## Non-Goals

- Do not adopt LLVM.
- Do not add an interpreter.
- Do not change MIR semantics.
- Do not weaken E177 refusal behavior.

## Notes

- The backend writes raw machine bytes. No external assembler or external linker is used.
- Import and export tables live in the object writers.
- Each step should be one commit-sized change.
- This plan changes no source code yet.
- Do not touch `plan.md` or `type_plan.md`.
