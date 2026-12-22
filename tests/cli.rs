//! End-to-end tests for the `akk` binary.
//!
//! Each case runs the compiled binary against a program in `tests/fixtures/`
//! and checks three things: the exit code, the exact stdout, and (for failing
//! programs) the error code reported on stderr. The fixtures deliberately
//! avoid randomness, wall-clock waits, and the network so the suite is fast
//! and deterministic: random calls are pinned to a single-element list or an
//! end-exclusive `(min, max)` pair with `max == min + 1`, and the `request`
//! fixtures stop at the "not imported" guard, before any I/O happens.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// One fixture and the behavior running it should produce.
struct Case {
    /// Fixture file stem, e.g. `"hello"` for `tests/fixtures/hello.akk`.
    name: &'static str,
    /// Expected process exit code (0 = success, 1 = error).
    exit: i32,
    /// Expected stdout, line by line (no trailing newline needed).
    stdout: &'static [&'static str],
    /// An error code that must appear in stderr, if the program should fail.
    stderr_code: Option<&'static str>,
    /// Lines piped to the program's stdin, one per line (default: empty).
    stdin: &'static [&'static str],
}

const CASES: &[Case] = &[
    Case {
        name: "self_field_short",
        exit: 0,
        stdout: &["3", "4", "8", "9", "3", "4"],
        stderr_code: None,
        stdin: &[],
    },
    // --- programs that run to completion -----------------------------------
    Case {
        name: "hello",
        exit: 0,
        stdout: &["Hello, World!"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "control_flow",
        exit: 0,
        stdout: &["two", "0", "2", "4", "7", "8", "1", "2", "3"],
        stderr_code: None,
        stdin: &[],
    },
    // A later condition header is an else-if without `အခြား`; a bare
    // `မဖြစ်ရင်` line stays the else branch.
    Case {
        name: "age_if_chain",
        exit: 0,
        stdout: &["လူကြီး"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "age_if_chain_negated",
        exit: 0,
        stdout: &["မှားယွန်းနေပါသည်"],
        stderr_code: None,
        stdin: &[],
    },
    // `+` joins two strings, at compile time and from run-time bindings.
    Case {
        name: "native_concat",
        exit: 0,
        stdout: &["foobar", "မြန်မာ", "abcd", "True", "hello world"],
        stderr_code: None,
        stdin: &[],
    },
    // Strings known at compile time: `len`, grapheme-cluster iteration and
    // indexing, counted the way the interpreter counts Myanmar syllables.
    Case {
        name: "native_strings",
        exit: 0,
        stdout: &["5", "3", "မြ", "န်", "မာ", "မာ", "န်", "5"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "shorthand",
        exit: 0,
        stdout: &[
            "adult",
            "လူကြီး",
            "[2, 4, 6]",
            "[2, 3]",
            "6",
            "in ok",
            "no 9",
            "1",
            "2",
            "3",
            "1",
            "2",
            "0",
            "2",
            "4",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "functions",
        exit: 0,
        stdout: &["Hello, World!", "42"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "collections",
        exit: 0,
        stdout: &["20", "2", "{1, 2, 3}", "7", "f=", "7.5"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lib_call_forms",
        exit: 0,
        stdout: &["A", "A", "A", "5", "5"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lib_alias",
        exit: 0,
        stdout: &["Syntax1:", "A", "Syntax2:", "B", "Form1:", "C"],
        stderr_code: None,
        stdin: &[],
    },
    // eng library: English-spelled typed declarations alongside Myanmar ones
    Case {
        name: "eng_declare",
        exit: 0,
        stdout: &["John", "25", "5.9", "True", "100", "adult", "မင်္ဂလာပါ", "30"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "type_annotations",
        exit: 0,
        stdout: &["[1, 2, 3]", "10", "[4, 5]", "7", "5", "8", "3"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "eng_catch",
        exit: 0,
        stdout: &[
            "E104 reassign ok",
            "E103 type ok",
            "E105 redeclare ok",
            "10",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // eng library: English-spelled if / while blocks and fn definitions
    Case {
        name: "eng_control",
        exit: 0,
        stdout: &[
            "adult",
            "0",
            "1",
            "2",
            "and ok",
            "or ok",
            "mm saw three",
            "eng saw three",
            "nested ok",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "eng_fn",
        exit: 0,
        stdout: &[
            "Hello, David!",
            "5",
            "negative",
            "zero",
            "55",
            "42",
            "John",
            "Hello, မြန်မာ!",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // eng library: loop { ... } with break / break <value> / ရပ်ပါ
    Case {
        name: "eng_loop",
        exit: 0,
        stdout: &["12", "4", "5", "2", "6", "3"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "eng_loop_catch",
        exit: 0,
        stdout: &["E116 ok", "E115 ok", "E103 ok", "1"],
        stderr_code: None,
        stdin: &[],
    },
    // eng library: `use <lib>;` imports and `<lib>.<fn>(args);` calls
    Case {
        name: "eng_lib",
        exit: 0,
        stdout: &["5", "7", "A", "1", "True"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "eng_lib_catch",
        exit: 0,
        stdout: &["E089 ok", "E085 ok", "E117 ok", "done"],
        stderr_code: None,
        stdin: &[],
    },
    // eng library: the core builtin helpers (len / abs / min / ... / contains)
    Case {
        name: "eng_builtin",
        exit: 0,
        stdout: &[
            "3", "5", "7", "2.5", "2", "9", "1", "3", "4.0", "2.5", "3", "4", "4", "ENG",
            "english", "Akkhara", "True", "True", "4", "sqrt ok",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // --- programs that catch their own errors ------------------------------
    Case {
        name: "error_catch",
        exit: 0,
        stdout: &[
            "E091 ok", "E092 ok", "E085 ok", "E086 ok", "E087 ok", "E064 ok", "E031 ok",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // --- errors the program raises itself (`ပစ်ပါ` / `throw`) ----------------
    Case {
        name: "raise_catch",
        exit: 0,
        stdout: &[
            "start",
            "လက်ကျန်ငွေ မလုံလောက်ပါ",
            "finally",
            "42",
            "[1, 2]",
            "inner finally",
            "negative -3",
            "end",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "raise_uncaught",
        exit: 1,
        stdout: &["before"],
        stderr_code: Some("E178"),
        stdin: &[],
    },
    Case {
        name: "request_not_imported",
        exit: 0,
        stdout: &["E078 get ok", "E078 post ok", "E089 ok"],
        stderr_code: None,
        stdin: &[],
    },
    // App GUI library: handles, values, styling and canvas calls. Nothing
    // here opens a window -- only App.run does, and these fixtures avoid it
    // so the suite stays headless and fast.
    Case {
        name: "app_headless",
        exit: 0,
        stdout: &[
            "Hello",
            "notes text",
            "True",
            "choice empty",
            "Green",
            "Name (required)",
            "12",
            "-3.5",
            "5",
            "13.5",
            "0",
            "1",
            "input",
            "eng works",
            "True",
            "2.5",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // App listbox / table: row selection and item get/set, still headless.
    Case {
        name: "app_lists",
        exit: 0,
        stdout: &[
            "nothing selected",
            "Tue",
            "[\"Mon\", \"Tue\", \"Wed\"]",
            "",
            "B",
            "",
            "[]",
            "[\"Su\", \"25\"]",
            "Su",
            "26",
            "[[\"Aung\", \"30\"], [\"Su\", \"26\"]]",
            "[]",
            "[\"solo\"]",
            "E122 row ok",
            "E122 cell ok",
            "E122 item ok",
            "E126 ok",
            "[\"B\", \"C\"]",
            "mm",
            "solo",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "app_run_closed",
        exit: 0,
        stdout: &["before run", "after run"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "app_errors",
        exit: 0,
        stdout: &[
            "E086 ok",
            "E087 ok",
            "E090 ok",
            "E120 ok",
            "E122 get ok",
            "E122 set ok",
            "E122 draw ok",
            "E124 ok",
            "E125 ok",
            "E126 ok",
            "E126 callback ok",
            "E126 number ok",
            "E128 ok",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "mutating",
        exit: 0,
        stdout: &[
            "4",
            "[3, 1, 2, 4]",
            "4",
            "[3, 1, 2]",
            "[1, 2, 3]",
            "[1, 2, 3]",
            "4",
            "1",
            "[9, 2, 3]",
            "4",
            "[9, 2, 3, 7]",
            "[2, 3, 7, 9]",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "json_lib",
        exit: 0,
        stdout: &[
            "[1,2,3]",
            "[1, 2, 3]",
            "1",
            "{\"a\": 1, \"b\": [True, null]}",
            "1",
            "fallback",
            "[",
            "  1",
            "]",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "json_values",
        exit: 0,
        stdout: &[
            "[1,2.5,\"မြန်မာ\",true,null]",
            "{\"a\": 1, \"b\": [True, null]}",
            "[",
            "  1,",
            "  2",
            "]",
            "3",
            "2",
            "0",
            "x",
            "none",
            "[]",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // A class and its object: the constructor's fields in the order they were
    // set, the interpreter's `repr` through `print`, `str` and `{…}`, and field
    // reads that answer a dynamic value.
    Case {
        name: "objects",
        exit: 0,
        stdout: &[
            "Point {x: 3, y: 4}",
            "3",
            "4",
            "Person {name: \"အောင်မိုး\", age: 30}",
            "အောင်မိုး",
            "30",
            "Point {x: 3, y: 4}",
            "အရာဝတ္ထု Point {x: 3, y: 4}",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // A field the object does not hold: the interpreter's `E082` sentence, exit 1.
    Case {
        name: "object_errors",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E082"),
        stdin: &[],
    },
    // The `server` library's value half: the response object `reply` builds,
    // both spellings of each field, `header` growing a copy's headers (a
    // repeated name keeps its place and takes the new value), and `redirect`.
    Case {
        name: "server_values",
        exit: 0,
        stdout: &[
            "server-response {status: 200, အခြေအနေကုဒ်: 200, body: \"မင်္ဂလာပါ\", အကြောင်းအရာ: \"မင်္ဂလာပါ\", content_type: \"text/plain; charset=utf-8\", အမျိုးအစား: \"text/plain; charset=utf-8\", headers: {}, ခေါင်းစီး: {}}",
            "server-response {status: 200, အခြေအနေကုဒ်: 200, body: \"မင်္ဂလာပါ\", အကြောင်းအရာ: \"မင်္ဂလာပါ\", content_type: \"text/plain; charset=utf-8\", အမျိုးအစား: \"text/plain; charset=utf-8\", headers: {}, ခေါင်းစီး: {}}",
            "200",
            "200",
            "မင်္ဂလာပါ",
            "text/plain; charset=utf-8",
            "42",
            "application/json",
            "မင်္ဂလာပါ",
            "{\"X-N\": \"200\"}",
            "server-response {status: 200, အခြေအနေကုဒ်: 200, body: \"မင်္ဂလာပါ\", အကြောင်းအရာ: \"မင်္ဂလာပါ\", content_type: \"text/plain; charset=utf-8\", အမျိုးအစား: \"text/plain; charset=utf-8\", headers: {\"X-Probe\": \"no\", \"X-Try\": \"5\"}, ခေါင်းစီး: {\"X-Probe\": \"no\", \"X-Try\": \"5\"}}",
            "{\"X-Probe\": \"yes\"}",
            "server-response {status: 302, အခြေအနေကုဒ်: 302, body: \"\", အကြောင်းအရာ: \"\", content_type: \"\", အမျိုးအစား: \"\", headers: {\"Location\": \"/hello\"}, ခေါင်းစီး: {\"Location\": \"/hello\"}}",
            "301",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // A status outside 100-599 is the library's `E129`, exit 1.
    Case {
        name: "server_bad_status",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E129"),
        stdin: &[],
    },
    Case {
        name: "file_lib",
        exit: 0,
        stdout: &[
            "True",
            "18",
            "[\"line one\", \"line two\"]",
            "line one",
            "line two",
            "three",
            "False",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "defaults",
        exit: 0,
        stdout: &[
            "A!",
            "B?",
            "[1, 2, 4]",
            "[1, 5, 10]",
            "[1, 5, 9]",
            "from outer",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // --- programs that fail ------------------------------------------------
    Case {
        name: "div_zero",
        exit: 1,
        stdout: &["2.5", "share", "E036 caught", "E037 caught"],
        stderr_code: Some("E036"),
        stdin: &[],
    },
    Case {
        name: "mod_zero",
        exit: 1,
        stdout: &["2", "1", "E038 caught", "E039 caught"],
        stderr_code: Some("E038"),
        stdin: &[],
    },
    Case {
        name: "parse_alias_missing",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E093"),
        stdin: &[],
    },
    Case {
        name: "parse_missing_period",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E002"),
        stdin: &[],
    },
    Case {
        name: "parse_syntax_error",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E001"),
        stdin: &[],
    },
    Case {
        name: "eng_parse_error",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E100"),
        stdin: &[],
    },
    Case {
        name: "eng_type_error",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E101"),
        stdin: &[],
    },
    Case {
        name: "eng_return_error",
        exit: 1,
        stdout: &["before"],
        stderr_code: Some("E108"),
        stdin: &[],
    },
    Case {
        name: "eng_break_error",
        exit: 1,
        stdout: &["before"],
        stderr_code: Some("E116"),
        stdin: &[],
    },
    Case {
        name: "eng_use_error",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E118"),
        stdin: &[],
    },
    Case {
        name: "app_not_imported",
        exit: 1,
        stdout: &[],
        stderr_code: Some("E089"),
        stdin: &[],
    },
    Case {
        name: "runtime_uncaught",
        exit: 1,
        stdout: &["before"],
        stderr_code: Some("E031"),
        stdin: &[],
    },
    // eng library: print()/input()
    Case {
        name: "eng_print",
        exit: 0,
        stdout: &[
            "Hello, world!",
            "David",
            "30",
            "1.75",
            "True",
            "42",
            "Hi, David!",
            "David",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "eng_input",
        exit: 0,
        // Prompts are printed without a trailing newline, so each prompt
        // shares its line with the (echoed by the terminal) typed input.
        stdout: &[
            ">> What is your name?: David",
            "Give a number: 50",
            "Ratio: 3.5",
            "Ready? (true/false): False",
        ],
        stderr_code: None,
        // The first line is consumed by the prompt-only `input(">> ")`.
        stdin: &["skip me", "David", "42", "3.5", "false"],
    },
    // --- lambdas as first-class values, and the remaining value forms ----
    Case {
        name: "lambda_value",
        exit: 0,
        stdout: &["8", "10", "12", "5"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lambda_arg",
        exit: 0,
        stdout: &["21", "10", "1", "25"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lambda_return",
        exit: 0,
        stdout: &["6", "105", "6", "6"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lambda_capture",
        exit: 0,
        stdout: &["11", "12", "11", "11", "[10, 20, 30]", "[2, 3]", "6"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "lambda_stmt_error",
        exit: 1,
        stdout: &["void"],
        stderr_code: Some("E114"),
        stdin: &[],
    },
    Case {
        name: "remaining_forms",
        exit: 0,
        stdout: &[
            "[3, 2, 1]",
            "[3, 2, 1]",
            "cba",
            "(2, 1)",
            "yes",
            "short",
            "False",
            "True",
            "[5, 4]",
        ],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "destructure_forms",
        exit: 0,
        stdout: &["3", "200", "-1", "3", "12", "4", "5"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "switch_forms",
        exit: 0,
        stdout: &[
            "nine", "fallback", "two", "after", "i=0", "skip-one", "i=2", "seven",
        ],
        stderr_code: None,
        stdin: &[],
    },
    // --- fixtures the native parity harness also runs ---------------------
    // Their expected native outcome lives in tests/parity/expectations.txt.
    Case {
        name: "native_while",
        exit: 0,
        stdout: &["0", "1", "2"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "native_range_for",
        exit: 0,
        stdout: &["0", "1", "2"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "native_import",
        exit: 0,
        stdout: &["before", "after"],
        stderr_code: None,
        stdin: &[],
    },
    Case {
        name: "native_interpolation",
        exit: 0,
        stdout: &["value 2.5"],
        stderr_code: None,
        stdin: &[],
    },
];

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// Run the binary with the given arguments.
fn run<S: AsRef<OsStr>>(args: &[S]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_akk"));
    for arg in args {
        cmd.arg(arg);
    }
    cmd.output().expect("failed to spawn the akk binary")
}

/// Run the binary on a fixture file. `stdin_lines`, when non-empty, is
/// piped to the program's stdin one line at a time (the pipe is closed
/// afterward, so reads hit EOF); otherwise stdin is /dev/null.
fn run_fixture(name: &str, stdin_lines: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_akk"));
    cmd.arg(fixtures_dir().join(format!("{name}.akk")));
    if stdin_lines.is_empty() {
        cmd.stdin(std::process::Stdio::null());
        return cmd.output().expect("failed to spawn the akk binary");
    }
    cmd.stdin(std::process::Stdio::piped());
    // Unlike output(), spawn() leaves stdout/stderr inherited by default,
    // so pipe them explicitly or wait_with_output() would collect nothing.
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().expect("failed to spawn the akk binary");
    use std::io::Write;
    let mut stdin = child.stdin.take().expect("stdin");
    for line in stdin_lines {
        writeln!(stdin, "{line}").expect("failed to write to stdin");
    }
    stdin.flush().expect("failed to flush stdin");
    drop(stdin); // close the pipe so the child's reads see EOF
    let output = child
        .wait_with_output()
        .expect("failed to wait for the akk binary");
    output
}

fn text(bytes: &[u8]) -> String {
    // Normalize CRLF so the expectations hold on every platform.
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn short_class_and_library_calls_execute() {
    let dir = std::env::temp_dir().join(format!("akk-short-member-calls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("main.akk");
    std::fs::write(
        &source,
        r#"
ပုံသေ main သည်
    အလုပ် print(name) သည်
        name ကို ပြပါ။
    ပြီး။
ပြီး။
main ၏ "Xhazlan" ကို print။

ပုံသေ hello သည်
    အလုပ် print သည်
        "Hello, world" ကို ပြပါ။
    ပြီး။
ပြီး။
hello ၏ print။

# Calling a method must not run the class constructor.
ပုံသေ tools သည်
    အလုပ် init သည်
        "unexpected constructor" ကို ပြပါ။
    ပြီး။
    အလုပ် add(a, b) သည်
        print(a + b);
    ပြီး။
    အလုပ် relay သည်
        tools ၏ 2, 3 ကို add။
    ပြီး။
ပြီး။
tools ၏ relay။

ကျပန်း အဖြစ် r, time, Tools ကို သုံးပါ။
r ၏ ["library"] ကို တန်ဖိုး။
picked အတွက် r ၏ ["stored"] ကို တန်ဖိုး။
picked ကို ပြပါ။
n အတွက် r ၏ (5, 6) ကို ကိန်း။
n ကို ပြပါ။
time ၏ now။
Tools ၏ hello။
Tools ၏ "script arg" ကို echo။
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Tools.akk"),
        r#"
အလုပ် hello သည်
    "script" ကို ပြပါ။
ပြီး။
အလုပ် echo(value) သည်
    value ကို ပြပါ။
ပြီး။
"#,
    )
    .unwrap();
    let output = run(&[source.as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "Xhazlan\nHello, world\n5\nstored\n5\nscript\nscript arg\n"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The arguments-first spellings work for a plain function, a class method
/// and a script-library function, with and without `<var> အတွက်`.
#[test]
fn argument_first_calls_work_for_functions_classes_and_libraries() {
    let dir = std::env::temp_dir().join(format!("akk-arg-first-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("main.akk"),
        r#"
Tools ကို သုံးပါ။

အလုပ် show(value) သည်
    value ကို ပြပါ။
ပြီး။

အလုပ် twice(x) သည်
    x * 2
ပြီး။

ပုံသေ main သည်
    အလုပ် print(name) သည်
        name ကို ပြပါ။
    ပြီး။
    အလုပ် add(a, b) သည်
        a + b
    ပြီး။
ပြီး။

"top" ကို show။
"Xhazlan" ကို main ၏ print။
v အတွက် 7 ကို twice။
v ကို ပြပါ။
total အတွက် 2, 3 ကို main ၏ add။
total ကို ပြပါ။
libval အတွက် "script arg" ကို Tools ၏ echo။
libval ကို ပြပါ။
"discard" ကို Tools ၏ echo။
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("Tools.akk"),
        r#"
အလုပ် echo(value) သည်
    value + ""
ပြီး။
"#,
    )
    .unwrap();
    let output = run(&[dir.join("main.akk").as_os_str()]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "top\nXhazlan\n14\n5\nscript arg\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn self_field_short_assignments_preserve_each_object() {
    let output = run_fixture("self_field_short", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "3\n4\n8\n9\n3\n4\n");

    // The original long spelling must still work.
    let output = run_fixture("objects", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert!(text(&output.stdout).starts_with("Point {x: 3, y: 4}\n3\n4\n"));
}

// `vm_fixtures_match_expected_behavior` is gone with the bytecode VM: with
// `--vm` removed there is no second engine to check these fixtures against.
// Their behavior -- including the ones the native backend refuses (`E177`) --
// is recorded fixture by fixture in the golden corpus under `tests/parity/`.

// `user_raise_output_matches_between_engines` compared the tree walker with the
// VM byte for byte. `raise_catch` and `raise_uncaught` are outside the native
// slice and refused (`E177`), so there is no second engine to compare against;
// the golden corpus in `tests/parity/` is what checks their behavior now.

/// If-structure problems run end to end: E097/E098/E099 stop the program
/// before any output, and W009 prints and the program still runs.
#[test]
fn if_structure_problems_report_and_control_execution() {
    let dir = std::env::temp_dir().join(format!("akk-if-structure-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases: [(&str, &str, i32, &str, &str); 4] = [
        (
            "e097",
            "ဖြစ်ရင်\n\"must not run\" ကို ပြပါ။\nပြီး။\n",
            1,
            "",
            "E097: လိုင်း ၁ ၌ \"ဖြစ်ရင်\" ရှေ့တွင် condition မရှိပါ။",
        ),
        (
            "e098",
            "မဖြစ်ရင်\n\"must not run\" ကို ပြပါ။\nပြီး။\n",
            1,
            "",
            "E098: လိုင်း ၁ ၌ \"မဖြစ်ရင်\" (else) ရှေ့တွင် condition branch မရှိပါ။",
        ),
        (
            "e099",
            "(၁ > ၀) ဖြစ်ရင်\n\"a\" ကို ပြပါ။\nမဖြစ်ရင်\n\"b\" ကို ပြပါ။\n(၁ > ၂) ဖြစ်ရင်\n\"c\" ကို ပြပါ။\nပြီး။\n",
            1,
            "",
            "E099: လိုင်း ၃ ၌ \"မဖြစ်ရင်\" (else) နောက်တွင် branch ထပ်ရှိနေပါသည်။",
        ),
        (
            "w009",
            "(၁ > ၀) ဖြစ်ရင်\nပြီး။\n\"done\" ကို ပြပါ။\n",
            0,
            "done\n",
            "W009: လိုင်း ၁ ၏ if statement တွင် လုပ်ဆောင်ရန် command မရှိပါ။",
        ),
    ];
    for (name, source, exit, stdout, stderr) in cases {
        let file = dir.join(format!("{name}.akk"));
        std::fs::write(&file, source).unwrap();
        let output = run(&[file.as_os_str()]);
        assert_eq!(output.status.code(), Some(exit), "{name} stderr: {}", text(&output.stderr));
        assert_eq!(text(&output.stdout), stdout, "{name} stdout");
        assert_eq!(text(&output.stderr).trim(), stderr, "{name} stderr");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `akk build --target <triple>` picks the backend by triple: building for
/// the other x86-64 target writes that platform's file format, and stderr
/// says this host cannot run the result.
#[test]
fn cross_target_build_writes_a_file_for_the_other_x86_64_target() {
    let (triple, magic) = if cfg!(windows) {
        ("x86_64-unknown-linux-gnu", &b"\x7FELF"[..])
    } else {
        ("x86_64-pc-windows-msvc", &b"MZ"[..])
    };
    let dir = std::env::temp_dir().join(format!("akk-cross-build-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("cross.akk");
    std::fs::write(&source, "1 ကို ဖော်ပြပါ။\n").unwrap();
    let output = run(&[
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("--target"),
        OsStr::new(triple),
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        text(&output.stderr)
    );
    let stdout = text(&output.stdout);
    let out = PathBuf::from(stdout.trim().lines().last().expect("output path"));
    let bytes = std::fs::read(&out).expect("built file");
    assert!(bytes.starts_with(magic), "wrong format for {triple}");
    let stderr = text(&output.stderr);
    assert!(stderr.contains("cannot run"), "stderr: {stderr}");
    assert!(stderr.contains(triple), "stderr: {stderr}");
    let _ = std::fs::remove_file(&out);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A `--target` triple with no backend is refused with E177 and the available
/// targets are listed.
#[test]
fn unknown_target_is_refused_with_e177() {
    let dir = std::env::temp_dir().join(format!("akk-unknown-target-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("unknown.akk");
    std::fs::write(&source, "1 ကို ဖော်ပြပါ။\n").unwrap();
    let output = run(&[
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("--target=riscv64-unknown-linux-gnu"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = text(&output.stderr);
    assert!(stderr.contains("E177"), "stderr: {stderr}");
    assert!(stderr.contains("riscv64-unknown-linux-gnu"), "stderr: {stderr}");
    assert!(stderr.contains("x86_64-unknown-linux-gnu"), "stderr: {stderr}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every `.akk` file under `tests/fixtures/` should be registered above, so a
/// new fixture can't be added without also saying what it should do.
#[test]
fn every_fixture_is_covered() {
    let mut on_disk: Vec<String> = std::fs::read_dir(fixtures_dir())
        .expect("tests/fixtures/ should exist")
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            if path.extension()? != "akk" {
                return None;
            }
            Some(path.file_stem()?.to_string_lossy().into_owned())
        })
        .collect();
    on_disk.sort();

    let mut registered: Vec<String> = CASES.iter().map(|c| c.name.to_string()).collect();
    registered.sort();

    assert_eq!(
        on_disk, registered,
        "add every fixture in tests/fixtures/ to the CASES list in tests/cli.rs"
    );
}

#[test]
fn version_flag_reports_the_cargo_version() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    let stdout = text(&output.stdout);
    assert_eq!(stdout.trim(), format!("akk {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn help_exits_successfully() {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(text(&output.stderr).contains("Usage: akk"));
}

#[test]
fn no_arguments_prints_usage_and_fails() {
    let output = run(&[] as &[&str]);
    assert_eq!(output.status.code(), Some(1));
    assert!(text(&output.stderr).contains("Usage: akk"));
}

#[test]
fn missing_file_fails_with_a_message() {
    let output = run(&[fixtures_dir().join("does_not_exist.akk")]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!text(&output.stderr).trim().is_empty());
}
