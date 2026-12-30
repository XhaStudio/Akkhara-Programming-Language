//! End-to-end tests for `akk build <file>`: the native code generator.
//!
//! Each case compiles a program from `tests/native/fixtures/`, runs the
//! executable that `akk build` wrote, and checks that it prints exactly what
//! the interpreter prints for the same file and exits with the same status.
//! Every case runs twice: once through the optimiser and once with
//! `--no-opt`, so the slice cannot quietly depend on `opt`.
//!
//! The programs are built and run on this machine, so the test only means
//! something on a platform the backend writes for (`x86_64` Linux or Windows).
//! On anything else it says so and skips.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// One fixture and the exact stdout it must produce.
struct Case {
    /// `tests/native/fixtures/<name>.akk`
    name: &'static str,
    stdout: &'static [&'static str],
}

const CASES: &[Case] = &[
    // A catch clause for a code this program never produces builds now: the
    // clause simply never matches, as the interpreter's did.
    Case {
        name: "catch_code",
        stdout: &["ok"],
    },
    // A `null` condition is the value model's `E043` at run time, and a clause
    // for `E043` catches it: the else side never runs (step 8H).
    Case {
        name: "null_more",
        stdout: &["before", "condition caught", "after"],
    },
    // A builtin that needs a number raises the no-line `E110` for a `null`.
    Case {
        name: "null_builtin",
        stdout: &["abs caught", "sqrt caught", "round caught", "sum caught"],
    },
    // `min`/`max` over an int and a float: compared as doubles, answered as
    // the winning argument (so `min(2.0, 2)` prints `2.0`).
    Case {
        name: "min_mixed",
        stdout: &["1", "2.5", "1", "3", "2.0", "2"],
    },
    // TS-5: a binding grows through int, float and text; a plain function is
    // called with two kinds; a variable holds two functions of the same shape;
    // and `min` over a dynamic argument checks the tag at run time.
    Case {
        name: "dynamic_bindings",
        stdout: &[
            "1", "2.5", "three", "4", "five", "12", "abab", "3", "3", "6", "1", "2",
            "caught",
        ],
    },
    // PM-1: enum declarations in both spellings, payload variants, and the
    // built-in Option / Result constructors.
    Case {
        name: "enums",
        stdout: &[
            "Color {variant: \"Green\"}",
            "Shape {variant: \"Circle\", arg0: 2.5}",
            "Direction {variant: \"North\"}",
            "Option {variant: \"Some\", arg0: 7}",
            "Option {variant: \"None\"}",
            "Result {variant: \"Ok\", arg0: 5}",
            "Result {variant: \"Err\", arg0: \"bad\"}",
        ],
    },
    // PM-2: match patterns (literal, wildcard, binding, enum variant,
    // destructuring, or-pattern, guard), statement and expression forms, and
    // both spellings. The probe arm checks the subject is evaluated once.
    Case {
        name: "match",
        stdout: &[
            "one",
            "small",
            "ten",
            "other",
            "one",
            "few",
            "few",
            "many",
            "circle",
            "big-circle",
            "rect",
            "7",
            "1",
            "6",
            "7",
            "bad",
            "probe",
            "two",
            "bigger",
            "few",
            "big",
            "two",
            "switch-two",
        ],
    },
    // TS-5: reverse in place and as a copy, the conditional expression, and
    // short-circuit `&&`/`||` with a call that must not run.
    Case {
        name: "remaining_forms",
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
    },
    // A `null` candidate in `min`/`max` is the no-line `E110` at run time and
    // a clause for `E110` catches it (N1-1).
    Case {
        name: "null_minmax",
        stdout: &[
            "min null first",
            "max null last",
            "min only null",
            "max null first float",
            "min mixed null",
            "max mixed null",
            "argument",
            "argument evaluated",
            "2",
            "2",
        ],
    },
    // A text builtin whose argument's kind is only known at run time: the tag
    // is checked where the program runs.
    Case {
        name: "dyn_text",
        stdout: &["True", "True", "False", "xbc"],
    },
    // A run-time non-text argument is the value model's `E110`, catchable.
    Case {
        name: "dyn_text_err",
        stdout: &["before", "caught", "after"],
    },
    // Run-time values in the remaining text builtins: `contains`'s haystack,
    // `join`'s collection and separator, `split`, and `enumerate` dispatch on
    // the tag they carry.
    Case {
        name: "dyn_text_ops",
        stdout: &["True", "True", "1-2", "a,b", "a|b", "2", "2"],
    },
    // A run-time value of the wrong kind in those builtins is `E110`.
    Case {
        name: "dyn_text_ops_err",
        stdout: &[
            "contains caught",
            "join sep caught",
            "join coll caught",
            "split caught",
            "enumerate caught",
            "after",
        ],
    },
    // A mixed element added into a typed binding: the matching tag does the
    // arithmetic and any other tag is the value model's `E040`, catchable,
    // with the binding left unchanged.
    Case {
        name: "dyn_into_int",
        stdout: &[
            "12",
            "3.0",
            "5.5",
            "int caught",
            "12",
            "float into int caught",
            "12",
            "float caught",
            "5.5",
        ],
    },
    // `(x သည် ကိန်း)`: int/float are numbers, text counts when it reads as
    // one, other kinds do not, and a dynamic element follows its tag.
    Case {
        name: "is_number",
        stdout: &[
            "n", "f", "s", "not w", "not b", "d0", "d1", "not d2", "d3", "not d4",
        ],
    },
    // Arithmetic that has to be computed: `6 * 7`, then `- 2`, then `* 3`,
    // then `% 40`, then `9 - 5`.
    Case {
        name: "arith",
        stdout: &["42", "40", "120", "0", "4"],
    },
    // A comparison decides which print runs, twice, then a bool is printed.
    // `%` on ints and on floats: the interpreter's `rem_euclid`, promoted to
    // a float when either side is one, and through a function and `%=`.
    Case {
        name: "remainder",
        stdout: &[
            "1", "2", "1", "1.5", "0.5", "1.5", "0.5", "2.0", "1.5", "0.0", "1.25", "2.75", "1.5",
            "1",
        ],
    },
    Case {
        name: "branch",
        stdout: &["big", "seven", "False"],
    },
    // A named function inside another one reads a binding of the enclosing
    // call; the value is copied where the inner function value is made.
    Case {
        name: "closure_named",
        stdout: &["5", "10"],
    },
    // A lambda that closes over a top-level binding: the copy is made at
    // creation, and a write inside the body does not change it for the next
    // call.
    Case {
        name: "closure_lambda",
        stdout: &["11", "11", "15"],
    },
    // Several literals, each printed on its own line by the runtime.
    Case {
        name: "strings",
        stdout: &["first", "second line", "third", "end"],
    },
    // String comparison: equality and lexicographic ordering, including a
    // proper prefix (the shorter string is the smaller one).
    Case {
        name: "strcmp",
        stdout: &[
            "True", "False", "True", "True", "True", "True", "True", "True", "True",
        ],
    },
    // The numeric builtins: `abs` of an int and of a float, `min`/`max` over
    // several candidates, one candidate, and a float `min` reached through a
    // function's parameters.
    Case {
        name: "builtins",
        stdout: &["7", "2.5", "1", "3", "2.5", "-2.5", "4", "1.5"],
    },
    // The square root: an int argument becomes a double first (`sqrt(16)` is
    // `4.0`, not `4`), a float stays a float, and the answer travels through a
    // binding, a parameter and a collection element.
    Case {
        name: "sqrt",
        stdout: &[
            "4.0",
            "1.4142135623730951",
            "0.0",
            "2.5",
            "4.0",
            "10.0",
            "3.0",
            "2.0",
            "-0.0",
            "100000.0",
            "7.0",
            "5.0",
            "0.5",
            "3.0",
            "4.0",
            "1.189207115002721",
        ],
    },
    // `trim`: the Unicode whitespace at either end removed -- ASCII spaces and
    // tabs, a no-break space and an ideographic space -- with the text between
    // them untouched, so a Myanmar syllable is never cut.
    Case {
        name: "trim",
        stdout: &[
            "Akkhara",
            "Akkhara",
            "",
            "",
            "[abc]",
            "မြန်မာ",
            "tab",
            "[q]",
            "x",
            "y",
            "a",
            "b",
            "[x]",
            "[ကျန်ရှိ]",
        ],
    },
    // `upper`: every scalar replaced by its Unicode uppercase mapping -- ASCII,
    // a German `ß` that becomes two letters, ligatures, Greek with a mapping
    // that grows, Cyrillic, Myanmar unchanged, an empty text, a binding, a
    // parameter and joins.
    Case {
        name: "upper",
        stdout: &[
            "AKKHARA",
            "AKK",
            "STRASSE",
            "FF FI FFI",
            "ΪΪ́",
            "ПРИВЕТ",
            "မြန်မာ",
            "[]",
            "AA ẞ",
            "ENG",
            "HELLO",
            "TWO",
            "ABCDEF",
        ],
    },
    // `lower`: every scalar replaced by its Unicode lowercase mapping, with
    // Unicode's `Final_Sigma` rule -- a word-final capital sigma becomes `ς`
    // while one inside a word stays `σ`, and a case-ignorable scalar on either
    // side of it does not change that.
    Case {
        name: "lower",
        stdout: &[
            "english",
            "akkhara",
            "привет",
            "ας",
            "ασα",
            "σ",
            "ας.",
            "1σ",
            "οδος",
            "\u{3B1}\u{3C2}\u{301}",
            "\u{3B1}\u{301}\u{3C2}",
            "\u{3CA}\u{390}",
            "i\u{307}stanbul",
            "ß",
            "မြန်မာ",
            "[]",
            "eng",
            "hello",
            "two",
            "abcdef",
            "a\u{3C2}",
            "\u{3C3}\u{3C2}",
        ],
    },
    // Heterogeneous collections: a mixed literal printed, counted and
    // compared; a store and a `push` that widen the element shape; a nested
    // widening; a set with a run-time member deduplicated at run time; and a
    // dict with a run-time key (first position, last value).
    Case {
        name: "dynamic_collections",
        stdout: &[
            "[1, \"two\", 3.5, True]",
            "4",
            "True",
            "False",
            "[\"a\", 2]",
            "[\"a\", 2, 7.5]",
            "[\"a\", 2, 7.5, False]",
            "[[\"nine\"], [2]]",
            "[[1], [\"a\"], []]",
            "{2, 1, 3}",
            "3",
            "{\"a\": 3, \"b\": 2}",
            "2",
            "3",
        ],
    },
    // A list literal whose items only settle to different kinds on a later
    // analysis round (a class call beside an int) widens to a mixed shape.
    Case {
        name: "late_mixed",
        stdout: &["1", "2"],
    },
    // An index write into a value whose collection kind is only known at run
    // time: tuple, list and dict writes dispatch on the stored tag.
    Case {
        name: "dynamic_store",
        stdout: &["(9, 4)", "[9, 2]", "{\"a\": 9}"],
    },
    // A `for` loop over a value whose kind is only known at run time: list,
    // dict, text, int range, float range, and mixed elements.
    Case {
        name: "dynamic_iter",
        stdout: &[
            "3", "4", "x", "မြ", "န်", "0", "1", "2", "0", "1", "2", "1", "two",
        ],
    },
    // `reverse` on a value whose kind is only known at run time: a list in a
    // variable, a tuple copy, a text copy, and a mixed list.
    Case {
        name: "dynamic_reverse",
        stdout: &[
            "[3, 2, 1]",
            "(3, 2, 1)",
            "(1, 2, 3)",
            "န်မြ",
            "မြန်",
            "[True, \"two\", 1]",
        ],
    },
    // `slice` on a value whose kind is only known at run time: a list and a
    // text.
    Case {
        name: "dynamic_slice",
        stdout: &[
            "[2, 3]",
            "န်",
        ],
    },
    // A method called on an object whose class is only known at run time:
    // the dispatcher tests the object's class.
    Case {
        name: "dynamic_method",
        stdout: &[
            "6",
            "40",
        ],
    },
    // A method with an argument called on an object whose class is only known
    // at run time.
    Case {
        name: "dynamic_method_args",
        stdout: &[
            "5",
            "24",
        ],
    },
    // A method that mutates a field and returns no value, called on an object
    // whose class is only known at run time: the dispatcher handles void
    // methods.
    Case {
        name: "dynamic_method_void",
        stdout: &[
            "11",
            "22",
            "12",
            "24",
        ],
    },
    // A class constructor or method called with the wrong argument count
    // raises E033 at run time; a clause for E033 catches it.
    Case {
        name: "class_arity_error",
        stdout: &[
            "6",
            "13",
            "5",
            "method caught",
            "class method caught",
            "ctor caught",
        ],
    },
    // `push` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_push",
        stdout: &[
            "[1, 2, 3]",
            "[1, 2, 3, 5]",
        ],
    },
    // `pop` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_pop",
        stdout: &[
            "2",
            "[1]",
        ],
    },
    // `remove` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_remove",
        stdout: &[
            "2",
            "[1, 3]",
        ],
    },
    // `insert` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_insert",
        stdout: &[
            "4",
            "[1, 99, 2, 3]",
        ],
    },
    // `sort` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_sort",
        stdout: &[
            "[1, 2, 3]",
        ],
    },
    // `sort` on lists with any element shape: an empty or one-element list
    // sorts, and a pair with no order raises the catchable `E110` with the
    // call's line.
    Case {
        name: "sort_shapes",
        stdout: &[
            "[]",
            "[True]",
            "bool caught",
            "list caught",
            "[1, 2, 3]",
            "mixed caught",
            "done",
        ],
    },
    // `keys`, `values` and `entries` on a value whose collection kind is only
    // known at run time.
    Case {
        name: "dynamic_dict_views",
        stdout: &[
            "[\"a\", \"b\"]",
            "[1, 2]",
            "[(\"a\", 1), (\"b\", 2)]",
        ],
    },
    // `sum` on a value whose collection kind is only known at run time.
    Case {
        name: "dynamic_sum",
        stdout: &["6"],
    },
    // `trim`, `upper` and `lower` on a value whose kind is only known at run
    // time.
    Case {
        name: "dynamic_text_builtins",
        stdout: &[
            "hello",
            "ABC",
            "abc",
        ],
    },
    // `abs`, `floor`, `ceil` and `round` on a value whose kind is only known
    // at run time.
    Case {
        name: "dynamic_numeric_builtins",
        stdout: &[
            "5",
            "5",
            "2",
            "3",
            "3",
        ],
    },
    // `sqrt` on a value whose kind is only known at run time.
    Case {
        name: "dynamic_sqrt",
        stdout: &[
            "4.0",
            "1.5",
        ],
    },
    // `find` and `index_of` on values whose kinds are only known at run time.
    Case {
        name: "dynamic_find",
        stdout: &[
            "1",
            "1",
            "2",
        ],
    },
    // `input` with a prompt whose kind is only known at run time.
    Case {
        name: "dynamic_input",
        stdout: &["Name: ok"],
    },
    // Reading one element out of a heterogeneous collection: the read keeps
    // the tag the descriptor stored, so printing dispatches at run time and
    // the value travels through a binding, a parameter and a new literal.
    Case {
        name: "dynamic_reads",
        stdout: &[
            "1",
            "two",
            "3.5",
            "True",
            "two",
            "[\"two\", 1]",
            "[2, 3]",
            "3.5",
            "1",
            "b",
            "1",
            "two",
            "two",
            "two",
            "x",
        ],
    },
    // `values()` and `entries()` beside `keys()`: a view is an ordinary list
    // (printed, counted, indexed, iterated) and an entry is a two-element
    // tuple whose value keeps its own tag; a dict of strings stays readable
    // inside an entry, and a dict of lists keeps its nested shape.
    Case {
        name: "dict_views",
        stdout: &[
            "[1, 2]",
            "[(\"a\", 1), (\"b\", 2)]",
            "[\"a\", \"b\"]",
            "2",
            "2",
            "2",
            "1",
            "2",
            "(\"a\", 1)",
            "(\"b\", 2)",
            // `entries(s)[0][1]` is `p`; `values(s)[1]` is the second value `q`.
            "p",
            "q",
            "2",
            "[3]",
        ],
    },
    // Collection literals: a list indexed and printed, `len`, a dict looked
    // up by key, set deduplication, a tuple, a nested list and a float list.
    // The interpreter is the reference for every line.
    Case {
        name: "collections",
        stdout: &[
            "20",
            "[10, 20, 30]",
            "3",
            "2",
            "{\"a\": 1, \"b\": 2}",
            "{1, 2, 3}",
            "(1, 2, 3)",
            "[[1, 2], [3]]",
            "[1.5, 2.0]",
            "[True, False]",
            "[\"a\", \"b\"]",
        ],
    },
    // Collection equality: the same elements compare equal, a different
    // length/order/kind or one different element does not, and a collection
    // never equals a value of another type.
    Case {
        name: "equality",
        stdout: &[
            "True",
            "False",
            "True",
            "False",
            "True",
            "False",
            "True",
            "False",
            "True",
            "False",
            "False",
            "True",
            "True",
            "False",
            "True",
            "False",
            "True",
            "False",
            "False",
            "True",
            "False",
            "same",
            "different",
        ],
    },
    // Writing through an index: list/tuple replacement and append, set
    // replacement and its duplicate rule, dict update and new key, and the
    // value semantics of a second binding.
    Case {
        name: "mutation",
        stdout: &[
            "[10, 99, 30]",
            "[10, 99, 30, 40]",
            "4",
            "40",
            "(7, 2, 3)",
            "(7, 2, 3, 4)",
            "{1, 9, 3}",
            "{9, 3}",
            "{9, 3}",
            "{\"a\": 1, \"b\": 20, \"c\": 3}",
            "3",
            "[10, 99, 30, 40]",
            "[1, 99, 30, 40]",
        ],
    },
    // Strings whose text is known at compile time: `len` of a literal, an
    // ASCII and a Myanmar syllable count, `for` over the grapheme clusters, an
    // index read (literal and computed), and an empty string, whose loop runs
    // no iterations at all.
    Case {
        name: "strings_ops",
        stdout: &[
            "5", "3", "0", "3", "မြ", "န်", "မာ", "မြ", "မာ", "န်", "e", "5",
        ],
    },
    // `+` joins two strings: constant pairs, a run-time pair from bindings, a
    // nested join, a parameter pair, a binding growing through `+`, and the
    // empty string (which prints as an empty line).
    Case {
        name: "concat",
        stdout: &[
            "foobar",
            "မြန်မာ",
            "",
            "abc",
            "abcd",
            "cdab",
            "True",
            "hello world!",
            "xyz",
        ],
    },
    // The interpreter's auto-range: a numeric source walks the ints below it,
    // from a binding, a float bound (rounded up, so 2.5 runs three times), a
    // zero and a negative bound (no iterations), and a parameter.
    Case {
        name: "number_for",
        stdout: &["0", "10", "20", "0", "1", "2", "100", "101", "done"],
    },
    // A collection's element shape crosses a call: a list, tuple, nested list
    // and dict passed as parameters, a collection returned from a function,
    // the result of one call indexed by the next, and iteration in the callee.
    Case {
        name: "collection_params",
        stdout: &["10", "5", "3", "[9, 8]", "2", "a", "11", "5", "4", "5"],
    },
    // One parameter, several element shapes: a list of text, int, float and a
    // nested list all describe the same parameter, and the element read is a
    // dynamic value the runtime tags.
    Case {
        name: "collection_param",
        stdout: &["a", "1", "2.5", "[1, 2]", "2", "2"],
    },
    // A default fills when the call goes through a value: a named function
    // stored in a binding, a binding of that binding, and a lambda. Every
    // argument given still wins over the default.
    Case {
        name: "fn_value_default",
        stdout: &["Hi, An!", "Hi, An?", "Hi, Zin!", "12", "40"],
    },
    // A receiver's class arrives from a call (`q = make()`) and from a
    // parameter (`twice_of(Point(3))`), so `q.twice()` and `p.twice()` name
    // `Point.twice` without a constructor written at the call (step 8G-2).
    Case {
        name: "method_param",
        stdout: &["8", "6", "8", "5"],
    },
    // `push`/`append` and `reverse`: the returned length, the growth of the
    // list, a second binding keeping its own contents (value semantics), a
    // list variable reversed in place and returned, a tuple reversed as a
    // value, and a fresh literal reversed into a new binding.
    Case {
        name: "list_builtins",
        stdout: &[
            "4",
            "[3, 1, 2, 4]",
            "5",
            "[3, 1, 2, 4, 5]",
            "5",
            "6",
            "[3, 1, 2, 4, 5]",
            "[3, 1, 2, 4, 5, 6]",
            "[6, 5, 4, 2, 1, 3]",
            "[6, 5, 4, 2, 1, 3]",
            "(3, 2, 1)",
            "(1, 2, 3)",
            "[9, 8, 7]",
            "3",
            "9",
            "[3, 1, 2, 4, 5, 6]",
            "[3, 1, 2, 4, 5, 6]",
        ],
    },
    // `pop`, `insert`, `remove` and `sort`: the value each returns, the length
    // `insert` answers, the position rules (front, middle, the length itself),
    // a discarded result still changing the list, value semantics across a
    // second binding, and an int, float and string sort.
    Case {
        name: "list_edits",
        stdout: &[
            "2",
            "[3, 1]",
            "3",
            "[3, 9, 1]",
            "3",
            "[9, 1]",
            "[1, 9]",
            "[1, 9]",
            "9",
            "[1, 9]",
            "[1]",
            "[7, 1]",
            "[7, 1, 5]",
            "[1.5, 2.0, 2.5]",
            "[1.5, 2.0, 2.5]",
            "[\"a\", \"b\", \"c\"]",
            "[\"a\", \"b\", \"c\"]",
            "[4]",
            "[]",
        ],
    },
    // `slice(xs, start[, end])`: both ends clamp to the length, a start past
    // the end is empty, the result is a fresh list (changing it leaves the
    // source alone), a tuple and a set slice into a list, nested lists keep
    // their shape, and a run-time position works.
    Case {
        name: "slice",
        stdout: &[
            "[20, 30]",
            "[30, 40, 50]",
            "[10, 20, 30, 40, 50]",
            "[]",
            "[]",
            "[10, 20, 30, 40, 50]",
            "[99, 30, 40]",
            "[10, 20, 30, 40, 50]",
            "[2, 3]",
            "[3, 1]",
            "[[3, 4], [5]]",
            "4",
            "[\"b\", \"c\"]",
        ],
    },
    // `contains(hay, needle)`: a collection answers by each element's own tag
    // (a dict, by its keys), text by a byte scan, and the answer is the same
    // `True`/`False` the interpreter prints -- including the tag rule that
    // `1`, `1.0` and `True` are three different values.
    Case {
        name: "contains",
        stdout: &[
            "True",
            "False",
            "False",
            "True",
            "has ten",
            "True",
            "True",
            "False",
            "True",
            "True",
            "True",
            "False",
            "False",
            "True",
            "False",
            "True",
            "True",
            "True",
            "False",
            "False",
            "True",
            "False",
            "False",
            "{0, False}",
            "2",
            "True",
            "True",
            "False",
            "True",
            "True",
            "False",
            "True",
            "False",
        ],
    },
    // Destructuring: one name per item of a list or a tuple, a name that
    // already exists (an assignment, not a fresh binding), a collection from a
    // call, a tuple returned through a binding, a nested list read through one
    // of the names, and the Myanmar spelling.
    Case {
        name: "destructure",
        stdout: &["3", "200", "-1", "3", "12", "12", "5", "x", "7", "4", "5"],
    },
    // Destructuring a value whose element kinds or collection kind are only
    // known at run time: each name carries its own tag.
    Case {
        name: "dynamic_destructure",
        stdout: &["1", "x", "3", "x!", "3", "4", "5", "6"],
    },
    // `join(xs, sep)` and `split(text, sep)`: a list, tuple or set joins by
    // each element's printed spelling (an empty one joins to the empty string),
    // and text splits on a separator's bytes -- empty pieces kept, one piece
    // for text without the separator, a Myanmar separator included -- with a
    // separator through a binding and a parameter reaching both.
    Case {
        name: "join_split",
        stdout: &[
            "a-b-c",
            "abc",
            "",
            "1, 2, 3",
            "1.5|2.0",
            "True/False",
            "1+2",
            "123",
            "4,5",
            "[\"a\", \"b\", \"c\"]",
            "[\"a\", \"\", \"b\"]",
            "[\"abc\"]",
            "[\"\"]",
            "[\"one\", \"two\", \"\", \"three\"]",
            "[\"မြန်မာ\", \"ပါ\"]",
            "[\"a\", \"b\", \"c\"]",
            "3",
            "b",
            "[\"x\", \"y\"]",
            "x|y",
            "မြ,န်,မာ",
            "[1, 2];[3]",
            "[1.0, True]|[]",
            "[\"a\", \"b\"], [\"c\"]",
            "(1, 2) / (3, 4)",
            "{1, 2}-{3}",
            "{\"a\": 1, \"b\": \"x\"}",
            "{\"a\": 1, \"b\": \"x\"} + {\"a\": 1, \"b\": \"x\"}",
            "[[1]];[]",
            "[]",
            "1,[2],a",
            "1|[2]",
        ],
    },
    // `starts_with`/`ends_with`: a byte prefix or suffix, an empty part as
    // `True`, a part longer than the text as `False`, Myanmar boundaries, a
    // binding, a parameter and a condition.
    Case {
        name: "starts_ends",
        stdout: &[
            "True", "False", "True", "False", "True", "True", "False", "True", "False", "True",
            "True", "False", "False", "True", "True", "True", "akk file", "False",
        ],
    },
    // `replace(text, from, to)`: every non-overlapping occurrence replaced, a
    // `from` that is absent leaving the text alone, deletion with an empty
    // `to`, an empty `from` answering the text unchanged, Myanmar pieces, a
    // binding and a parameter.
    Case {
        name: "replace",
        stdout: &[
            "a+b+c",
            "aXYc",
            "abc",
            "bbb",
            "",
            "hello",
            "",
            "မြန်ပါ",
            "မြ+မာ",
            "1 two 1",
            "x/y/z",
        ],
    },
    // `enumerate(xs)`: one `(index, value)` tuple per element, in order, for a
    // list, a tuple, a set and an empty list; a pair read back by index, a
    // loop over the pairs, and the count.
    Case {
        name: "enumerate",
        stdout: &[
            "[(0, 10), (1, 20), (2, 30)]",
            "3",
            "0",
            "10",
            "[(0, \"a\"), (1, \"b\")]",
            "(0, \"a\")",
            "(0, 5)",
            "(1, 6)",
            "[(0, 7), (1, 8)]",
            "[(0, 4), (1, 9)]",
            "[]",
            "0",
        ],
    },
    // A tuple keeps one shape per position, so a pair of an int and a string
    // is readable at both positions -- in a literal, out of `enumerate`, out
    // of `entries`, and after `reverse` puts the positions the other way
    // round.
    Case {
        name: "positional",
        stdout: &[
            "1",
            "a",
            "(1, \"a\")",
            "a",
            "1",
            "0",
            "x",
            "b",
            "2",
            "(\"a\", 1)",
            "a",
            "3",
            "0",
            "1",
        ],
    },
    // `switch`: the default arm runs only when no case matched wherever it is
    // written, only the first match runs, the case expressions are evaluated
    // in written order until one does, there is no fall-through, a float never
    // equals an int case, a `break` stops the switch and not the loop around
    // it, a `continue` still reaches that loop, and the Myanmar spelling works.
    Case {
        name: "switch",
        stdout: &[
            "nine",
            "fallback",
            "no-match",
            "only-default",
            "1",
            "2",
            "probe-two",
            "float-one",
            "inner",
            "after-switch",
            "true",
            "other",
            "tail",
            "one",
            "tail",
            "other",
            "tail",
            "0",
            "after",
            "1",
            "after",
            "3",
            "after",
            "seven",
        ],
    },
    // `str()` of an int (positive, negative, zero), a float (fractional, whole,
    // -0.0, a small and a very large one), a bool and a string; `{…}`
    // interpolation with the same display forms, an escaped brace pair, a
    // concatenated conversion, and a parameter from both call kinds.
    Case {
        name: "stringify",
        stdout: &[
            "42",
            "-7",
            "0",
            "2.5",
            "3.0",
            "True",
            "False",
            "မြန်မာ",
            "n = 42, f = 2.5",
            "yes = True, s = မြန်မာ",
            "brace { 42 }",
            "42 2.5 False",
            "sum = 43",
            "Hi, World!",
            "Hi, မြန်မာ!",
            "num = 9",
        ],
    },
    // `for` over a list, a tuple, a set and a dict (whose iteration yields its
    // keys), then `continue` and `break` inside a collection loop.
    Case {
        name: "iteration",
        stdout: &["10", "20", "30", "1", "2", "3", "a", "b", "a", "b", "10"],
    },
    // Text counted, read, sliced, reversed, searched, split and walked by
    // grapheme cluster: a Myanmar syllable is one character, so `မြန်မာ` is
    // three of them, `s[1]` is `န်` and `reverse` keeps each cluster whole.
    Case {
        name: "clusters",
        stdout: &[
            "3",
            "5",
            "0",
            "မြ",
            "မာ",
            "န်!",
            "န်မာ",
            "မြန်",
            "[b]",
            "မာန်မြ",
            "cba",
            "2",
            "0",
            "-1",
            "2",
            "1",
            "2",
            "မာ",
            "န်",
            "မြ",
            "န်",
            "မာ",
            "1",
            "0",
            "မြ",
            "1",
            "1",
        ],
    },
    // `floor`, `ceil` and `round`: positive, negative, exact half, an int
    // argument, an int beyond 2^53 (the interpreter converts to a double
    // first), and one reached through a function's parameter.
    Case {
        name: "rounding",
        stdout: &[
            "3",
            "4",
            "3",
            "-3",
            "-3",
            "-2",
            "2",
            "7",
            "9007199254740992",
            "0",
            "1",
            "-1",
            "2",
        ],
    },
    // `add(a, b)` called directly, called through `twice(x)`, and called as
    // part of an expression whose other operand is another call.
    Case {
        name: "calls",
        stdout: &["13", "12", "7"],
    },
    // More than six arguments: extra arguments travel on the stack. Covers a
    // direct eight-argument call, a nested nine-argument call, a nine-argument
    // call through a function value, and `min` / `max` over eight candidates.
    Case {
        name: "many_args",
        stdout: &["87654321", "52", "285", "1", "9"],
    },
    // Self-recursion where each call needs its own frame: `factorial(10)`
    // nests ten deep and `fib(15)` fans out into hundreds of calls.
    Case {
        name: "recursion",
        stdout: &["3628800", "610"],
    },
    // Mutual recursion: `is_even` and `is_odd` call each other, so a call to
    // a function defined later in the file has to work.
    Case {
        name: "mutual",
        stdout: &["1", "0", "0"],
    },
    // Three locals in one frame (`sum`, `diff`, `prod`) with prints between
    // them and around the call, so nothing survives by luck in a register.
    Case {
        name: "locals",
        stdout: &["before", "13", "65", "65", "after"],
    },
    // Arguments that are themselves calls, nested two deep, plus a callee that
    // prints while its argument is being evaluated (`noisy(1)` before
    // `noisy(2)`, left to right as the interpreter does it).
    Case {
        name: "nested",
        stdout: &["22", "9", "1", "2", "3"],
    },
    // Float literals, a zero and a negated float, printed with the
    // interpreter's exact spelling (`0.30000000000000004`, not `0.3`).
    Case {
        name: "floats",
        stdout: &["1.5", "0.0", "-2.25", "0.30000000000000004"],
    },
    // True division and mixed int/float arithmetic: `7 / 2` must be `3.5`
    // rather than a truncated `3`, and the compound assignments stay float.
    Case {
        name: "floatmath",
        stdout: &[
            "3.5",
            "0.3333333333333333",
            "6.0",
            "3.5",
            "4.0",
            "0.25",
            "3.3333333333333335",
            "1.5",
        ],
    },
    // Ordering promotes an int, but `==` keeps the interpreter's rule that an
    // int and a float are never equal, and `0.1 + 0.2` is not `0.3`.
    Case {
        name: "floatcmp",
        stdout: &["True", "False", "False", "True", "True", "False"],
    },
    // Floats through parameters and returns, a call nested in a call's
    // argument, and an int argument promoted at the call site.
    Case {
        name: "floatfn",
        stdout: &["3.0", "4.5", "1.5"],
    },
    // Raising and catching: an identity clause, `E178` (every raise), `E`
    // (anything), and a raise from inside a function that crosses a clause
    // which does not match it -- running that clause's finally first -- before
    // the caller's own clause takes it.
    Case {
        name: "raise",
        stdout: &[
            "start",
            "caught by identity",
            "insufficient",
            "identity finally",
            "caught by E178",
            "second",
            "caught by E",
            "third",
            "inner finally",
            "outer caught",
            "negative",
            "plain body",
            "plain finally",
            "end",
        ],
    },
    // A run-time arithmetic error is catchable like a raise: `E` takes it and
    // binds its code, a named clause matches `E037`/`E038`/`E039`, a matching
    // clause still runs its `finally`, and `E178` does not take a panic. The
    // program then ends uncaught with the interpreter's exact `E038` line.
    Case {
        name: "arith_catch",
        stdout: &[
            "E036",
            "caught E037",
            "caught E038",
            "finally",
            "caught E039",
        ],
    },
    // Writing a character of text: the language keeps text immutable, so the
    // store compiles and raises the interpreter's `E139` with its line. A
    // clause takes it and the text is unchanged; the last write is uncaught.
    Case {
        name: "text_write",
        stdout: &["မြ", "3", "caught E139", "မြန်မာ", "န်"],
    },
    // A nested write: the inner collection is read, a copy is changed and
    // lifted back into its parent, so the outer collection takes the change
    // while another binding of the same value keeps its own contents. Three
    // levels, a dict of lists, a tuple of lists and `+=` into an element. The
    // last three writes put a printing call in an index: `pick` appears once
    // per level, so no index is evaluated twice.
    Case {
        name: "nested_write",
        stdout: &[
            "[[1, 9], [3, 4]]",
            "[[[1, 2]], [[3, 8]]]",
            "[[1, 9], [3, 4]]",
            "[[99, 9], [3, 4]]",
            "{\"a\": [7, 2]}",
            "[[1, 2], [3, 9]]",
            "([5], [2])",
            "pick",
            "[[1, 9], [3, 4]]",
            "pick",
            "[[1, 7], [3, 4]]",
            "pick",
            "[[[1, 8]], [[3, 4]]]",
        ],
    },
    // `{အတု <field>}` in a constructor: the field is read off the object being
    // built and displayed by its kind (int, float, text, bool, list). A field
    // that is not set yet raises `E059` on the literal's line -- caught once,
    // then uncaught, so the program exits 1 after the last printed line.
    Case {
        name: "self_field_text",
        stdout: &[
            "အမှတ် = (3, 4)",
            "3",
            "n=7 f=2.5 s=မြန်မာ b=True l=[1, 2]",
            "7",
            "caught E059",
        ],
    },
    // `sum()` over a list, a tuple, a set and a parameter (int and float
    // elements), with the interpreter's f64 accumulation and saturating int
    // answer, and `keys()` over a dict: printed, indexed and iterated.
    Case {
        name: "reducers",
        stdout: &[
            "6",
            "3.75",
            "9",
            "15",
            "60",
            "9223372036854775807",
            "10",
            "0.75",
            "[\"a\", \"b\"]",
            "2",
            "b",
            "a",
            "b",
            "[\"a\", \"b\"]",
        ],
    },
    // A class and its object: the constructor's fields in the order they were
    // set, the interpreter's `repr`, and field reads that answer a dynamic
    // pair (an int and a string here).
    Case {
        name: "objects",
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
    },
    // The dot spelling of an object field read (`p.x`), also through a
    // field of another object and inside a function parameter.
    Case {
        name: "object_dot_field",
        stdout: &["3", "4", "3", "3"],
    },
    // Method calls on receivers that are not plain names: list elements,
    // a call result and a field read.
    Case {
        name: "method_receiver_expr",
        stdout: &["6", "40", "5", "making", "10", "14", "16"],
    },
    // A function that returns an object or null has a dynamic result; each
    // return path carries its tag, and the caller can print it, compare it
    // with null and call a method on it.
    Case {
        name: "object_or_null_return",
        stdout: &[
            "Point {x: 4}",
            "8",
            "null",
            "True",
            "null E031",
        ],
    },
    // A class object used as a condition, directly or through a mixed
    // collection element, raises the value model's `E043` at run time; a
    // clause for `E043` catches it.
    Case {
        name: "object_condition",
        stdout: &[
            "before",
            "caught if",
            "caught while",
            "after",
        ],
    },
    // `{အတု <field>}` in a class method reads the receiver's field, directly,
    // after a field write, through a class-name call and through a run-time
    // receiver dispatched to the matching class method.
    Case {
        name: "self_field_method",
        stdout: &[
            "(3, 4)",
            "now 8",
            "(8, 4)",
            "(8, 4)",
            "name မောင်",
        ],
    },
    // `len()` of an object raises the value model's `E110` with the call line
    // at run time, and a clause for `E110` catches it.
    Case {
        name: "object_len_error",
        stdout: &["object len caught"],
    },
    // `len()` of a settled non-collection (int, float, bool, function) raises
    // the value model's `E110` with the call line, catchable by a clause.
    Case {
        name: "len_noncollection_error",
        stdout: &[
            "int len caught",
            "float len caught",
            "bool len caught",
            "fn len caught",
            "2",
        ],
    },
    // Indexing an object raises the value model's `E051` with the statement's
    // line at run time, and a clause for `E051` catches it.
    Case {
        name: "object_index_error",
        stdout: &["index caught"],
    },
    // Iterating an object raises the value model's `E045` with the loop line
    // at run time, and a clause for `E045` catches it.
    Case {
        name: "object_iter_error",
        stdout: &["iter caught"],
    },
    // Iterating a bool, null or function value raises the value model's `E045`
    // with the loop line, catchable by a clause.
    Case {
        name: "iter_noncollection_error",
        stdout: &[
            "bool iter caught",
            "null iter caught",
            "fn iter caught",
            "done",
        ],
    },
    // Ordering a bool, or a bool against another kind, raises the value model's
    // `E042` with the statement line and kind names, catchable by a clause.
    Case {
        name: "order_bool_error",
        stdout: &[
            "bool bool",
            "int bool",
            "str bool",
            "True",
            "True",
        ],
    },
    // Any settled non-bool condition raises the value model's `E043` with the
    // condition's line and kind name, catchable by a clause.
    Case {
        name: "condition_nonbool_error",
        stdout: &[
            "before",
            "int",
            "float",
            "str",
            "list",
            "dict",
            "while",
            "dyn",
            "after",
        ],
    },
    // Arithmetic on a settled non-number raises the value model's `E040` with
    // the operator's line and both kind names, catchable by a clause.
    Case {
        name: "arith_nonnumber_error",
        stdout: &[
            "ab",
            "5",
            "1.0",
            "str_int",
            "int_str",
            "str_sub",
            "bool",
            "list",
            "div_str",
            "rem_str",
        ],
    },
    // `!` of a non-bool raises the value model's `E043` with the operator's
    // line and kind name, catchable by a clause.
    Case {
        name: "not_nonbool_error",
        stdout: &[
            "False",
            "True",
            "int",
            "float",
            "str",
            "list",
            "null",
            "dyn",
        ],
    },
    // `-` of a non-number raises the value model's `E040` with the operator's
    // line and kind name, catchable by a clause.
    Case {
        name: "neg_nonbool_error",
        stdout: &["-5", "-1.5", "5", "1.5", "-7", "-1.5", "str", "list", "null", "dyn"],
    },
    // Storing through an object index raises the value model's `E051` with the
    // statement's line at run time, and a clause for `E051` catches it.
    Case {
        name: "object_store_index_error",
        stdout: &["caught"],
    },
    // Arithmetic on an object raises the value model's `E040` with the
    // statement's line at run time, and a clause for `E040` catches it.
    Case {
        name: "object_arith_error",
        stdout: &["arith caught"],
    },
    // `abs()` of an object raises the value model's `E110` with the call
    // line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_abs_error",
        stdout: &["abs caught"],
    },
        // `reverse()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_reverse_error",
        stdout: &["reverse caught"],
    },
    // `push()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_push_error",
        stdout: &["push caught"],
    },
    // `slice()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_slice_error",
        stdout: &["slice caught"],
    },
    // `contains()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_contains_error",
        stdout: &["contains caught"],
    },
    // `join()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_join_error",
        stdout: &["join caught"],
    },
    // `pop()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_pop_error",
        stdout: &["pop caught"],
    },
    // `sort()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_sort_error",
        stdout: &["sort caught"],
    },
    // `insert()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_insert_error",
        stdout: &["insert caught"],
    },
    // `remove()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_remove_error",
        stdout: &["remove caught"],
    },
    // `enumerate()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_enumerate_error",
        stdout: &["enumerate caught"],
    },
    // `trim()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_trim_error",
        stdout: &["trim caught"],
    },
    // `upper()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_upper_error",
        stdout: &["upper caught"],
    },
    // `lower()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_lower_error",
        stdout: &["lower caught"],
    },
    // `keys()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_keys_error",
        stdout: &["keys caught"],
    },
    // `values()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_values_error",
        stdout: &["values caught"],
    },
    // `entries()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_entries_error",
        stdout: &["entries caught"],
    },
    // `sum()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_sum_error",
        stdout: &["sum caught"],
    },
    // `split()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_split_error",
        stdout: &["split caught"],
    },
    // `find()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_find_error",
        stdout: &["find caught"],
    },
    // `starts_with()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_starts_with_error",
        stdout: &["starts_with caught"],
    },
    // `ends_with()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_ends_with_error",
        stdout: &["ends_with caught"],
    },
    // `replace()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_replace_error",
        stdout: &["replace caught"],
    },
    // `input()` of an object raises the value model's `E110` with the
    // call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_input_error",
        stdout: &["input caught"],
    },
    // `len()` of a run-time value that holds an object raises the value
    // model's `E110` with the call line at run time, and a clause for `E110`
    // catches it.
    Case {
        name: "object_len_dynamic_error",
        stdout: &["1", "2", "dynamic len caught"],
    },
    // `join()` with an object separator raises the value model's `E110` with
    // the call line at run time, and a clause for `E110` catches it.
    Case {
        name: "object_join_separator_error",
        stdout: &["join separator caught"],
    },
    // A raise's message may be any value; the value model displays it.
    Case {
        name: "raise_value_message",
        stdout: &["42", "[1, 2]", "Point {x: 1}"],
    },
    // Indexing or storing through an index on a settled non-collection raises
    // the value model's `E051` with the statement line, catchable by a clause.
    Case {
        name: "index_noncollection_error",
        stdout: &[
            "index caught",
            "store caught",
            "float index caught",
            "null index caught",
        ],
    },
    // A wrong index operand (object, float, bool, null, text, collection or
    // dynamic non-int) in an index read/write, slice, insert or remove raises
    // the value model's `E048` with the call line, catchable by a clause.
    Case {
        name: "index_object_error",
        stdout: &[
            "index caught",
            "store caught",
            "slice caught",
            "insert caught",
            "remove caught",
            "[1, 2, 3]",
            "2",
            "2",
            "1",
            "read float",
            "read bool",
            "read null",
            "read string",
            "read list",
            "read tuple",
            "read set",
            "read dict",
            "read dynamic",
            "write float",
            "write bool",
            "write null",
            "write string",
            "write list",
            "write dynamic",
            "slice float",
            "slice bool",
            "slice null",
            "slice string",
            "slice tuple",
            "slice dynamic",
            "insert float",
            "insert bool",
            "insert null",
            "insert string",
            "insert list",
            "insert dynamic",
            "remove float",
            "remove bool",
            "remove null",
            "remove string",
            "remove set",
            "remove dynamic",
            "[1, 2, 3]",
        ],
    },
    // Objects compare by their printed form: two equal objects are equal,
    // lists and `contains` use that equality, an object against another kind
    // is unequal, and ordering an object raises `E042` at run time.
    Case {
        name: "object_compare",
        stdout: &[
            "True",
            "False",
            "False",
            "True",
            "False",
            "True",
            "True",
            "True",
            "False",
            "True",
            "caught E042",
        ],
    },
    // The conversion builtins follow the value model's `convert_value`:
    // `str`/`စာ`, `int`/`ကိန်းပြည့်`, `float`/`ဒဿမ`, `bool`/`ဘူလ်` and
    // `ကိန်း`/`digits` over static and dynamic values, with catchable `E055`.
    Case {
        name: "type_conversions",
        stdout: &[
            "19",
            "19",
            "-7",
            "42",
            "3",
            "-3",
            "1",
            "0",
            "2",
            "-9223372036854775808",
            "3.0",
            "2.5",
            "1000.0",
            "1.0",
            "0.0",
            "3.5",
            "7.0",
            "inf",
            "NaN",
            "0.30000000000000004",
            "3.141592653589793",
            "False",
            "True",
            "False",
            "False",
            "True",
            "True",
            "False",
            "True",
            "False",
            "True",
            "True",
            "False",
            "42",
            "2.5",
            "11",
            "7",
            "2.5",
            "[1, \"x\", True]",
            "(1, 2)",
            "number branch",
            "1",
            "42",
            "2.5",
            "True",
            "True",
            "2.5",
            "42",
            "2.5",
            "int text caught",
            "int overflow caught",
            "bool text caught",
            "digits bool caught",
            "float text caught",
        ],
    },
    // A call through a function value with too few or too many arguments
    // raises `E033` at run time; a clause for `E033` catches it.
    Case {
        name: "callvalue_arity_error",
        stdout: &[
            "3",
            "few caught",
            "many caught",
            "8",
            "lambda caught",
        ],
    },
    // A file write spells any value with the display rules: a collection,
    // null, a function value and a run-time value.
    Case {
        name: "file_write_display",
        stdout: &["[1, \"x\"]", "null", "add", "1", "1!"],
    },
    // A file write path that is not text raises the value model's `E144` at
    // run time; a clause for `E144` catches it.
    Case {
        name: "file_path_nontext_error",
        stdout: &["hi", "int", "list", "dyn"],
    },
    // A dict literal whose key is not text compiles and raises the canonical
    // `E185` at run time with the literal's line; a clause for `E185` catches
    // it.
    Case {
        name: "dict_key_nontext_error",
        stdout: &["1", "int", "bool", "list", "dyn", "done"],
    },
    // A dict index read or write with a non-text key compiles and handles the
    // key at run time: a read raises the canonical E053 with the key's repr, a
    // write raises E185 with the key's kind name, and both are catchable. A
    // run-time key is handled by its tag: text works, non-text raises.
    Case {
        name: "dict_key_nontext_index",
        stdout: &[
            "read int caught",
            "read bool caught",
            "write int caught",
            "write bool caught",
            "{\"a\": 1, \"b\": 2}",
            "read dyn caught",
            "1",
            "write dyn caught",
            "{\"a\": 1, \"b\": 2}",
            "1",
            "3",
            "{\"a\": 1, \"b\": 2, \"c\": 3}",
            "done",
        ],
    },
    // abs, floor, ceil, round and sqrt with a settled non-number compile and
    // raise E110 with the call's line at run time; a clause for E110 catches
    // it, and numeric calls still work.
    Case {
        name: "numeric_builtin_kind_error",
        stdout: &[
            "3",
            "2",
            "3",
            "3",
            "3.0",
            "abs bool caught",
            "abs text caught",
            "floor list caught",
            "ceil bool caught",
            "round text caught",
            "sqrt bool caught",
            "sqrt list caught",
            "done",
        ],
    },
    // A call to a user function with the wrong argument count compiles and
    // raises E033 at run time with the call line, the routine name and both
    // counts; a clause for E033 catches it. The arguments are evaluated first.
    // Valid calls and default parameters still work.
    Case {
        name: "call_arity_error",
        stdout: &[
            "5",
            "hi!",
            "hi?",
            "few caught",
            "many caught",
            "default caught",
            "probe",
            "eval order caught",
            "done",
        ],
    },
    // Comparing two settled values of different kinds compiles: equality is
    // false (true for !=), and ordering raises E042 with the line and both
    // kind names, catchable by a clause for E042.
    Case {
        name: "compare_mixed_kinds",
        stdout: &[
            "False",
            "True",
            "False",
            "False",
            "True",
            "False",
            "False",
            "False",
            "False",
            "int str order caught",
            "str float order caught",
            "done",
        ],
    },
    // min/max with a settled non-number candidate compile and raise E110 with
    // the call's line at run time; a clause for E110 catches it, and every
    // argument is evaluated first.
    Case {
        name: "minmax_nonnumber_error",
        stdout: &[
            "bool caught",
            "text caught",
            "list caught",
            "object caught",
            "probe",
            "eval order caught",
            "done",
        ],
    },
    // A method without a self parameter is reached through a dynamic receiver:
    // the dispatcher calls it by its class name with the call's own arguments,
    // raises E033 for a wrong count, and E031 for a class without the method.
    Case {
        name: "dynamic_method_no_self",
        stdout: &["hi a", "hi b", "arity caught", "missing caught", "done"],
    },
    // A store through a dynamic base with a dynamic key handles the key by its
    // tag: text stores into a dict, int becomes a sequence position, and a
    // wrong tag raises E048 for a sequence or E185 for a dict, each catchable
    // with the base unchanged.
    Case {
        name: "dynamic_nested_store",
        stdout: &[
            "[{\"a\": 5}, [10, 20]]",
            "[{\"a\": 5}, [10, 9]]",
            "dict key caught",
            "seq text key caught",
            "dict bool key caught",
            "seq bool key caught",
            "[{\"a\": 5}, [10, 9]]",
            "done",
        ],
    },
    // A store of a value whose kind is only known at run time compiles: a
    // mixed or empty collection takes it directly, and a settled collection
    // widens to mixed so later reads keep the stored tag.
    Case {
        name: "mixed_store_dynamic",
        stdout: &[
            "[\"z\", \"a\"]",
            "[\"z\", 7]",
            "[1, 7]",
            "[\"z\"]",
            "{\"a\": 1, \"b\": 7}",
            "7",
            "done",
        ],
    },
    // A push/pop/insert/remove/sort whose first argument is not a variable
    // compiles and raises the value model's `E110` at run time; a clause for
    // `E110` catches it, and a list variable still works.
    Case {
        name: "mutating_builtin_receiver_error",
        stdout: &["[1, 2, 3]", "push", "pop", "insert", "remove", "sort", "dyn", "done"],
    },
    // `json.parse` of a non-text value raises the value model's `E129` at run
    // time; a clause for `E129` catches it.
    Case {
        name: "json_parse_nontext_error",
        stdout: &["[1, 2]", "dyn", "list", "null"],
    },
    // `json.get` with a key that is not text answers the default: a settled
    // non-text key can never match a text-keyed dict, and a run-time key is
    // looked up only when its tag is text.
    Case {
        name: "json_get_nontext_key",
        stdout: &["1", "9", "9", "9", "9", "1", "9", "5", "9"],
    },
    // A request URL that is not text raises the value model's `E079` at run
    // time; a clause for `E079` catches it.
    Case {
        name: "request_url_nontext_error",
        stdout: &["int", "list", "dyn"],
    },
    // A route registration whose path is not text raises the value model's
    // `E130` at run time; a clause for `E130` catches it.
    Case {
        name: "route_path_nontext_error",
        stdout: &["dyn", "int", "list"],
    },
    // A run-time receiver whose class lacks the method raises `E031`, and one
    // whose method takes another count raises `E033`; both can be caught.
    Case {
        name: "method_runtime_errors",
        stdout: &[
            "6",
            "40",
            "13",
            "5",
            "missing caught",
            "arity caught",
            "known missing caught",
            "self placeholder caught",
            "self placeholder name caught",
            "field write caught",
        ],
    },
    // The `server` library's response values: `reply`, `header` and
    // `redirect` build the interpreter's object, field for field.
    Case {
        name: "server_values",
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
    },
    // `<fn> အဖြစ် <alias>`: a call to the alias reaches the function it
    // names, and the alias statement itself costs nothing.
    Case {
        name: "alias_statement",
        stdout: &["3", "30"],
    },
    // `<n> ကို စောင့်ပါ။` lowers to the `အချိန်` library's `စောင့်` with its
    // import added, so a zero amount sleeps and the program carries on.
    Case {
        name: "wait_statement",
        stdout: &["before", "after"],
    },
    // `xs[i] += n` and `d[k] += n`: one read, the operator, one write.
    Case {
        name: "compound_index",
        stdout: &["[11, 2, 3]", "6"],
    },
    // `<value> သည် <type>`: a settled kind decides at build time.
    Case {
        name: "type_test",
        stdout: &["x is not str", "f is float", "b is bool"],
    },
    // The same test on a mixed collection's element reads its run-time tag.
    Case {
        name: "dyn_type_test",
        stdout: &["elem is str", "first is not str"],
    },
    // Type tests for `object`, `null` and `func`.
    Case {
        name: "type_test_objects",
        stdout: &[
            "p is object",
            "p is not null",
            "n is null",
            "double is func",
        ],
    },
    // `x = loop { ... break <value> }`, with the default seed and a nested
    // plain loop whose break value is dropped.
    Case {
        name: "loop_value",
        stdout: &["12", "hi", "2"],
    },
    // `break <value>` in a plain loop evaluates the value and ends the loop.
    Case {
        name: "break_value",
        stdout: &["done"],
    },
    // `map`/`filter`/`reduce` add their Akkhara body on first use, so the
    // callback is an ordinary function value.
    Case {
        name: "hof",
        stdout: &["[2, 4, 6, 8, 10]", "[2, 4]", "15"],
    },
    // A named function is a callback too, and the Myanmar spelling works.
    Case {
        name: "hof_named",
        stdout: &["[2, 4, 6]", "[3, 4]", "[1, 4, 9]"],
    },
    // A name the program defines itself keeps its own meaning.
    Case {
        name: "hof_own",
        stdout: &["mine"],
    },
    // The Myanmar spelling of the same three helpers, with a named callback.
    Case {
        name: "hof_my",
        stdout: &["[2, 4, 6, 8, 10]", "[2, 4]", "15", "[1, 4, 9]"],
    },
    // A `break`, a `continue` and a `return` that leave a `try`/`finally`: each
    // runs the `finally` (the inner one first when two enclose the jump), then
    // goes where it was aimed. The break in the first loop stores its value
    // before the block runs, so the loop answers 7.
    // `str()` of an element read out of a mixed collection: the tag travels
    // with the value, so the runtime spells it (int, text, float, bool) and
    // `len` counts the text that comes back.
    // A write to a `pin` binding raises `E104` where it is written, so a
    // clause for that code catches it and the value stays what it was.
    // A library alias written as its own statement (with no `use` line) names
    // the library, so a call through the alias resolves and runs.
    // A function value's text: a named function prints its name and a lambda
    // prints `<fn>`, at the top level and through `str`.
    Case {
        name: "print_fn",
        stdout: &["double", "double", "double", "6", "<fn>", "<fn>"],
    },
    // A mixed collection is iterated, compared and edited: each element keeps
    // its own tag, so `for`, `==`/`!=`, `pop` and `remove` answer from the
    // values themselves.
    Case {
        name: "dyn_iter",
        stdout: &[
            "1", "a", "1", "a", "True", "True", "False", "True", "a", "[1]", "a", "[1, 2]",
        ],
    },
    // Arithmetic, ordering, `sum` and `sort` over a value read out of a mixed
    // collection: each tag decides at run time, and the answer is the pair the
    // two values produce.
    Case {
        name: "dyn_arith",
        stdout: &[
            "2", "2", "0.5", "3.5", "ab", "0", "5.0", "1", "True", "True", "True", "False",
            "True", "6.5", "6", "[1.5, 2, 3]", "[\"a\", \"b\", \"c\"]", "2",
        ],
    },
    // `null` with an operator: equality answers, and arithmetic, ordering and
    // `len` raise the value model's sentence at the operator's line.
    Case {
        name: "null_ops",
        stdout: &[
            "False", "True", "True", "False", "E040", "E040 other side", "E042",
            "E042 other side", "E042 two nulls", "E110 len", "done",
        ],
    },
    // A dynamic element compared with `null`: equality answers from the tag,
    // ordering raises E042, and non-null ordering still works (N1-2).
    Case {
        name: "null_compare_dynamic",
        stdout: &[
            "True",
            "False",
            "False",
            "False",
            "False",
            "True",
            "False",
            "False",
            "True",
            "False",
            "True",
            "True",
            "True",
            "True",
            "True",
            "False",
            "caught null int",
            "caught int null",
            "caught two nulls",
            "caught non-null null",
            "caught text null",
            "done",
        ],
    },
    // The run-time errors those values raise: the value model's sentences, each
    // caught by a clause for its code.
    Case {
        name: "dyn_errors",
        stdout: &[
            "E040", "2", "E036", "E038", "E042", "E110 sum", "E110 sort", "done",
        ],
    },
    Case {
        name: "lib_alias_stmt",
        stdout: &["True", "True", "True", "True"],
    },
    Case {
        name: "pin_write",
        stdout: &["1", "caught E104", "1", "caught compound", "1"],
    },
    Case {
        name: "dyn_str",
        stdout: &["1", "a", "2.5", "True", "2.5", "1"],
    },
    // A trailing parameter with a default is filled in the call's own frame:
    // `greet("A")` prints `A!`, and `f`'s defaults read the parameters before
    // them (`f(1)` is `[1, 2, 4]`).
    Case {
        name: "defaults",
        stdout: &[
            "A!", "B?", "[1, 2, 4]", "[1, 5, 10]", "[1, 5, 9]", "10",
        ],
    },
    // A class method reached through its class name and through an object:
    // the object fills the method's `self` parameter.
    Case {
        name: "methods",
        stdout: &["6", "6", "10", "7", "6"],
    },
    // `grid[row, column]` reads, writes and adds through the table form.
    Case {
        name: "multi_index",
        stdout: &["2", "3", "20", "20", "8", "[[1, 20], [8, 4]]"],
    },
    Case {
        name: "break_finally",
        stdout: &[
            "start", "body", "fin", "7", "1", "cfin", "cfin", "cfin", "30", "inner", "outer",
            "42", "end",
        ],
    },
];

fn akk() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_akk"))
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("native")
        .join("fixtures")
}

/// A clean directory per case and build mode, so the interpreter's `.akop`
/// and the executable from one run cannot leak into another.
fn work_dir(name: &str, label: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("native-tests")
        .join(format!("{name}-{label}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("a work directory");
    dir
}

fn text(bytes: &[u8]) -> String {
    // Normalize CRLF so the expectations hold on every platform.
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Drops the `Compiled in ...` line the interpreter prints when it has to
/// build, so only the program's own output is compared.
fn program_output(stdout: String) -> String {
    let lines: Vec<&str> = stdout
        .lines()
        .filter(|line| !line.starts_with("Compiled in "))
        .collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

fn expected(lines: &[&str]) -> String {
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

/// The path `akk build` writes for `source`: beside it, with the platform's
/// executable suffix.
fn executable_for(source: &Path) -> PathBuf {
    let mut name = source
        .file_stem()
        .map(|stem| stem.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("program"));
    name.push(std::env::consts::EXE_SUFFIX);
    source.with_file_name(name)
}

fn run(command: &mut Command) -> Output {
    command
        .output()
        .unwrap_or_else(|error| panic!("failed to run {:?}: {error}", command))
}

/// `akk <path>`: the compiled program, which is the reference for most cases.
fn interpret(source: &Path) -> Output {
    run(&mut Command::new(akk()).arg(source))
}

/// `akk build <path>` (plus `--no-opt`), which must write the executable.
fn build(source: &Path, optimize: bool) -> Output {
    let mut command = Command::new(akk());
    command.arg("build").arg(source);
    if !optimize {
        command.arg("--no-opt");
    }
    run(&mut command)
}

fn execute(program: &Path) -> Output {
    run(&mut Command::new(program))
}

/// `server` in a compiled program: `serve` builds, and the loop it runs is
/// checked over TCP by `tests/server/nativecheck.py`, which needs a free port
/// and a real client. Here a serving program only has to build -- running it
/// would block -- a route registration still costs nothing, a handler may read
/// the request object (`req ၏ လမ်း`, its params), and a field the object does
/// not carry is still refused because its kind is unknown.
#[test]
fn the_server_library_builds_a_serving_program() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let mut failures = Vec::new();
    // A program with routes and a `serve` builds, and writes its executable.
    {
        let name = "server_serve_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a serving program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A handler that reads the request object builds: the route's parameter is
    // typed as that object, so `req ၏ လမ်း` and `req ၏ လမ်းအပိုင်း["id"]` have
    // kinds instead of being dynamic.
    {
        let name = "server_request_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a handler that reads the request: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A field the request object does not carry is still the documented
    // refusal: its kind is unknown, so nothing downstream can be typed.
    {
        let name = "server_field_refused";
        let dir = work_dir(name, "refuse");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        let stderr = text(&built.stderr);
        if built.status.success() {
            failures.push(format!("{name}: `akk build` succeeded, it should refuse"));
        } else {
            if !stderr.contains("E177") {
                failures.push(format!(
                    "{name}: the refusal should carry E177, got: {stderr}"
                ));
            }
            if !stderr.contains("dynamic") {
                failures.push(format!(
                    "{name}: the refusal should name the dynamic value, got: {stderr}"
                ));
            }
            if executable_for(&source).exists() {
                failures.push(format!("{name}: a refused build wrote an executable"));
            }
        }
    }
    // Route registration is accepted, and answers nothing on either engine.
    {
        let name = "server_routes_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a route registration: {}",
                text(&built.stderr)
            ));
        } else {
            let compiled = execute(&executable_for(&source));
            let interpreted = interpret(&source);
            if text(&compiled.stdout) != text(&interpreted.stdout)
                || compiled.status.code() != interpreted.status.code()
            {
                failures.push(format!(
                    "{name}: the two engines disagree (built: {:?}/{:?}, interpreted: {:?}/{:?})",
                    compiled.status.code(),
                    text(&compiled.stdout),
                    interpreted.status.code(),
                    text(&interpreted.stdout)
                ));
            }
        }
    }
    // A path built at run time is still a route: the registration calls
    // `rt_route_add` and the program builds, without a `serve` to run it.
    {
        let name = "server_dynamic_route_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a route with a run-time path: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A request builds when the URL is written where the call is: the
    // address, the request line and the failure text are all decided before
    // the program runs. The program is only built, never run.
    {
        let name = "request_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a request to a dotted address: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A POST builds too: the head is decided where the call is, and the body
    // is the text written there.
    {
        let name = "request_post_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a POST to a dotted address: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A POST body that is not text is sent as the text `str(body)` writes:
    // a number's digits, `True`/`False`. Built only, never run.
    {
        let name = "request_body_any";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a non-text POST body: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A URL with `user:pass@` builds: the credentials travel as
    // `Authorization: Basic ...`, for a GET and a POST. Built only.
    {
        let name = "request_userinfo_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a URL with a user name: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // A host name builds where the runtime links a resolver (Windows); the
    // address is looked up where the request is sent. A Linux build refuses
    // the name instead, because its runtime is syscalls only.
    {
        let name = "request_name_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

                let built = build(&source, true);
        let stderr = text(&built.stderr);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a host name: {stderr}"
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!(
                "{name}: the build wrote no executable"
            ));
        }
    }
    // A run-time URL builds: the URL is read where the request is sent
    // (`rt_http_url_get`/`rt_http_url_post`). Built only.
    {
        let name = "request_dynamic_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a URL known only at run time: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // `https://` builds on Windows (WinHTTP, N5-2) and is refused with `E177`
    // (naming TLS) on Linux, where no TLS stack is linked.
    for (name, reason) in [("request_https", "TLS")] {
        let dir = work_dir(name, "refuse");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");

        let built = build(&source, true);
        let stderr = text(&built.stderr);
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            if !built.status.success() {
                failures.push(format!(
                    "{name}: Windows should build https through WinHTTP, got: {stderr}"
                ));
            } else if !executable_for(&source).exists() {
                failures.push(format!("{name}: the build wrote no executable"));
            }
            continue;
        }
        if built.status.success() {
            failures.push(format!("{name}: `akk build` succeeded, it should refuse"));
            continue;
        }
        if !stderr.contains("E177") || !stderr.contains(reason) {
            failures.push(format!(
                "{name}: the refusal should carry E177 and name {reason}, got: {stderr}"
            ));
        }
        if executable_for(&source).exists() {
            failures.push(format!("{name}: a refused build wrote an executable"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} server check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn built_programs_match_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let mut failures = Vec::new();
    for case in CASES {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let name = format!("{} ({label})", case.name);
            let dir = work_dir(case.name, label);
            let source = dir.join(format!("{}.akk", case.name));
            fs::copy(fixtures().join(format!("{}.akk", case.name)), &source).expect("the fixture");

            let reference = interpret(&source);
            let reference_stdout = program_output(text(&reference.stdout));
            let reference_exit = reference.status.code().unwrap_or(-1);

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name}: `akk build` failed with {}\n    stderr: {}",
                    built.status,
                    text(&built.stderr).trim()
                ));
                continue;
            }

            let program = executable_for(&source);
            if !program.exists() {
                failures.push(format!(
                    "{name}: no executable was written to {}",
                    program.display()
                ));
                continue;
            }

            let native = execute(&program);
            let native_stdout = text(&native.stdout);
            let native_exit = native.status.code().unwrap_or(-1);

            let want = expected(case.stdout);
            if native_stdout != want {
                failures.push(format!(
                    "{name}: stdout was {native_stdout:?}, expected {want:?}"
                ));
            }
            if native_stdout != reference_stdout {
                failures.push(format!(
                    "{name}: the executable and the interpreter disagree\n    executable: {native_stdout:?}\n    interpreter: {reference_stdout:?}"
                ));
            }
            if native_exit != reference_exit {
                failures.push(format!(
                    "{name}: exit code {native_exit}, the interpreter exited {reference_exit}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} native check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `input(prompt)` reads one line of standard input: the prompt is written
/// with no newline, a `\r\n` ending is one terminator (not a second empty
/// line), and the end of input answers an empty line.
#[test]
fn the_input_builtin_reads_a_line_from_stdin() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let mut failures = Vec::new();
    for (optimize, label) in [(true, "opt"), (false, "no-opt")] {
        let dir = work_dir("input_text", label);
        let source = dir.join("input_text.akk");
        fs::copy(fixtures().join("input_text.akk"), &source).expect("the fixture");

        let built = build(&source, optimize);
        if !built.status.success() {
            failures.push(format!(
                "input_text ({label}): `akk build` failed with {}\n    stderr: {}",
                built.status,
                text(&built.stderr).trim()
            ));
            continue;
        }
        let program = executable_for(&source);

        // Two answers, with the Windows line ending, and the empty line of an
        // input that has ended.
        for (stdin, want) in [
            ("Dara\r\nignored\r\nZaw\r\n", "Name: Hello, Dara!\nask: who? yes\n"),
            ("", "Name: Hello, !\nask: who? no\n"),
        ] {
            use std::io::Write;
            let mut child = Command::new(&program)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("spawn the built program");
            child
                .stdin
                .as_mut()
                .expect("stdin pipe")
                .write_all(stdin.as_bytes())
                .expect("write stdin");
            let native = child.wait_with_output().expect("wait for the program");
            let stdout = text(&native.stdout);
            if stdout != want {
                failures.push(format!(
                    "input_text ({label}, stdin {stdin:?}): stdout was {stdout:?}, expected {want:?}"
                ));
            }
            if native.status.code() != Some(0) {
                failures.push(format!(
                    "input_text ({label}, stdin {stdin:?}): exit {}\n    stderr: {}",
                    native.status,
                    text(&native.stderr).trim()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} input check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `%` by zero is a run-time failure the slice can hit. The interpreter
/// reports `E038` on stderr and exits 1; the executable writes the same
/// message, with the same line number the operator's span gives it, and exits
/// 1 too.
#[test]
fn a_modulo_by_zero_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("mod_zero", "opt");
    let source = dir.join("mod_zero.akk");
    fs::copy(fixtures().join("mod_zero.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        program_output(text(&reference.stdout)),
        "before\n",
        "the interpreter prints the statement before the panic"
    );
    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    let native_stderr = text(&native.stderr);
    assert!(
        reference_stderr.contains("E038"),
        "the interpreter should report E038, got {reference_stderr:?}"
    );
    assert!(
        native_stderr.starts_with("E038"),
        "the executable should reach the panic, got {native_stderr:?}"
    );
    assert_eq!(
        native_stderr, reference_stderr,
        "the panic line should match the interpreter's byte for byte"
    );
    assert_eq!(
        native.status.code(),
        reference.status.code(),
        "exit codes should match (stderr: {})",
        text(&native.stderr).trim()
    );
    assert_eq!(native.status.code(), Some(1));
}

/// The interpreter reports `E037` for a float divided by zero, and so does the
/// executable: the divisor is checked before the divide, so the hardware never
/// produces an infinity the interpreter would not print.
#[test]
fn a_float_division_by_zero_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("float_div_zero", "opt");
    let source = dir.join("float_div_zero.akk");
    fs::copy(fixtures().join("float_div_zero.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        program_output(text(&reference.stdout)),
        "before\n",
        "the interpreter prints the statement before the panic"
    );
    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    let native_stderr = text(&native.stderr);
    assert!(
        reference_stderr.contains("E037"),
        "the interpreter should report E037, got {reference_stderr:?}"
    );
    assert!(
        native_stderr.starts_with("E037"),
        "the executable should reach the panic, got {native_stderr:?}"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// A float remainder by zero is the interpreter's `E039`: the executable writes
/// the same message to stderr, line number included, and exits 1.
#[test]
fn a_float_remainder_by_zero_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("float_rem_zero", "opt");
    let source = dir.join("float_rem_zero.akk");
    fs::copy(fixtures().join("float_rem_zero.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        program_output(text(&reference.stdout)),
        "before\n",
        "the interpreter prints the statement before the panic"
    );
    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    let native_stderr = text(&native.stderr);
    assert!(
        reference_stderr.contains("E039"),
        "the interpreter should report E039, got {reference_stderr:?}"
    );
    assert!(
        native_stderr.starts_with("E039"),
        "the executable should reach the panic, got {native_stderr:?}"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// A raise that reaches the top level terminates the built program the way it
/// terminates the interpreter: the `E178` line -- with its line number and its
/// identity -- on stderr, and exit 1.
#[test]
fn an_uncaught_raise_reports_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    for optimize in [true, false] {
        let label = if optimize { "opt" } else { "no-opt" };
        let dir = work_dir("raise_uncaught", label);
        let source = dir.join("raise_uncaught.akk");
        fs::copy(fixtures().join("raise_uncaught.akk"), &source).expect("the fixture");

        let reference = interpret(&source);
        let built = build(&source, optimize);
        assert!(
            built.status.success(),
            "`akk build` ({label}) failed: {}",
            text(&built.stderr).trim()
        );
        let native = execute(&executable_for(&source));

        assert_eq!(
            program_output(text(&reference.stdout)),
            "before\n",
            "the interpreter prints the statement before the raise"
        );
        assert_eq!(
            text(&native.stdout),
            "before\n",
            "the built program prints the statement before the raise"
        );
        let reference_stderr = text(&reference.stderr);
        let native_stderr = text(&native.stderr);
        assert!(
            reference_stderr.contains("E178 လိုင်း 2 တွင် [Broken] boom"),
            "the interpreter should report the raise, got {reference_stderr:?}"
        );
        assert_eq!(
            native_stderr, reference_stderr,
            "the built program and the interpreter should put the same line on stderr"
        );
        assert_eq!(
            native.status.code(),
            reference.status.code(),
            "exit codes should match (stderr: {})",
            native_stderr.trim()
        );
        assert_eq!(native.status.code(), Some(1));
    }
}

/// Popping an empty list is the interpreter's `E110`: the executable writes the
/// same sentence (without the line number compiled code has no span for) to
/// stderr and exits 1, and never reaches the statement after the pop.
#[test]
fn a_pop_from_an_empty_list_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("pop_empty", "opt");
    let source = dir.join("pop_empty.akk");
    fs::copy(fixtures().join("pop_empty.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        program_output(text(&reference.stdout)),
        "before\n",
        "the interpreter prints the statement before the panic"
    );
    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    let native_stderr = text(&native.stderr);
    assert!(
        reference_stderr.contains("E110") && reference_stderr.contains("pop()"),
        "the interpreter should report the empty pop, got {reference_stderr:?}"
    );
    assert_eq!(
        native_stderr.trim_end(),
        "E110 pop() စာရင်းအလွတ်မှ ဖယ်၍မရပါ",
        "the executable writes the interpreter's sentence without the line"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// A negative slice bound is the interpreter's `E110`: the executable writes
/// the same sentence with both offending values (and no line number) and exits
/// 1, and never reaches the statements after the slice.
#[test]
fn a_slice_with_a_negative_bound_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("slice_negative", "opt");
    let source = dir.join("slice_negative.akk");
    fs::copy(fixtures().join("slice_negative.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    assert!(
        reference_stderr.contains("E110") && reference_stderr.contains("slice()"),
        "the interpreter should report the negative slice, got {reference_stderr:?}"
    );
    assert_eq!(
        text(&native.stderr).trim_end(),
        "E110 slice() အနုတ်မဟုတ်သော အညွှန်းများ လိုအပ်ပါသည်၊ စတင် 1 နှင့် အဆုံး -1 ရပါသည်",
        "the executable writes the interpreter's sentence without the line"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// An index past a text's last cluster is the interpreter's `E049`, and here
/// the executable writes the same sentence *with* the source line: a string
/// index is lowered to a list read, which carries the span.
#[test]
fn a_string_index_past_the_end_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("string_index_out_of_range", "opt");
    let source = dir.join("string_index_out_of_range.akk");
    fs::copy(fixtures().join("string_index_out_of_range.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        text(&native.stdout),
        "before
",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    assert!(
        reference_stderr.contains("E049") && reference_stderr.contains("လိုင်း 5"),
        "the interpreter should report the out-of-range read, got {reference_stderr:?}"
    );
    assert_eq!(
        text(&native.stderr),
        reference_stderr,
        "the executable writes the interpreter's E049 sentence, line included"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// A destructuring count the build cannot know is checked when the program
/// runs: two names over three items is the interpreter's `E155`, written with
/// the statement's line and both numbers, and exit 1.
#[test]
fn a_destructure_count_mismatch_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let dir = work_dir("destructure_count", "opt");
    let source = dir.join("destructure_count.akk");
    fs::copy(fixtures().join("destructure_count.akk"), &source).expect("the fixture");

    let reference = interpret(&source);
    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr).trim()
    );
    let native = execute(&executable_for(&source));

    assert_eq!(
        text(&native.stdout),
        "before\n",
        "the executable prints the statement before the panic"
    );
    let reference_stderr = text(&reference.stderr);
    // The interpreter follows the sentence with a caret block quoting the
    // statement; a compiled program carries no source text at run time, so
    // the sentence itself is what both engines have to agree on.
    let sentence = reference_stderr
        .lines()
        .find(|line| line.starts_with("E155"))
        .unwrap_or_default()
        .to_string();
    assert!(
        sentence.contains("လိုင်း 5"),
        "the interpreter should report the count mismatch at line 5, got {reference_stderr:?}"
    );
    assert_eq!(
        text(&native.stderr).trim_end(),
        sentence,
        "the executable writes the interpreter's E155 sentence, line included"
    );
    assert_eq!(native.status.code(), Some(1));
    assert_eq!(native.status.code(), reference.status.code());
}

/// A negative square root is the interpreter's `E111`, and that sentence quotes
/// the value. The executable renders the same number through the writer `print`
/// uses, writes the sentence without the line (a compiled call carries no
/// span) and exits 1, without reaching the statement after the call.
#[test]
fn a_negative_square_root_panics_like_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let cases = [
        (
            "sqrt_negative_int",
            "print(\"before\");\nprint(sqrt(-4));\n",
            "-4",
        ),
        (
            "sqrt_negative_float",
            "print(\"before\");\nprint(sqrt(-1.5));\n",
            "-1.5",
        ),
        (
            "sqrt_negative_parameter",
            "fn root(v :int) {\n    return sqrt(v);\n}\nprint(\"before\");\nprint(root(-9));\n",
            "-9",
        ),
    ];
    let mut failures = Vec::new();
    for (name, source, value) in cases {
        let dir = work_dir(name, "sqrt-negative");
        let file = dir.join(format!("{name}.akk"));
        fs::write(&file, source).expect("the source");

        let reference = interpret(&file);
        let reference_stderr = text(&reference.stderr);
        if reference.status.code() != Some(1) || !reference_stderr.contains("E111") {
            failures.push(format!(
                "{name}: the interpreter should exit 1 with E111, got {}\n    stderr: {}",
                reference.status,
                reference_stderr.trim()
            ));
            continue;
        }

        let built = build(&file, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` failed: {}",
                text(&built.stderr).trim()
            ));
            continue;
        }

        let native = execute(&executable_for(&file));
        let want_stderr = format!("E111 sqrt() သည် အနုတ်မဟုတ်သော ကိန်း လိုအပ်ပါသည်၊ {value} ရပါသည်။");
        if text(&native.stderr).trim_end() != want_stderr {
            failures.push(format!(
                "{name}: stderr was {:?}, expected {want_stderr:?}",
                text(&native.stderr).trim_end()
            ));
        }
        if text(&native.stdout) != text(&reference.stdout) {
            failures.push(format!(
                "{name}: stdout was {:?}, the interpreter printed {:?}",
                text(&native.stdout),
                text(&reference.stdout)
            ));
        }
        if native.status.code() != Some(1) || native.status.code() != reference.status.code() {
            failures.push(format!(
                "{name}: exited {:?}, the interpreter exited {:?}",
                native.status.code(),
                reference.status.code()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} negative square root check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// A construct is outside the slice, with the word the message should name it
/// by. The program itself is valid: the interpreter runs it before `akk build`
/// is asked to, so the refusal is about the slice and not about the syntax.
struct Refused {
    name: &'static str,
    /// What `E177` should mention.
    mentions: &'static str,
    source: &'static str,
}

const REFUSED: &[Refused] = &[
    // A text is enumerated and indexed by grapheme cluster once the cluster
    // table is compiled in, so those constructs are cases now (see
    // `clusters.akk`), not refusals.
    // `sort` and `sum` over a heterogeneous collection now work (see
    // `dyn_arith.akk`); the comments below are about the remaining refusals.

    // A parameter that receives several element shapes is no longer refused:
    // the shapes widen to a dynamic element and the tag decides each read
    // (see `collection_param.akk`).
    // `sum` totals numbers only, and `keys` reads a dict only: the interpreter
];

/// A builtin called with the wrong kind or number of arguments is a broken
/// program, not a construct outside the slice: the interpreter reports `E110`
/// and `akk build` refuses it with the same code (and the interpreter's
/// wording), only without the line number compiled code has no span for.
struct Misuse {
    name: &'static str,
    /// What the refusal should mention.
    mentions: &'static str,
    source: &'static str,
}

const MISUSE: &[Misuse] = &[
    Misuse {
        name: "floor_kind",
        mentions: "floor",
        source: "x သည် floor(\"a\") ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },

    Misuse {
        name: "abs_kind",
        mentions: "abs",
        source: "x သည် abs(\"a\") ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },
    // `sqrt` keeps the interpreter's one-number rule: a wrong arity and a
    // non-number argument are its `E110`.
    Misuse {
        name: "sqrt_of_string",
        mentions: "sqrt",
        source: "x သည် sqrt(\"a\") ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },
    // `trim` keeps the interpreter's one-text rule: a wrong arity and a
    // non-text argument are its `E110`.
    Misuse {
        name: "trim_arity",
        mentions: "trim",
        source: "x သည် trim() ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },
    Misuse {
        name: "trim_of_int",
        mentions: "trim",
        source: "x သည် trim(1) ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },
    // `upper` keeps the interpreter's one-argument sentence and its "text
    // needed" sentence.
    Misuse {
        name: "upper_arity",
        mentions: "upper",
        source: "print(upper(\"a\", \"b\"));\n",
    },
    Misuse {
        name: "upper_of_int",
        mentions: "upper",
        source: "print(upper(1));\n",
    },
    // `lower` keeps the same two `E110` sentences.
    Misuse {
        name: "lower_arity",
        mentions: "lower",
        source: "print(lower(\"a\", \"b\"));\n",
    },
    Misuse {
        name: "lower_of_int",
        mentions: "lower",
        source: "print(lower(1));\n",
    },
    // `find` keeps the interpreter's two-argument sentence and its "both have
    // to be text" sentence.
    Misuse {
        name: "find_arity",
        mentions: "find",
        source: "print(find(\"ab\"));\n",
    },
    Misuse {
        name: "find_of_int",
        mentions: "find",
        source: "print(find(\"ab\", 1));\n",
    },
    Misuse {
        name: "min_arity",
        mentions: "min",
        source: "x သည် min() ဖြစ်၏။\nx ကို ဖော်ပြပါ။\n",
    },
    Misuse {
        name: "push_arity",
        mentions: "push",
        source: "xs မှာ [1, 2] ဖြစ်၏။\npush(xs, 1, 2);\nxs ကို ဖော်ပြပါ။\n",
    },
    Misuse {
        name: "reverse_arity",
        mentions: "reverse",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(reverse());\n",
    },
    Misuse {
        name: "insert_arity",
        mentions: "insert",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(insert(xs, 1));\n",
    },
    Misuse {
        name: "sort_extra",
        mentions: "sort",
        source: "xs မှာ [2, 1] ဖြစ်၏။\nprint(sort(xs, 1));\n",
    },
    // `slice` needs a collection, a start and an optional end, and a dict is
    // not a sequence: both are the interpreter's `E110`.
    Misuse {
        name: "slice_arity",
        mentions: "slice",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(slice(xs));\n",
    },
    Misuse {
        name: "slice_of_dict",
        mentions: "slice",
        source: "d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nprint(slice(d, 0));\n",
    },
    // `sum` totals numbers and `keys` reads a dict: anything else is the
    // interpreter's `E110`, and the build reports the same code and wording.
    Misuse {
        name: "sum_of_strings",
        mentions: "sum",
        source: "xs မှာ [\"a\", \"b\"] ဖြစ်၏။\nprint(sum(xs));\n",
    },
    Misuse {
        name: "keys_of_list",
        mentions: "keys",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(keys(xs));\n",
    },
    // `values` and `entries` read a dict too: anything else is the
    // interpreter's `E110`, and an extra argument is its one-argument error.
    Misuse {
        name: "values_of_list",
        mentions: "values",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(values(xs));\n",
    },
    Misuse {
        name: "entries_arity",
        mentions: "entries",
        source: "d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nprint(entries(d, d));\n",
    },
    // `contains` keeps the interpreter's two-argument `E110`, its
    // first-argument rule and its text-needle rule.
    Misuse {
        name: "contains_arity",
        mentions: "contains",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(contains(xs));\n",
    },
    Misuse {
        name: "contains_of_int",
        mentions: "contains",
        source: "print(contains(1, 1));\n",
    },
    Misuse {
        name: "contains_text_needle",
        mentions: "contains",
        source: "print(contains(\"abc\", 1));\n",
    },
    // `join` and `split` keep the interpreter's `E110`: its two-argument
    // sentence, its separator-first check for `join`, and its single sentence
    // for a `split` whose arguments are not text.
    Misuse {
        name: "join_arity",
        mentions: "join",
        source: "xs မှာ [1, 2] ဖြစ်၏။\nprint(join(xs));\n",
    },
    Misuse {
        name: "join_of_int",
        mentions: "join",
        source: "print(join(1, \",\"));\n",
    },
    Misuse {
        name: "join_of_dict",
        mentions: "join",
        source: "d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nprint(join(d, \",\"));\n",
    },
    Misuse {
        name: "split_of_int",
        mentions: "split",
        source: "print(split(1, \",\"));\n",
    },
    // `starts_with`/`ends_with` keep the interpreter's two-argument sentence
    // and its one "text and part" sentence.
    Misuse {
        name: "starts_with_arity",
        mentions: "starts_with",
        source: "print(starts_with(\"abc\"));\n",
    },
    Misuse {
        name: "starts_with_of_int",
        mentions: "starts_with",
        source: "print(starts_with(1, \"a\"));\n",
    },
    Misuse {
        name: "ends_with_of_int",
        mentions: "ends_with",
        source: "print(ends_with(\"abc\", 1));\n",
    },
    // `replace` keeps the interpreter's three-argument sentence and its one
    // "three texts" sentence.
    Misuse {
        name: "replace_arity",
        mentions: "replace",
        source: "print(replace(\"abc\", \"b\"));\n",
    },
    Misuse {
        name: "replace_of_int",
        mentions: "replace",
        source: "print(replace(1, \"a\", \"b\"));\n",
    },
    // `enumerate` keeps the interpreter's one-argument rule and its "collection
    // or text" sentence; a dict is not a sequence.
    Misuse {
        name: "enumerate_arity",
        mentions: "enumerate",
        source: "print(enumerate());\n",
    },
    Misuse {
        name: "enumerate_of_dict",
        mentions: "enumerate",
        source: "d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nprint(enumerate(d));\n",
    },
    Misuse {
        name: "enumerate_of_int",
        mentions: "enumerate",
        source: "print(enumerate(1));\n",
    },
];

/// Both sides must reject each program with `E110`, in both build modes, and
/// no executable may be left behind.
#[test]
fn builtin_misuse_reports_the_interpreters_code() {
    let mut failures = Vec::new();
    for case in MISUSE {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let name = format!("{} ({label})", case.name);
            let dir = work_dir(case.name, label);
            let source = dir.join(format!("{}.akk", case.name));
            fs::write(&source, case.source).expect("the source");

            let reference = interpret(&source);
            let reference_stderr = text(&reference.stderr);
            if reference.status.code() != Some(1) || !reference_stderr.contains("E110") {
                failures.push(format!(
                    "{name}: the interpreter should exit 1 with E110, got {}\n    stderr: {}",
                    reference.status,
                    reference_stderr.trim()
                ));
                continue;
            }

            let built = build(&source, optimize);
            if built.status.code() != Some(1) {
                failures.push(format!(
                    "{name}: `akk build` should exit 1, it exited {}",
                    built.status
                ));
            }
            let stderr = text(&built.stderr);
            if !stderr.contains("E110") {
                failures.push(format!(
                    "{name}: stderr should carry the interpreter's E110, was {stderr:?}"
                ));
            }
            if !stderr.contains(case.mentions) {
                failures.push(format!(
                    "{name}: stderr should mention {:?}, was {stderr:?}",
                    case.mentions
                ));
            }
            let program = executable_for(&source);
            if program.exists() {
                failures.push(format!(
                    "{name}: a refused program wrote {}",
                    program.display()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} builtin-misuse check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Everything outside the slice must fail with `E177` naming it, in both build
/// modes, and must not leave an executable behind that would silently mean
/// something else. The interpreter runs each program first, so the failure is
/// the slice's and not the parser's.
#[test]
fn unsupported_constructs_are_refused_by_name() {
    let mut failures = Vec::new();
    for case in REFUSED {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let name = format!("{} ({label})", case.name);
            let dir = work_dir(case.name, label);
            let source = dir.join(format!("{}.akk", case.name));
            fs::write(&source, case.source).expect("the source");

            let built = build(&source, optimize);
            if built.status.code() != Some(1) {
                failures.push(format!(
                    "{name}: `akk build` should exit 1, it exited {}",
                    built.status
                ));
            }
            let stderr = text(&built.stderr);
            if !stderr.contains("E177") {
                failures.push(format!("{name}: stderr should carry E177, was {stderr:?}"));
            }
            if !stderr.contains(case.mentions) {
                failures.push(format!(
                    "{name}: stderr should mention {:?}, was {stderr:?}",
                    case.mentions
                ));
            }
            let program = executable_for(&source);
            if program.exists() {
                failures.push(format!(
                    "{name}: a refused program wrote {}",
                    program.display()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} refusal check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// The collection runtime's `E049` (index out of range) and `E053` (missing
/// dict key) must read exactly like the interpreter's, including the source
/// line, in both build modes.
#[test]
fn collection_diagnostics_match_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let cases = [
        ("index_range", "xs မှာ [1, 2] ဖြစ်၏။\nxs[5] ကို ဖော်ပြပါ။\n"),
        ("index_negative", "xs မှာ [1, 2] ဖြစ်၏။\nxs[-1] ကို ဖော်ပြပါ။\n"),
        (
            "dict_missing",
            "d မှာ { \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\nd[\"z\"] ကို ဖော်ပြပါ။\n",
        ),
        (
            "order_collections",
            "a မှာ [1] ဖြစ်၏။\nb မှာ [2] ဖြစ်၏။\nprint(a < b);\n",
        ),
        ("order_mixed", "print(\"before\");\nprint([1] <= 2);\n"),
        (
            "order_kinds",
            "t မှာ (1, 2) ဖြစ်၏။\ns မှာ {1} ဖြစ်၏။\nprint(t > s);\n",
        ),
        ("store_range", "xs မှာ [1, 2] ဖြစ်၏။\nxs[5] က 9။\n"),
        ("store_negative", "xs မှာ [1, 2] ဖြစ်၏။\nxs[-1] က 9။\n"),
        ("set_store_range", "s မှာ {1, 2} ဖြစ်၏။\ns[5] က 9။\n"),
        // A string index past its clusters: the lowered cluster list makes the
        // runtime check the same bounds and report the same `E049` line.
        ("string_index_range", "print(\"မြန်မာ\"[4]);\n"),
    ];
    let mut failures = Vec::new();
    for (name, program) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name} ({label}): `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            if native.status.code() != reference.status.code() {
                failures.push(format!(
                    "{name} ({label}): exit {:?}, interpreter exited {:?}",
                    native.status.code(),
                    reference.status.code()
                ));
            }
            if program_output(text(&native.stdout)) != program_output(text(&reference.stdout)) {
                failures.push(format!(
                    "{name} ({label}): stdout {:?}, interpreter {:?}",
                    program_output(text(&native.stdout)),
                    program_output(text(&reference.stdout))
                ));
            }
            if text(&native.stderr) != text(&reference.stderr) {
                failures.push(format!(
                    "{name} ({label}): stderr {:?}, interpreter {:?}",
                    text(&native.stderr),
                    text(&reference.stderr)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} collection diagnostic check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// Nested collections: a list of lists, a deeper list, a tuple of tuples and
/// a dict of lists are indexed twice, printed whole, looped, compared and
/// replaced through their outer element. Each program runs on the interpreter
/// and on the built executable in both optimiser modes, and stdout, stderr and
/// the exit code must all agree.
#[test]
fn nested_collections_match_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let cases = [
        (
            "nested",
            "grid မှာ [[1, 2], [3, 4]] ဖြစ်၏။\n\
             print(grid[0][1]);\n\
             print(grid);\n\
             grid[0] က [9, 8]။\n\
             print(grid[0][0] + grid[1][1]);\n\
             deep မှာ [[[1, 2], [3]], [[4]]] ဖြစ်၏။\n\
             print(deep[0][1][0]);\n\
             print(deep[0][0][1 - 1]);\n\
             print(deep == [[[1, 2], [3]], [[4]]]);\n\
             pairs မှာ ((1, 2), (3, 4)) ဖြစ်၏။\n\
             print(pairs[1][0]);\n\
             d မှာ { \"a\" က [1, 2]။ \"b\" က [3]။ } ဖြစ်၏။\n\
             print(d[\"b\"][0]);\n\
             print(d[\"a\"] == [1, 2]);\n\
             k သည် d ထဲမှ တစ်ခုစီ\n\
                 print(d[k]);\n\
             ပြီး။\n\
             row သည် grid ထဲမှ တစ်ခုစီ\n\
                 cell သည် row ထဲမှ တစ်ခုစီ\n\
                     cell ကို ဖော်ပြပါ။\n\
                 ပြီး။\n\
             ပြီး။\n",
        ),
        // The second level reports the same `E049` line as the interpreter.
        (
            "nested_index_range",
            "grid မှာ [[1, 2]] ဖြစ်၏။\nprint(grid[0][5]);\n",
        ),
        // Ordering a list of lists is the interpreter's `E042` for `list`.
        (
            "nested_order",
            "grid မှာ [[1], [2]] ဖြစ်၏။\nprint(grid < [[3]]);\n",
        ),
        // An empty inner literal leaves the inner shape open; the second
        // element settles it, and reading the empty one is the same `E049`.
        (
            "nested_prefix_shape",
            "xs မှာ [[], [1]] ဖြစ်၏။\nprint(xs[1][0]);\nprint(xs);\nprint(xs[0][0]);\n",
        ),
        // A failed replacement leaves the binding as the interpreter has it:
        // the copy-on-write store only assigns after the bounds check.
        (
            "nested_store_range",
            "grid မှာ [[1]] ဖြစ်၏။\ngrid[0] က [2, 3]။\nprint(grid);\ngrid[4] က [5]။\n",
        ),
    ];
    let mut failures = Vec::new();
    for (name, program) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name} ({label}): `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            if native.status.code() != reference.status.code() {
                failures.push(format!(
                    "{name} ({label}): exit {:?}, interpreter exited {:?}",
                    native.status.code(),
                    reference.status.code()
                ));
            }
            if program_output(text(&native.stdout)) != program_output(text(&reference.stdout)) {
                failures.push(format!(
                    "{name} ({label}): stdout {:?}, interpreter {:?}",
                    program_output(text(&native.stdout)),
                    program_output(text(&reference.stdout))
                ));
            }
            if text(&native.stderr) != text(&reference.stderr) {
                failures.push(format!(
                    "{name} ({label}): stderr {:?}, interpreter {:?}",
                    text(&native.stderr),
                    text(&reference.stderr)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} nested collection check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// The heap starts with the 256 KiB chunk in the image and grows past it, so a
/// single literal bigger than that chunk is an ordinary program rather than the
/// `E177` limit it used to hit. The interpreter has no such chunk, so its
/// output is the expected one; the numbers pick a literal just past the first
/// chunk and one past the first grown chunk as well.
#[test]
fn a_large_collection_grows_the_heap_past_the_image() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    // A list descriptor is `16 + 16 * n` bytes: 16400 items are 262416, past
    // the 256 KiB image chunk, and 40000 are 640016, past the 512 KiB chunk
    // the heap asks for next.
    let mut failures = Vec::new();
    for count in [16_400usize, 40_000usize] {
        let items = vec!["0"; count].join(", ");
        let program = format!(
            "xs မှာ [{items}] ဖြစ်၏။\nprint(len(xs));\nprint(xs[{last}]);\n",
            last = count - 1
        );
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let name = format!("heap_grow_{count}");
            let dir = work_dir(&name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, &program).expect("the source");

            let reference = interpret(&source);
            if !reference.status.success() {
                failures.push(format!(
                    "{label}: the interpreter failed: {:?}",
                    text(&reference.stderr).trim()
                ));
                continue;
            }
            let want = text(&reference.stdout);

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{label}: `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            if native.status.code() != Some(0) {
                failures.push(format!(
                    "{label}: {count} items exited {:?}, expected 0 / {:?}",
                    native.status.code(),
                    text(&native.stderr).trim()
                ));
            }
            if text(&native.stdout) != want {
                failures.push(format!(
                    "{label}: {count} items printed {:?}, interpreter {:?}",
                    text(&native.stdout),
                    want
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} heap-growth check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `join` builds its text in a scratch block that doubles as it fills and is
/// handed back once the result string exists. Thousands of joins therefore
/// reuse a handful of blocks instead of growing the heap by a block each time;
/// a list that leaked back onto a free list, or a block reused while the
/// builder still read it, would show up as a different string. The interpreter
/// prints the same text, so it is the expected output.
#[test]
fn the_heap_reuses_freed_builder_blocks() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    // Every iteration builds a different text, so a reused block that kept a
    // stale byte or a block still in use shows up as the wrong line.
    let program = "for i in 6000 {\n\
    parts မှာ [str(i), \"yy\", \"zzz\", \"wwww\"] ဖြစ်၏။\n\
    s မှာ join(parts, \"-\") ဖြစ်၏။\n\
    if (i % 1500 == 0) {\n\
        print(s);\n\
    }\n\
}\n";
    let mut failures = Vec::new();
    for optimize in [true, false] {
        let label = if optimize { "opt" } else { "no-opt" };
        let dir = work_dir("heap_reuse", label);
        let source = dir.join("heap_reuse.akk");
        fs::write(&source, program).expect("the source");

        let reference = interpret(&source);
        if !reference.status.success() {
            failures.push(format!(
                "{label}: the interpreter failed: {:?}",
                text(&reference.stderr).trim()
            ));
            continue;
        }
        let want = text(&reference.stdout);

        let built = build(&source, optimize);
        if !built.status.success() {
            failures.push(format!(
                "{label}: `akk build` failed: {}",
                text(&built.stderr).trim()
            ));
            continue;
        }
        let native = execute(&executable_for(&source));
        if native.status.code() != Some(0) {
            failures.push(format!(
                "{label}: exited {:?}, expected 0 / {:?}",
                native.status.code(),
                text(&native.stderr).trim()
            ));
        }
        if text(&native.stdout) != want {
            failures.push(format!(
                "{label}: printed {:?}, interpreter {:?}",
                text(&native.stdout),
                want
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} heap-reuse check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// The interpreter's line clause removed: `E111 လိုင်း 2 တွင် ...` becomes
/// `E111 ...`. A compiled call carries no span, so a panic the runtime raises
/// has the interpreter's sentence without that clause -- the one documented
/// difference, which this is written out rather than ignored.
fn without_line_clause(stderr: &str) -> String {
    let mut out = String::new();
    for line in stderr.lines() {
        let stripped = line
            .split_once(" လိုင်း ")
            .and_then(|(code, tail)| tail.split_once(" တွင် ").map(|(_, rest)| (code, rest)))
            .map(|(code, rest)| format!("{code} {rest}"));
        out.push_str(&stripped.unwrap_or_else(|| line.to_string()));
        out.push('\n');
    }
    out
}

/// A run-time failure is a pending error, not an exit: `catch E111` takes a
/// negative square root and `catch E110` an empty `pop`, so the clause runs and
/// the program carries on, exactly as in the interpreter. An uncaught one is
/// still the interpreter's line on stderr and exit 1, byte for byte. The last
/// word of `pop`'s two answers is checked too: the raise path must not hand the
/// caller a stale element.
#[test]
fn runtime_errors_are_catchable() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    // `caught` cases must exit 0; the others are compared as they are, so an
    // uncaught panic keeps the interpreter's status and stderr.
    let cases = [
        (
            "catch_e111",
            "fn root(v) {\n    return sqrt(v);\n}\nစမ်းရန်\n    print(root(-4.0));\nE111 ကို ဖမ်းပါ။\n    print(\"caught\");\nပြီး။\nprint(\"after\");\n",
            true,
        ),
        (
            "catch_e110",
            "fn drop(xs) {\n    return pop(xs);\n}\nအကွက် မှာ slice([1, 2], 9) ဖြစ်၏။\nစမ်းရန်\n    print(drop(အကွက်) + 1);\nE110 ကို ဖမ်းပါ။\n    print(\"empty\");\nပြီး။\nprint(\"after\");\n",
            true,
        ),
        (
            "uncaught_e111",
            "fn root(v) {\n    return sqrt(v);\n}\nprint(root(-1.5));\n",
            false,
        ),
        (
            "uncaught_e110",
            "fn drop(xs) {\n    return pop(xs);\n}\nအကွက် မှာ slice([1, 2], 9) ဖြစ်၏။\nprint(drop(အကွက်));\n",
            false,
        ),
    ];
    let mut failures = Vec::new();
    for (name, program, caught) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            if caught && !reference.status.success() {
                failures.push(format!(
                    "{name} ({label}): the interpreter should catch it, got {:?}",
                    text(&reference.stderr).trim()
                ));
                continue;
            }
            let want_out = text(&reference.stdout);
            let want_err = text(&reference.stderr);
            let want_code = reference.status.code();

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name} ({label}): `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            if native.status.code() != want_code {
                failures.push(format!(
                    "{name} ({label}): exited {:?}, interpreter {:?}",
                    native.status.code(),
                    want_code
                ));
            }
            if text(&native.stdout) != want_out {
                failures.push(format!(
                    "{name} ({label}): stdout {:?}, interpreter {:?}",
                    text(&native.stdout),
                    want_out
                ));
            }
            let want_err = if caught {
                want_err.clone()
            } else {
                without_line_clause(&want_err)
            };
            if text(&native.stderr) != want_err {
                failures.push(format!(
                    "{name} ({label}): stderr {:?}, interpreter {:?}",
                    text(&native.stderr),
                    want_err
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} catchable-error check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// A set or dict literal with a run-time member or key used to be built by
/// appending one member at a time, and each append allocated a fresh copy of
/// the whole collection. Rebuilt in a loop, a small literal could therefore
/// exhaust the fixed arena even though the collection it makes is tiny. Both
/// now allocate their descriptor once and fill it in place, so the loops below
/// stay inside the 256 KiB arena and finish normally. The counts are chosen so
/// the old behaviour would have exhausted it: 3500 `{i, 0}` literals cost 96
/// bytes each that way (336000 > 262144), and 2000 `{k: i, "a": 1}` literals
/// cost 144 each (288000 > 262144).
#[test]
fn a_runtime_member_literal_allocates_once_per_evaluation() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let cases = [
        (
            "arena_set_literal",
            "for i in 3500 {\n    s မှာ {i, 0} ဖြစ်၏။\n    if (i == 3499) {\n        print(len(s));\n        print(s);\n    }\n}\n",
            "2\n{3499, 0}\n",
        ),
        (
            "arena_dict_literal",
            "k သည် \"k\" ဖြစ်၏။\nfor i in 2000 {\n    d မှာ { k သည် i ဖြစ်၏။ \"a\" သည် 1 ဖြစ်၏။ } ဖြစ်၏။\n    if (i == 1999) {\n        print(len(d));\n        print(d);\n    }\n}\n",
            "2\n{\"k\": 1999, \"a\": 1}\n",
        ),
    ];
    let mut failures = Vec::new();
    for (name, program, want) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let reference_stdout = program_output(text(&reference.stdout));
            if !reference.status.success() || reference_stdout != want {
                failures.push(format!(
                    "{name} ({label}): the interpreter should print {want:?} and exit 0, got {:?} / {:?}",
                    reference.status.code(),
                    text(&reference.stderr).trim()
                ));
                continue;
            }

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name} ({label}): `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            let native_stdout = program_output(text(&native.stdout));
            if native.status.code() != Some(0) || !text(&native.stderr).is_empty() {
                failures.push(format!(
                    "{name} ({label}): the literal exhausted the arena (exit {:?}, stderr {:?})",
                    native.status.code(),
                    text(&native.stderr).trim()
                ));
            }
            if native_stdout != want {
                failures.push(format!(
                    "{name} ({label}): stdout was {native_stdout:?}, expected {want:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} runtime-literal allocation check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `null` is the first value whose kind is only its tag: it prints, it prints
/// as text, it is equal to a `null` and to nothing else (a float `0.0` keeps
/// the same zero word, so the answer comes from the kinds), and it travels
/// through collections, parameters and results.
#[test]
fn a_null_value_prints_compares_and_travels() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let program = r#"fn keep(v) {
    return v;
}
print(null);
print(str(null));
print(null == null);
print(null != null);
x = null;
print(x == 1);
print(x == 0.0);
print([null, 1]);
print((null, "a"));
ys = [null, null];
print(ys[0] == null);
print(keep(null) == null);
"#;
    let want = "null
null
True
False
False
False
[null, 1]
(null, \"a\")
True
True
";
    let mut failures = Vec::new();
    for optimize in [true, false] {
        let label = if optimize { "opt" } else { "no-opt" };
        let dir = work_dir("null_value", label);
        let source = dir.join("null_value.akk");
        fs::write(&source, program).expect("the source");

        let reference = interpret(&source);
        let reference_stdout = program_output(text(&reference.stdout));
        if !reference.status.success() || reference_stdout != want {
            failures.push(format!(
                "the interpreter should print {want:?} and exit 0, got {:?} / {:?}",
                reference.status.code(),
                text(&reference.stderr).trim()
            ));
            continue;
        }

        let built = build(&source, optimize);
        if !built.status.success() {
            failures.push(format!(
                "({label}): `akk build` failed: {}",
                text(&built.stderr).trim()
            ));
            continue;
        }
        let native = execute(&executable_for(&source));
        let native_stdout = program_output(text(&native.stdout));
        if native.status.code() != Some(0) || !text(&native.stderr).is_empty() {
            failures.push(format!(
                "({label}): exit {:?}, stderr {:?}",
                native.status.code(),
                text(&native.stderr).trim()
            ));
        }
        if native_stdout != want {
            failures.push(format!(
                "({label}): stdout was {native_stdout:?}, expected {want:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} null check(s) failed:

{}",
        failures.len(),
        failures.join(
            "

"
        )
    );
}

/// The interpreter answers these with a run-time error (or, for a mixed
/// collection, a value the build would have to dispatch on); the compiled
/// backend refuses them by name instead of guessing. A refusal is `E177`.
#[test]
fn null_is_refused_where_the_language_has_no_meaning() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    // A `null` condition (8H) and dynamic-with-null comparisons (N1-2) are no
    // longer here: they compile and are checked at run time. What remains
    // refused is a dynamic element handed to `min`/`max` (N1-1 boundary).
    let cases: [(&str, &str, &str); 0] = [];
    let _ = cases;
    let mut failures = Vec::new();
    for (name, program, reason) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let built = build(&source, optimize);
            let stderr = text(&built.stderr);
            if built.status.success() {
                failures.push(format!("{name} ({label}): the build should be refused"));
                continue;
            }
            if !stderr.contains("E177") || !stderr.contains(reason) {
                failures.push(format!(
                    "{name} ({label}): refused with {:?}, expected `{reason}`",
                    stderr.trim()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} null refusal(s) failed:

{}",
        failures.len(),
        failures.join(
            "

"
        )
    );
}

/// `null` with an operator is the value model's sentence at run time, written
/// with the line: the build compiles it, and the program exits 1 with that
/// text on stderr. `len(null)` is the no-line `E110`.
#[test]
fn null_operators_fail_at_run_time() {
    if !cfg!(target_arch = "x86_64") {
        return;
    }
    let cases = [
        (
            "null_add",
            "x = null;\nprint(x + 1);\n",
            "E040 လိုင်း 2 တွင် null နှင့် ကိန်းပြည့် ကို ပေါင်း၍မရပါ။",
        ),
        (
            "null_order",
            "x = null;\nprint(x < 1);\n",
            "E042 လိုင်း 2 တွင် null နှင့် ကိန်းပြည့် ကို \"<\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
        ),
        (
            "null_len",
            "x = null;\nprint(len(x));\n",
            "E110 len() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_condition",
            "x = null;\nif (x) {\n    print(1);\n}\n",
            "E043 လိုင်း 2 တွင် null တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။",
        ),
        (
            "null_abs",
            "x = null;\nprint(abs(x));\n",
            "E110 abs() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_round",
            "x = null;\nprint(round(x));\n",
            "E110 round() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_sqrt",
            "x = null;\nprint(sqrt(x));\n",
            "E110 sqrt() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_sum",
            "x = null;\nprint(sum(x));\n",
            "E110 sum() ကိန်းများ ပါသော စုစည်းမှု လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_min",
            "x = null;\nprint(min(x, 1));\n",
            "E110 min() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_max",
            "x = null;\nprint(max(1, x));\n",
            "E110 max() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်",
        ),
        (
            "null_dyn_order",
            "ys = [null, 1];\nprint(ys[0] < 1);\n",
            "E042 လိုင်း 2 တွင် null နှင့် ကိန်းပြည့် ကို \"<\" ဖြင့် နှိုင်းယှဉ်၍မရပါ။",
        ),
    ];
    let mut failures = Vec::new();
    for (name, program, want) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{name} ({label}): `akk build` failed: {}",
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            let stderr = text(&native.stderr);
            if native.status.code() != Some(1) {
                failures.push(format!(
                    "{name} ({label}): exit {:?}, expected 1",
                    native.status.code()
                ));
            }
            if !stderr.contains(want) {
                failures.push(format!(
                    "{name} ({label}): stderr was {stderr:?}, expected `{want}`"
                ));
            }
            if !program_output(text(&native.stdout)).is_empty() {
                failures.push(format!(
                    "{name} ({label}): stdout was {:?}, expected none",
                    text(&native.stdout)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} null run-time check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// The `ကျပန်း` library compiles: its functions are pure computation, so a
/// built program draws from its own generator. Every case here is one the
/// interpreter's answer is fixed for -- a range of one, a collection of one,
/// and a float whose only printed fact is that it lies in its range -- so
/// stdout, stderr and the exit status can be compared byte for byte.
#[test]
fn the_random_library_matches_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let cases = [
        (
            "random_library",
            "ကျပန်း ကို သုံးပါ။\n\nprint(ကျပန်း.ကိန်း(3, 4));\nwords မှာ [\"မြန်မာ\"] ဖြစ်၏။\nw အတွက် ကျပန်း ၏ တန်ဖိုး(words) ကို လုပ်ပါ။\nprint(w);\nprint(ကျပန်း.တန်ဖိုး(\"မြ\"));\n",
            0,
        ),
        (
            "random_range_error",
            "ကျပန်း ကို သုံးပါ။\n\nprint(\"before\");\nကျပန်း ၏ ကိန်း(5, 5) ကို လုပ်ပါ။\nprint(\"after\");\n",
            1,
        ),
        (
            "random_catch",
            "ကျပန်း ကို သုံးပါ။\n\nစမ်းရန်\n    ကျပန်း ၏ ကိန်း(7, 7) ကို လုပ်ပါ။\nE064 ကို ဖမ်းပါ။\n    print(\"E064 caught\");\nပြီး။\nprint(\"after\");\n",
            0,
        ),
        // `ဒဿမ`: the drawn double is compared, never printed, so the
        // interpreter and the built program write the same lines.
        (
            "random_float_range",
            r#"ကျပန်း ကို သုံးပါ။

x အတွက် ကျပန်း ၏ ဒဿမ(2.0, 3.0) ကို လုပ်ပါ။
အကယ်၍ (x >= 2.0) ဖြစ်လျှင်
    "ge" ကို ဖော်ပြပါ။
ပြီး။
အကယ်၍ (x < 3.0) ဖြစ်လျှင်
    "lt" ကို ဖော်ပြပါ။
ပြီး။
y သည် ကျပန်း.ဒဿမ(1, 2) ဖြစ်၏။
အကယ်၍ (y >= 1.0) ဖြစ်လျှင်
    "int-ge" ကို ဖော်ပြပါ။
ပြီး။
အကယ်၍ (y < 2.0) ဖြစ်လျှင်
    "int-lt" ကို ဖော်ပြပါ။
ပြီး။
"#,
            0,
        ),
        // An empty range is `E065`, the interpreter's own sentence, both
        // ends rendered the way `print` renders a float.
        (
            "random_float_range_error",
            r#"ကျပန်း ကို သုံးပါ။

print("before");
ကျပန်း ၏ ဒဿမ(2.5, 2.5) ကို လုပ်ပါ။
print("after");
"#,
            1,
        ),
        (
            "random_float_catch",
            r#"ကျပန်း ကို သုံးပါ။

စမ်းရန်
    ကျပန်း ၏ ဒဿမ(7, 7) ကို လုပ်ပါ။
E065 ကို ဖမ်းပါ။
    print("E065 caught");
ပြီး။
print("after");
"#,
            0,
        ),
    ];
    let mut failures = Vec::new();
    for (name, program, want_exit) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let case = format!("{name} ({label})");
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let reference_stdout = program_output(text(&reference.stdout));
            let reference_stderr = text(&reference.stderr);

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{case}: `akk build` failed with {}\n    stderr: {}",
                    built.status,
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            let native_stdout = text(&native.stdout);
            let native_stderr = text(&native.stderr);
            if native_stdout != reference_stdout {
                failures.push(format!(
                    "{case}: stdout was {native_stdout:?}, the interpreter wrote {reference_stdout:?}"
                ));
            }
            if native_stderr != reference_stderr {
                failures.push(format!(
                    "{case}: stderr was {native_stderr:?}, the interpreter wrote {reference_stderr:?}"
                ));
            }
            let exit = native.status.code().unwrap_or(-1);
            if exit != want_exit {
                failures.push(format!("{case}: exit was {exit}, expected {want_exit}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} random-library check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `len` of a text that is not a known constant has to count clusters, like
/// the interpreter: a text parameter, an element read out of a list, and a
/// cluster picked out of a text all answer the number of Myanmar syllables,
/// not the bytes of the string.
#[test]
fn the_length_of_a_text_value_matches_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let cases = [
        (
            "len_indexed_text",
            r#"ss မှာ "မြန်မာ" ဖြစ်၏။
c သည် ss[1] ဖြစ်၏။
c ကို ဖော်ပြပါ။
len(c) ကို ဖော်ပြပါ။
xs မှာ ["မြန်မာ", "ဗမာ"] ဖြစ်၏။
y သည် xs[1] ဖြစ်၏။
y ကို ဖော်ပြပါ။
print(len(y));
print(len(xs[1]));
print(len(ss));
"#,
        ),
        (
            "len_text_parameter",
            r#"fn size(t) {
    return len(t);
}
print(size("မြန်မာ"));
s မှာ "ဗမာ" ဖြစ်၏။
print(size(s));
print(len(s));
"#,
        ),
        (
            "len_nested_collection",
            r#"rows မှာ [[1, 2, 3], [4, 5]] ဖြစ်၏။
print(len(rows[1]));
d မှာ { "a" သည် [1, 2] ဖြစ်၏။ "b" သည် [3] ဖြစ်၏။ } ဖြစ်၏။
print(len(d["a"]));
"#,
        ),
    ];
    let mut failures = Vec::new();
    for (name, program) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let case = format!("{name} ({label})");
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let reference_stdout = program_output(text(&reference.stdout));
            let reference_stderr = text(&reference.stderr);
            let reference_exit = reference.status.code().unwrap_or(-1);

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{case}: `akk build` failed with {}\n    stderr: {}",
                    built.status,
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            let native_stdout = text(&native.stdout);
            let native_stderr = text(&native.stderr);
            if native_stdout != reference_stdout {
                failures.push(format!(
                    "{case}: stdout was {native_stdout:?}, the interpreter wrote {reference_stdout:?}"
                ));
            }
            if native_stderr != reference_stderr {
                failures.push(format!(
                    "{case}: stderr was {native_stderr:?}, the interpreter wrote {reference_stderr:?}"
                ));
            }
            let exit = native.status.code().unwrap_or(-1);
            if exit != reference_exit {
                failures.push(format!(
                    "{case}: exit was {exit}, the interpreter exited {reference_exit}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} length check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `အချိန်` and `ဂျေဆန်` in the native backend, against the interpreter: the
/// clock's seconds, `စောင့်` and its `E061` sentence (raised and caught), JSON
/// texts written back out, members read with `ရယူ`, and texts parsed where
/// the program is built.
#[test]
fn the_time_and_json_libraries_match_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let cases = [
        // The clock is compared, never printed, so both ends write the same
        // lines; `စောင့်(0)` has to answer at once.
        (
            "time_clock",
            r#"အချိန် ကို သုံးပါ။

t အတွက် အချိန် ၏ ယခု() ကို လုပ်ပါ။
အကယ်၍ (t > 1600000000) ဖြစ်လျှင်
    "after 2020" ကို ဖော်ပြပါ။
ပြီး။
u အတွက် အချိန် ၏ ယခု() ကို လုပ်ပါ။
အကယ်၍ (u >= t) ဖြစ်လျှင်
    "monotonic" ကို ဖော်ပြပါ။
ပြီး။
print("sleep");
အချိန် ၏ စောင့်(0) ကို လုပ်ပါ။
print("woke");
"#,
        ),
        // A negative wait is `E061`, the interpreter's own sentence: the
        // number is written the way its `format!` writes one, without the
        // `.0` the print form keeps.
        (
            "time_wait_error",
            r#"အချိန် ကို သုံးပါ။

print("before");
အချိန် ၏ စောင့်(-1) ကို လုပ်ပါ။
print("after");
"#,
        ),
        (
            "time_wait_catch",
            r#"အချိန် ကို သုံးပါ။

စမ်းရန်
    အချိန် ၏ စောင့်(-2.5) ကို လုပ်ပါ။
E061 ကို ဖမ်းပါ။
    print("E061 caught");
ပြီး။
print("after");
"#,
        ),
        // A parsed tree: the interpreter's own equal shape, printed as a
        // value, written back compact and pretty, and counted.
        (
            "json_tree",
            r#"ဂျေဆန် ကို သုံးပါ။

a အတွက် ဂျေဆန် ၏ ဖတ်("[1, 2.5, \"မြန်မာ\", true, null, \{\"k\": [3]\}]") ကို လုပ်ပါ။
print(a);
print(ဂျေဆန်.ရေးပါ(a));
print(ဂျေဆန်.လှပစွာ(a));
print(len(a));
e အတွက် ဂျေဆန် ၏ ဖတ်("[]") ကို လုပ်ပါ။
print(ဂျေဆန်.လှပစွာ(e));
print(len(e));
o အတွက် ဂျေဆန် ၏ ဖတ်("\{\}") ကို လုပ်ပါ။
print(ဂျေဆန်.ရေးပါ(o));
print(len(o));
"#,
        ),
        // `ရယူ`: a member of a dict built in the program, the default when
        // the member is missing, the default for a thing that is not a dict,
        // and a parsed dict whose members differ in kind (the answer is the
        // pair the dict holds, so printing and writing it both work).
        (
            "json_get",
            r#"ဂျေဆန် ကို သုံးပါ။

d မှာ { "x" သည် 1 ဖြစ်၏။ "y" သည် 2 ဖြစ်၏။ } ဖြစ်၏။
v အတွက် ဂျေဆန် ၏ ရယူ(d, "y", 0) ကို လုပ်ပါ။
v ကို ဖော်ပြပါ။
z အတွက် ဂျေဆန် ၏ ရယူ(d, "z", 9) ကို လုပ်ပါ။
z ကို ဖော်ပြပါ။
w အတွက် ဂျေဆန် ၏ ရယူ([1, 2], "q", "none") ကို လုပ်ပါ။
w ကို ဖော်ပြပါ။
j အတွက် ဂျေဆန် ၏ ဖတ်("\{\"name\": \"မြန်မာ\", \"age\": 3\}") ကို လုပ်ပါ။
n အတွက် ဂျေဆန် ၏ ရယူ(j, "name", "မရှိ") ကို လုပ်ပါ။
n ကို ဖော်ပြပါ။
print(ဂျေဆန်.ရေးပါ(n));
m အတွက် ဂျေဆန် ၏ ရယူ(j, "city", "မရှိ") ကို လုပ်ပါ။
m ကို ဖော်ပြပါ။
o အတွက် ဂျေဆန် ၏ ဖတ်("\{\}") ကို လုပ်ပါ။
x အတွက် ဂျေဆန် ၏ ရယူ(o, "x", 5) ကို လုပ်ပါ။
x ကို ဖော်ပြပါ။
e2 မှာ {} ဖြစ်၏။
y2 အတွက် ဂျေဆန် ၏ ရယူ(e2, "k", "none") ကို လုပ်ပါ။
y2 ကို ဖော်ပြပါ။
"#,
        ),
        // Text a parsed tree holds is escaped on the way back out, and a
        // control character becomes the `\u00XX` form.
        (
            "json_escape",
            r#"ဂျေဆန် ကို သုံးပါ။

s မှာ "မြန်မာ \"ok\"" ဖြစ်၏။
print(ဂျေဆန်.ရေးပါ(s));
l မှာ ["a", "b"] ဖြစ်၏။
print(ဂျေဆန်.ရေးပါ(l));
c အတွက် ဂျေဆန် ၏ ဖတ်("\"\\u0001\"") ကို လုပ်ပါ။
print(ဂျေဆန်.ရေးပါ(c));
print(len(c));
"#,
        ),
        // A JSON text that is one value instead of a collection.
        (
            "json_scalar",
            r#"ဂျေဆန် ကို သုံးပါ။

q အတွက် ဂျေဆန် ၏ ဖတ်("123") ကို လုပ်ပါ။
q ကို ဖော်ပြပါ။
print(ဂျေဆန်.ရေးပါ(q));
b အတွက် ဂျေဆန် ၏ ဖတ်("true") ကို လုပ်ပါ။
b ကို ဖော်ပြပါ။
print(ဂျေဆန်.ရေးပါ(b));
f အတွက် ဂျေဆန် ၏ ဖတ်("-2.5") ကို လုပ်ပါ။
f ကို ဖော်ပြပါ။
            print(ဂျေဆန်.ရေးပါ(f));
"#,
        ),
        // JSON has no NaN or infinity, so the interpreter writes `null` for
        // one; the same text has to come out of the built program.
        (
            "json_special_float",
            r#"ဂျေဆန် ကို သုံးပါ။

f မှာ 170141183460469231731687303715884105728.0 ဖြစ်၏။
f မှာ f * f ဖြစ်၏။
f မှာ f * f ဖြစ်၏။
f မှာ f * f ဖြစ်၏။
f မှာ f * f ဖြစ်၏။
print(f);
print(ဂျေဆန်.ရေးပါ(f));
"#,
        ),
    ];
    let mut failures = Vec::new();
    for (name, program) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let case = format!("{name} ({label})");
            let dir = work_dir(name, label);
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            let reference = interpret(&source);
            let reference_stdout = program_output(text(&reference.stdout));
            let reference_stderr = text(&reference.stderr);
            let reference_exit = reference.status.code().unwrap_or(-1);

            let built = build(&source, optimize);
            if !built.status.success() {
                failures.push(format!(
                    "{case}: `akk build` failed with {}\n    stderr: {}",
                    built.status,
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = execute(&executable_for(&source));
            let native_stdout = text(&native.stdout);
            let native_stderr = text(&native.stderr);
            if native_stdout != reference_stdout {
                failures.push(format!(
                    "{case}: stdout was {native_stdout:?}, the interpreter wrote {reference_stdout:?}"
                ));
            }
            if native_stderr != reference_stderr {
                failures.push(format!(
                    "{case}: stderr was {native_stderr:?}, the interpreter wrote {reference_stderr:?}"
                ));
            }
            let exit = native.status.code().unwrap_or(-1);
            if exit != reference_exit {
                failures.push(format!(
                    "{case}: exit was {exit}, the interpreter exited {reference_exit}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} time or json check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `json.get` on a tree the reader builds at run time: the container's tag is
/// only known then, so the lookup reads it from the value itself. Both the
/// found and the missing answer have to leave the stack balanced -- a saved
/// default left behind crashed the program after it printed (exit 139).
#[test]
fn a_runtime_parsed_json_tree_is_read_at_run_time() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let dir = work_dir("json_runtime_get", "opt");
    let source = dir.join("json_runtime_get.akk");
    fs::copy(
        fixtures().join("json_runtime_get.akk"),
        &source,
    )
    .expect("the fixture");

    let built = build(&source, true);
    assert!(
        built.status.success(),
        "`akk build` failed: {}",
        text(&built.stderr)
    );
    let native = execute(&executable_for(&source));
    assert_eq!(
        native.status.code(),
        Some(0),
        "the program did not exit cleanly: {}",
        text(&native.stderr)
    );
    assert_eq!(
        text(&native.stdout),
        expected(&[
            "Aung",
            "30",
            "True",
            "မရှိ",
            "{\"name\":\"Aung\",\"age\":30,\"ok\":true}",
            "{\"name\":\"Aung\",\"age\":30,\"ok\":true}",
        ])
    );
}

/// `ဂျေဆန် ၏ ဖတ်` reads text that is only known when the program runs with the
/// backend's own reader, and the built program prints the parsed value. A
/// constant text that is malformed is `E132` at build time, with the reason
/// and the offset the library's sentence names.
#[test]
fn json_parse_of_runtime_text_is_read_and_refused() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let dir = work_dir("json_runtime_parse", "no-opt");
    let source = dir.join("json_runtime_parse.akk");
    fs::write(
        &source,
        r#"ဂျေဆန် ကို သုံးပါ။

s မှာ "\"မြန်မာ\"" ဖြစ်၏။
d အတွက် ဂျေဆန် ၏ ဖတ်(s) ကို လုပ်ပါ။
print(d);
"#,
    )
    .expect("the source");

    let built = build(&source, false);
    assert!(
        built.status.success(),
        "the build should read run-time text: {}",
        text(&built.stderr)
    );
    let compiled = execute(&executable_for(&source));
    assert!(
        compiled.status.success(),
        "the built program should read run-time text: {}",
        text(&compiled.stderr)
    );
    assert_eq!(
        program_output(text(&compiled.stdout)),
        "မြန်မာ
",
        "the built program should print the parsed value"
    );

    let broken = dir.join("json_broken_text.akk");
    fs::write(
        &broken,
        r#"ဂျေဆန် ကို သုံးပါ။

d အတွက် ဂျေဆန် ၏ ဖတ်("[1, 2,") ကို လုပ်ပါ။
print(d);
"#,
    )
    .expect("the source");

    let built = build(&broken, false);
    let stderr = text(&built.stderr);
    assert!(
        !built.status.success(),
        "the build should refuse a broken text"
    );
    assert!(stderr.contains("E132"), "stderr was {stderr}");
    assert!(
        stderr.contains("the text ended where a value was expected"),
        "stderr was {stderr}"
    );
    assert!(stderr.contains("အက္ခရာအမှတ် 6"), "stderr was {stderr}");
}

/// The `file` library against the disk: the text read back, the lines, the
/// folder listing, a Myanmar file name, and the interpreter's own sentences
/// when a file is missing or is not UTF-8. Each case runs in its own folder,
/// so the two engines see the same files and neither run's leftovers reach
/// the other.
#[test]
fn the_file_library_matches_the_interpreter() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let cases = [
        (
            "file_round_trip",
            r#"ဖိုင် ကို သုံးပါ။

ဖိုင် ၏ ရေး("notes.txt", "line one\nline two\n") ကို လုပ်ပါ။
print(ဖိုင်.ရှိ("notes.txt"));
print(ဖိုင်.အရွယ်("notes.txt"));
print(ဖိုင်.ဖတ်("notes.txt"));
print(ဖိုင်.လိုင်းများ("notes.txt"));
ဖိုင် ၏ ထပ်("notes.txt", "three") ကို လုပ်ပါ။
print(ဖိုင်.ဖတ်("notes.txt"));
ဖိုင် ၏ ရေး("number.txt", 42) ကို လုပ်ပါ။
print(ဖိုင်.ဖတ်("number.txt"));
ဖိုင် ၏ ရေး("flag.txt", true) ကို လုပ်ပါ။
print(ဖိုင်.ဖတ်("flag.txt"));
ဖိုင် ၏ ဖျက်("notes.txt") ကို လုပ်ပါ။
print(ဖိုင်.ရှိ("notes.txt"));
"#,
        ),
        (
            "file_myanmar_name",
            r#"ဖိုင် ကို သုံးပါ။

ဖိုင် ၏ ရေး("မြန်မာ.txt", "မင်္ဂလာပါ\nဒုတိယ") ကို လုပ်ပါ။
print(ဖိုင်.ဖတ်("မြန်မာ.txt"));
print(ဖိုင်.အရွယ်("မြန်မာ.txt"));
print(ဖိုင်.လိုင်းများ("မြန်မာ.txt"));
ဖိုင် ၏ ဖျက်("မြန်မာ.txt") ကို လုပ်ပါ။
print(ဖိုင်.ရှိ("မြန်မာ.txt"));
"#,
        ),
        (
            "file_list",
            r#"ဖိုင် ကို သုံးပါ။

print(ဖိုင်.စာရင်း("folder"));
"#,
        ),
        (
            "file_missing",
            r#"ဖိုင် ကို သုံးပါ။

print("before");
print(ဖိုင်.ဖတ်("မရှိသော.txt"));
print("after");
"#,
        ),
        (
            "file_delete_missing",
            r#"ဖိုင် ကို သုံးပါ။

ဖိုင် ၏ ဖျက်("မရှိသော.txt") ကို လုပ်ပါ။
"#,
        ),
        (
            "file_invalid_utf8",
            r#"ဖိုင် ကို သုံးပါ။

print(ဖိုင်.ဖတ်("bad.bin"));
"#,
        ),
    ];
    let mut failures = Vec::new();
    for (name, program) in cases {
        for optimize in [true, false] {
            let label = if optimize { "opt" } else { "no-opt" };
            let case = format!("{name} ({label})");
            let dir = work_dir(name, label);
            match name {
                "file_list" => {
                    let folder = dir.join("folder");
                    fs::create_dir_all(&folder).expect("the folder");
                    fs::write(folder.join("b.txt"), "b\n").expect("b.txt");
                    fs::write(folder.join("a.txt"), "a\n").expect("a.txt");
                }
                "file_invalid_utf8" => {
                    fs::write(dir.join("bad.bin"), [0xFFu8, 0xFE, b'b']).expect("bad bytes");
                }
                _ => {}
            }
            let source = dir.join(format!("{name}.akk"));
            fs::write(&source, program).expect("the source");

            // Both ends run inside the case folder, so the relative paths the
            // program names reach the files this test prepared.
            let reference = run(&mut Command::new(akk()).arg(&source).current_dir(&dir));
            let reference_stdout = program_output(text(&reference.stdout));
            let reference_stderr = text(&reference.stderr);
            let reference_exit = reference.status.code().unwrap_or(-1);

            let mut command = Command::new(akk());
            command.arg("build").arg(&source).current_dir(&dir);
            if !optimize {
                command.arg("--no-opt");
            }
            let built = run(&mut command);
            if !built.status.success() {
                failures.push(format!(
                    "{case}: `akk build` failed with {}\n    stderr: {}",
                    built.status,
                    text(&built.stderr).trim()
                ));
                continue;
            }
            let native = run(&mut Command::new(executable_for(&source)).current_dir(&dir));
            let native_stdout = text(&native.stdout);
            let native_stderr = text(&native.stderr);
            if native_stdout != reference_stdout {
                failures.push(format!(
                    "{case}: stdout was {native_stdout:?}, the interpreter wrote {reference_stdout:?}"
                ));
            }
            if native_stderr != reference_stderr {
                failures.push(format!(
                    "{case}: stderr was {native_stderr:?}, the interpreter wrote {reference_stderr:?}"
                ));
            }
            let exit = native.status.code().unwrap_or(-1);
            if exit != reference_exit {
                failures.push(format!(
                    "{case}: exit was {exit}, the interpreter exited {reference_exit}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} file check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// `App` in a compiled program, step 6: a window program builds, and a
/// button whose callback no function defines is refused at the build. The
/// window such a program opens, and the click its callback answers, are
/// checked by `tests/app/appcheck.py`, which needs a desktop session and
/// posts the system's own messages (`PostMessageW`) instead of a mouse.
#[test]
fn the_app_library_builds_a_window_program() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    if !cfg!(target_os = "windows") {
        eprintln!("skipping: the `App` window is `user32`'s, so Windows only");
        return;
    }
    let mut failures = Vec::new();
    // The probe `tests/app/appcheck.py` builds and clicks has to build
    // here too, so a broken window program never reaches the click.
    {
        let name = "app_window_ok";
        let dir = work_dir(name, "build");
        let source = dir.join("probe_app.akk");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join("probe_app.akk"),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a window program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // Two windows in one program (step 8J-2): each `App.screen` has its own
    // handle, so the second window builds too.
    {
        let name = "app_windows_ok";
        let dir = work_dir(name, "build");
        let source = dir.join("probe_windows.akk");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join("probe_windows.akk"),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a two-window program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // The dialogs (step 8K-1): `App.message`, `App.ask` and `App.pick_file`
    // build like the rest of the library.
    {
        let name = "app_dialogs_ok";
        let dir = work_dir(name, "build");
        let source = dir.join("probe_dialogs.akk");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join("probe_dialogs.akk"),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a dialog program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // The list widgets (step 8K-2): `App.choice`, `App.listbox`, `App.items`
    // and `App.set_items` build like the rest of the library.
    {
        let name = "app_lists_ok";
        let dir = work_dir(name, "build");
        let source = dir.join("probe_lists.akk");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join("probe_lists.akk"),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a list-widget program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // The table widget (step 8K-3): `App.table`, `App.cell` and
    // `App.set_cell` build like the rest of the library.
    {
        let name = "app_table_ok";
        let dir = work_dir(name, "build");
        let source = dir.join("probe_table.akk");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join("probe_table.akk"),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name}: `akk build` refused a table program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name}: the build wrote no executable"));
        }
    }
    // The image and canvas widgets (step 8K-4): `App.image`, `App.canvas` and
    // the drawing calls build like the rest of the library.
    for probe in [
        "probe_canvas.akk",
        "probe_canvas_clear.akk",
        "probe_image.akk",
        "probe_number.akk",
        "probe_style.akk",
        "probe_events.akk",
    ] {
        let name = "app_graphics_ok";
        let dir = work_dir(name, "build");
        let source = dir.join(probe);
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("app")
                .join(probe),
            &source,
        )
        .expect("the probe");
        let built = build(&source, true);
        if !built.status.success() {
            failures.push(format!(
                "{name} ({probe}): `akk build` refused a graphics program: {}",
                text(&built.stderr)
            ));
        } else if !executable_for(&source).exists() {
            failures.push(format!("{name} ({probe}): the build wrote no executable"));
        }
    }
    // A button whose callback names no function is the documented refusal:
    // the callback is bound at build time, so the name has to exist by then.
    for name in ["app_callback_refused", "app_event_callback_refused"] {
        let dir = work_dir(name, "refuse");
        let source = dir.join(format!("{name}.akk"));
        fs::copy(fixtures().join(format!("{name}.akk")), &source).expect("the fixture");
        let built = build(&source, true);
        let stderr = text(&built.stderr);
        if built.status.success() {
            failures.push(format!("{name}: `akk build` succeeded, it should refuse"));
        } else {
            if !stderr.contains("E177") {
                failures.push(format!(
                    "{name}: the refusal should carry E177, got: {stderr}"
                ));
            }
            if !stderr.contains("on_missing") {
                failures.push(format!(
                    "{name}: the refusal should name the callback, got: {stderr}"
                ));
            }
            if executable_for(&source).exists() {
                failures.push(format!("{name}: a refused build wrote an executable"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} App check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

/// A script library next to the program (`Tools ကို သုံးပါ။`)
/// is compiled into the executable: the call through the library name becomes
/// a call to the function `Tools.akk` defined. Both build modes have to print
/// what the interpreter prints, so a run and a build agree on the library.
#[test]
fn a_script_library_is_compiled_into_the_executable() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipping: the native backend writes x86_64 only");
        return;
    }
    let expected_stdout = "မင်္ဂလာပါ Aung\n5\n";
    let mut failures = Vec::new();
    for optimize in [true, false] {
        let label = if optimize { "opt" } else { "no-opt" };
        let dir = work_dir("script_library", label);
        let source = dir.join("script_library.akk");
        fs::copy(
            fixtures().join("script_library.akk"),
            &source,
        )
        .expect("the fixture");
        fs::copy(fixtures().join("Tools.akk"), dir.join("Tools.akk")).expect("the library");

        // The reference is `akk <path>`, which now compiles the library in
        // too; its output is the language's own answer.
        let reference = interpret(&source);
        if !reference.status.success() {
            failures.push(format!(
                "script_library ({label}): the interpreter failed with {}\n    stderr: {}",
                reference.status,
                text(&reference.stderr).trim()
            ));
            continue;
        }
        if program_output(text(&reference.stdout)) != expected_stdout {
            failures.push(format!(
                "script_library ({label}): the interpreter wrote {:?}, expected {:?}",
                program_output(text(&reference.stdout)),
                expected_stdout
            ));
        }

        let built = build(&source, optimize);
        if !built.status.success() {
            failures.push(format!(
                "script_library ({label}): `akk build` failed with {}\n    stderr: {}",
                built.status,
                text(&built.stderr).trim()
            ));
            continue;
        }
        let native = execute(&executable_for(&source));
        let native_stdout = program_output(text(&native.stdout));
        if native_stdout != expected_stdout {
            failures.push(format!(
                "script_library ({label}): stdout was {native_stdout:?}, expected {expected_stdout:?}"
            ));
        }
        if native.status.code() != Some(0) {
            failures.push(format!(
                "script_library ({label}): exit was {:?}, expected 0",
                native.status.code()
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} script-library check(s) failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}
