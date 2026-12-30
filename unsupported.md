# Native backend (x86-64) unsupported items

Anything outside the supported slice is refused at build time with `E177`.
Supported constructs are listed in the `E177` refusal message itself.

## Not supported yet

1. Classes/objects in some paths (only the supported object subset).
2. `serve` / listening servers on some targets.
   - Basic serve works on Windows/Linux; broader cases remain.
3. HTTPS on Linux (TLS refused; only Windows WinHTTP is supported).
4. macOS x86-64 execution is not verified locally yet. A Mach-O writer exists and `.github/workflows/macos.yml` runs the tests on `macos-15-intel`. macOS arm64 has no backend.
5. aarch64 (skeleton only).
6. Some Unicode text operations.
   - e.g. a few case mappings still need tables.
7. Dynamic collections with mixed kinds in some operations (refused by name).
   - A dict literal whose key is not text compiles and raises `E185` at run time with the literal's line; the dict is not built. Non-text dict keys are still open: a dict index read or write with a non-text key compiles and raises `E053` (read) or `E185` (write) at run time, and a run-time key is handled by its tag.
   - `json.get` with a key that is not text compiles; a settled non-text key answers the default, and a run-time key is looked up only when its tag is text.
   - Destructuring with run-time element kinds or a run-time collection kind is now supported.
   - A literal whose items settle to different kinds on a later analysis round widens to a mixed shape instead of being refused.
   - An index write into a value whose collection kind is only known at run time dispatches on the stored tag (list, tuple, set, dict), with `E139` for text and `E051` for other kinds.
   - A `for` loop over a value whose kind is only known at run time dispatches on the stored tag (list, tuple, set, dict, text, int, float); other kinds raise `E045` with the loop line.
   - `reverse` over a value whose kind is only known at run time dispatches on the stored tag (list, tuple, text); other kinds raise `E110` with the kind name.
   - `slice` over a value whose kind is only known at run time dispatches on the stored tag (text, list, tuple, set, dict); other kinds raise `E110` with the kind name.
   - `remove` over a value whose kind is only known at run time dispatches on the stored tag (list); other kinds raise `E110` with the kind name.
   - `insert` over a value whose kind is only known at run time dispatches on the stored tag (list); other kinds raise `E110` with the kind name.
   - `sort` over a value whose kind is only known at run time dispatches on the stored tag (list); other kinds raise `E110` with the kind name.
   - `keys`, `values` and `entries` over a value whose kind is only known at run time dispatch on the stored tag (dict); other kinds raise `E110` with the kind name.
   - `sum` over a value whose collection kind is only known at run time dispatches on the stored tag (list, tuple, set); other kinds raise `E110` with the kind name.
   - `trim`, `upper` and `lower` over a value whose kind is only known at run time dispatch on the stored tag (text); other kinds raise `E110` with the kind name.
   - `abs`, `floor`, `ceil`, `round` and `sqrt` over a value whose kind is only known at run time dispatch on the stored tag (int or float); other kinds raise `E110` with the kind name.
   - `find` and `index_of` over values whose kinds are only known at run time check both tags (text); other kinds raise `E110`.
   - `input` with a prompt whose kind is only known at run time checks its tag (text); other kinds raise `E110` with the kind name.
8. HTTP handlers computed at run time (table must be known at build time).
9. Some App calls on Linux (only a small X11 subset: screen, title, label, button, set, close, run).
10. Runtime `https://` on Linux.

## Type names (entries empty for now)

- `bool`
- `dict`
- `float`
- `func`
- `int`
- `list`
- `null`
- `object`
- `set`
- `str`
- `tuple`
- `uint`

## Already addressed (remove from list as verified)

- More than 6 function parameters or call arguments: extra arguments beyond the first six are passed on the stack and read by the callee from `[rbp+16...]`; stack offsets use 32-bit displacements, so there is no fixed argument count limit.
- Runtime stack trace / debug info: initial version added. Use `--stacktrace` to print the function chain; default output unchanged.
- A call through a function value whose body yields nothing: runs the routine, then raises the interpreter's `E114` with the call line and routine name (caught like any other run-time error).
- Destructuring a value whose element kinds (mixed collection) or collection kind are only known at run time: names carry tagged values; a non-list/tuple raises `E154` with the line and kind name, and a wrong count raises `E155`.
- A heterogeneous list literal whose items only settle to different kinds on a later analysis round (for example a class call beside an int) now widens to a mixed element shape instead of being refused.
- An index write into a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag.
- A `for` loop over a value whose kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E045` for a kind that cannot be iterated.
- `reverse` over a value whose kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for other kinds.
- `slice` over a value whose kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for other kinds.
- A method call on an object whose class is only known at run time now compiles; the generated dispatcher tests the object's class and calls the matching class method.
- `push` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-lists.
- `pop` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-lists.
- `remove` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-lists.
- `insert` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-lists.
- `sort` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-lists.
- `keys`, `values` and `entries` on a value whose collection kind is only known at run time now compile; the runtime dispatches on the stored tag and raises `E110` for non-dicts.
- `sum` on a value whose collection kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-collections.
- `trim`, `upper` and `lower` on a value whose kind is only known at run time now compile; the runtime dispatches on the stored tag and raises `E110` for non-text.
- `abs`, `floor`, `ceil` and `round` on a value whose kind is only known at run time now compile; the runtime dispatches on the stored tag and raises `E110` for non-numbers.
- `sqrt` on a value whose kind is only known at run time now compiles; the runtime dispatches on the stored tag and raises `E110` for non-numbers.
- `find` and `index_of` on values whose kinds are only known at run time now compile; the runtime checks both tags and raises `E110` for non-text.
- `input` with a prompt whose kind is only known at run time now compiles; the runtime checks its tag and raises `E110` for non-text.
- Type tests for `object` (`အရာဝတ္ထု`) and `func` now compile in conditions, and `null` compares against a null value; the generated code uses the static kind or the dynamic tag.
- An object field read through the dot spelling (`p.x`) now compiles when the name is a variable; it reads the same field as `p ၏ x`. This also makes the `app_headless` fixture match its golden output.
- A method call on a receiver that is not a plain name (`xs[0].m()`, `make().m()`, `h.point.m()`) now compiles; the receiver is evaluated once and the class is selected at build time or at run time.
- A method call on a run-time receiver whose class lacks the method now raises `E031`, and one whose method takes another argument count raises `E033`; both are runtime errors with the call line and can be caught.
- A method that mutates `self` fields now compiles, and a field write through a run-time (dynamic) receiver raises `E083` for a non-object. Dynamic dispatch to a method that returns no value now compiles: the generated dispatcher returns `null` for void methods when another class's method returns a value.
- A class object (or any run-time value) used as a condition now compiles and raises the value model's `E043` at run time, with the kind name; a clause for `E043` catches it.
- A condition of any settled non-bool kind (int, float, text, list, tuple, set, dict, function) now compiles and raises the value model's `E043` at run time with the condition's line and the kind name; a clause for `E043` catches it.
- A call through a function value with too few or too many arguments now compiles and raises the value model's `E033` at run time with the call line, the routine name and both counts; a clause for `E033` catches it. The arguments are not evaluated.
- A class constructor or method called with the wrong argument count now compiles and raises the value model's `E033` at run time with the call line, the routine name and both counts; a clause for `E033` catches it. This covers a method through a known receiver, a method through the class name, and a constructor.
- `file.write`/`file.append` of any value now compiles: the value is spelled with the value model's display rules (collections, null, objects, function values and run-time values, not only text, numbers and true/false).
- `json.parse` of a non-text value now compiles and raises the value model's `E129` at run time with the call line and the function name; a clause for `E129` catches it. A value whose tag is only known at run time is checked by its tag first.
- `file.write`/`file.append` with a path that is not text now compiles and raises the value model's `E144` at run time with the call line, the function name and the path's display text; a clause for `E144` catches it. A value whose tag is only known at run time is checked by its tag first.
- A route registration with a path that is not text now compiles and raises the value model's `E130` at run time with the call line; a clause for `E130` catches it.
- `request.get`/`request.post` (and the HTTP get form) with a URL that is not text now compiles and raises the value model's `E079` at run time; a clause for `E079` catches it. A value whose tag is only known at run time is checked by its tag first.
- A dict literal whose key is not text now compiles and raises `E185` at run time with the literal's line and the key's kind name; a clause for `E185` catches it. A text-key dict still builds.
- A dict index read or write with a key that is not text now compiles: the read raises the value model's `E053` with the key's repr, the write raises `E185` with the key's kind name, and both are catchable with the statement's line; the dict stays unchanged. A run-time key is handled by its tag: text reads or stores normally, and non-text raises the same errors.
- `abs`, `floor`, `ceil`, `round` and `sqrt` with any settled non-number argument (a bool, text, collection or object) now compile and raise the value model's `E110` at run time with the call's line and the kind name, catchable by a clause for `E110` (`null` keeps its no-line form).
- A call to a user function with the wrong argument count now compiles and raises the value model's `E033` at run time with the call line, the routine name and both counts, catchable by a clause for `E033`; the arguments are evaluated first. Default parameters still fill a valid call.
- Comparing two settled values of different kinds (a string and a number, a bool and a number) now compiles: equality answers false (true for `!=`), and ordering raises the value model's `E042` at run time with the statement's line and both kind names, catchable by a clause for `E042`.
- `min`/`max` with a settled non-number candidate (a bool, text, collection or object) now compiles and raises the value model's `E110` at run time with the call's line and the candidate's kind name, catchable by a clause for `E110`; every argument is evaluated left to right first.
- A method without a `self` parameter now compiles through a dynamic receiver as well as a known one: the run-time dispatcher calls it by its class name with the call's own arguments, raises `E033` with the passed count for a wrong argument count, and raises `E031` for a class without the method.
- A store through a base and key that are only known at run time (a nested write, for example) now compiles: the base dispatches on its tag and the key is handled by its tag -- text stores into a dict, int and integral float become a sequence position, and another tag raises `E185` for a dict or `E048` for a sequence or set, each catchable with the base unchanged.
- A store of a value whose kind is only known at run time into a list, tuple, set or dict now compiles: the stored element keeps the value's own tag, and a settled element shape widens to mixed so later reads stay tagged.
- `push`/`append`, `pop`, `insert`, `remove` and `sort` whose first argument is not a variable now compile and raise the value model's `E110` at run time with the call's line; a clause for `E110` catches it. A list variable still works in place.
- `json.get` with a key that is not text now compiles: a settled non-text key answers the default (it can never match a text-keyed dict), and a run-time key is looked up only when its tag is text. A text key still reads the member.
- `sort` on a list with any element shape now compiles: an empty or one-element list sorts without error, and a list whose elements have no order (a bool, an object, a collection, null or a function) raises the value model's `E110` at run time with the call's line; a clause for `E110` catches it. Int, float and string lists keep the fast path.
- A `{အတု <field>}` placeholder inside a class method now compiles and reads the receiver's field, directly, after a field write and through a run-time receiver.
- Object equality now compares printed forms (`rt_obj_eq`), in direct comparisons, lists and `contains`; ordering an object compiles and raises the value model's `E042` at run time.
- Ordering a bool, or ordering a bool against another kind, now compiles and raises the value model's `E042` at run time with the statement's line and both kind names, catchable by a clause for `E042`.
- A method call on a receiver whose class is known at build time and lacks that method now compiles and raises the value model's `E031` at run time with the call line, catchable by a clause for `E031`.
- A `{အတု <field>}` placeholder outside a class constructor or method now compiles and raises the value model's `E060` at run time with the literal's line, catchable by a clause for `E060`. The fieldless `{အတု}` placeholder now raises the value model's `E058` (`E059` when the field name is empty) at run time with the literal's line, also catchable.
- A field write whose receiver has a settled non-object kind (for example an int passed as `self`) now compiles and raises the value model's `E083` at run time with the statement's line, catchable by a clause for `E083`.
- `len()` of an object, int, float, bool or function value now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110` (`null` keeps its no-line form).
- Indexing an object now compiles and raises the value model's `E051` at run time with the statement's line, catchable by a clause for `E051`.
- Iterating a settled non-iterable value (an object, bool, null or function value) now compiles and raises the value model's `E045` at run time with the loop's line, catchable by a clause for `E045`.
- Storing through an object index now compiles and raises the value model's `E051` at run time with the statement's line, catchable by a clause for `E051`.
- Arithmetic on an object now compiles and raises the value model's `E040` at run time with the statement's line, catchable by a clause for `E040`.
- Arithmetic on a settled non-number (a bool, a collection, a function, or a text beside anything but a text with `+`) now compiles and raises the value model's `E040` at run time with the operator's line and both kind names, catchable by a clause for `E040`.
- `abs()`, `sqrt()`, `floor()`, `ceil()` and `round()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `reverse()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `push()` and `append()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `slice()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `contains()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `join()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `pop()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `sort()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `insert()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `remove()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `enumerate()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `trim()`, `upper()` and `lower()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `keys()`, `values()` and `entries()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `sum()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `split()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `find()` and `index_of()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `starts_with()` and `ends_with()` of an object now compile and raise the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `replace()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `input()` of an object now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `len()` of a run-time value that holds an object now raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `join()` with an object separator now compiles and raises the value model's `E110` at run time with the call's line, catchable by a clause for `E110`.
- `!` of a settled non-bool now compiles and raises the value model's `E043` at run time with the operator's line and the kind name, catchable by a clause for `E043`. A value whose kind is only known at run time raises the same sentence from its tag.
- `-` of a settled non-number now compiles and raises the value model's `E040` at run time with the operator's line and the kind name, catchable by a clause for `E040`. A value whose kind is only known at run time is checked by its tag and raises the same sentence.
- A `ပစ်ပါ`/`throw` raise whose message is not text now compiles: the raised value is formatted with the value model's display form (`str` rules), including objects, lists and numbers.
- Indexing or storing through an index on a settled non-collection (an object, int, float, bool or null) now compiles and raises the value model's `E051` at run time with the statement's line, catchable by a clause for `E051`.
- A wrong index operand (an object, fractional float, bool, null, text, collection or dynamic non-int) in an index read or write, `slice`, `insert` or `remove` now compiles and raises the value model's `E048` at run time with the statement's line, catchable by a clause for `E048`. An integral float and a dynamic int index still work.
- Conversion builtins now compile with the value model's `convert_value` rules: `str`/`စာ`/`စာသား` (including collections' display form), `int`/`ကိန်းပြည့်`, `float`/`ဒဿမ`/`ဒဿမကိန်း`, `bool`/`ဘူလ်`/`ဘူးလ်` (and `ဘူ`), and `ကိန်း`/`digits`, over static and dynamic values; a failed conversion raises the canonical `E055` sentence with the call's line and is catchable. Float text parsing follows the interpreter's trimmed `str::parse::<f64>()` acceptance (case-insensitive `inf`/`infinity`/`nan`, optional sign, fraction and exponent) and rounds through an x87 extended-precision path and generated power-of-ten table.

## Next step (easiest concrete code task)

Classes/objects in some paths (only the supported object subset).
