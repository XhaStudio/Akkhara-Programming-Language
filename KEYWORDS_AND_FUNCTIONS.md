# Akkhara — all keywords and functions (Myanmar ↔ English)

Every entry below is taken from the implementation: the keyword constants in
`src/frontend/parser/`, the peelable-suffix list in `src/frontend/lexer/`, the
dispatch tables in `src/interp/`, and the built-in library modules under
`src/stdlib/`.

A dash (`—`) in the English column means the feature has no English spelling:
it is Myanmar-only syntax. English builtins (listed in the last section) are
English-only.

---

## 1. Statement and particle keywords

| Myanmar | English / meaning                  | Used in                                   |
| ------- | ---------------------------------- | ----------------------------------------- |
| `သည်`   | `is` (declaration marker)          | `<name> သည် <value> ဖြစ်၏။`               |
| `မှာ`   | `in` (collection declaration)      | `<name> မှာ [1, 2] ဖြစ်၏။`                |
| `ဖြစ်၏` | `equals` (closes a declaration)    | `<name> သည် <value> ဖြစ်၏။`               |
| `က`     | short declaration                  | `<name> က <value>။`                       |
| `ကို`   | object particle (`to`, accusative) | `<value> ကို ဖော်ပြပါ။`                   |
| `၏`     | `of` (member / library access)     | `<lib> ၏ <fn>`, `obj ၏ field`             |
| `ဖြင့်` | `with` (argument list)             | `<fn> ကို လုပ်ရန် <arg> ဖြင့်။`           |
| `သို့`  | `to` (request send / `or`)         | `request ၏ <url> သို့ <data> ကို ပို့ပါ။` |
| `အဖြစ်` | `as` (alias / copy)                | `<fn> အဖြစ် <alias>။`, `<var> အဖြစ် <var>။` |
| `အတွက်` | `for` (loop / assign-to)           | `x အတွက် တစ်ခုစီ(...)`                    |

## 2. Input / output keywords

| Myanmar    | English / meaning | Used in                 |
| ---------- | ----------------- | ----------------------- |
| `ဖော်ပြပါ` | `print`           | `<value> ကို ဖော်ပြပါ။` |
| `ပြပါ`     | `print` (short)   | `<value> ကို ပြပါ။`     |
| `မေးပါ`    | `input` / `ask`   | `<prompt> ကို မေးပါ။`   |

## 3. Function and class keywords

| Myanmar    | English / meaning                | Used in                          |
| ---------- | -------------------------------- | -------------------------------- |
| `အလုပ်`    | `fn` (function definition)       | `အလုပ် <name> သည် ... ပြီး။`     |
| `လုပ်ငန်း` | `fn` (older spelling)            | `လုပ်ငန်း <name> သည် ... ပြီး။`  |
| `လုပ်ပါ`   | `do` / call                      | `<fn> ကို လုပ်ပါ။`               |
| `လုပ်ရန်`  | `to do` / call-with              | `<fn> ကို လုပ်ရန် <arg> ဖြင့်။`  |
| `ကို` (arguments first) | `call` | `<arg1>, <arg2> ကို <fn>။` |
| `ပြီး`     | `end` (closes a block)           | `... ပြီး။`                      |
| `ပေးပါ`    | `return`                         | `<value> ကို ပေးပါ။`            |
| `နည်း`    | `class`                          | `နည်း <name> သည် ... ပြီး။`     |
| `အတု`      | `self`                           | `အတု <field> သည် <value> ဖြစ်၏။` |
| `အသစ်`     | `new` (removed marker, reported) | —                                |

## 4. Control-flow keywords

| Myanmar                                    | English / meaning                  | Used in                                    |
| ------------------------------------------ | ---------------------------------- | ------------------------------------------ |
| `အကယ်၍`                                    | `if`                               | `အကယ်၍ (<cond>) ဖြစ်လျှင်`                 |
| `ဖြစ်လျှင်`                                | `then` (positive)                  | `(<cond>) ဖြစ်လျှင်`                       |
| `ဖြစ်ရင်`                                  | `then` (short)                     | `(<cond>) ဖြစ်ရင်`                         |
| `မဖြစ်လျှင်`                               | `then not` (negative)              | `(<cond>) မဖြစ်လျှင်`                      |
| `မဖြစ်ရင်`                                 | `then not` (short)                 | `(<cond>) မဖြစ်ရင်`                        |
| `သို့မဟုတ်`                                | `elif` (else-if)                   | `သို့မဟုတ် (<cond>) ဖြစ်လျှင်`             |
| `အခြား`                                    | `elif` (short)                     | `အခြား (<cond>) ဖြစ်ရင်`                   |
| `မဟုတ်လျှင်`                               | `else`                             | `မဟုတ်လျှင်`                               |
| `မဟုတ်ရင်`                                 | `else` (short)                     | `မဟုတ်ရင်`                                 |
| `အခြေအနေ`                                  | `while`                            | `အခြေအနေ (<cond>) ဖြစ်နေစဉ်`               |
| `ဖြစ်နေစဉ်` / `ဖြစ်နေစဥ်` / `ဖြစ်နေရင်`    | `while` (positive)                 | `(<cond>) ဖြစ်နေစဉ်`                       |
| `မဖြစ်နေစဉ်` / `မဖြစ်နေစဥ်` / `မဖြစ်နေရင်` | `while not` (negative)             | `(<cond>) မဖြစ်နေစဉ်`                      |
| `ထဲ`                                       | `in` (short loop particle)         | `x သည် xs ထဲ တစ်ခုစီ`                      |
| `ထဲမှ`                                     | `from inside` (long loop particle) | `x သည် xs ထဲမှ တစ်ခုစီ`                    |
| `တစ်ခုစီ`                                  | `each` (`for`)                     | `x သည် တစ်ခုစီ(0, 10)`                     |
| `ရပ်ပါ`                                    | `break`                            | `<value> ကို ရပ်ပါ။`                       |
| `ဆက်ပါ`                                   | `continue`                         | `ဆက်ပါ။`                                   |
| `ပစ်ပါ`                                   | `throw` (raise a user error)       | `<value> ကို <name> အမည်ဖြင့် ပစ်ပါ။`     |
| `အမည်ဖြင့်`                               | `with the name` (error identity)   | `<value> ကို <name> အမည်ဖြင့် ပစ်ပါ။`     |
| `ရွေးရန်`                                  | `switch`                           | `ရွေးရန် (<value>) ... ပြီး။`              |
| `မူလ`                                      | `default`                          | `မူလ ...`                                  |
| `စမ်းရန်`                                  | `try`                              | `စမ်းရန် ... ဖမ်းပါ ... နောက်ဆုံးတွင် ...` |
| `ဖမ်းပါ`                                   | `catch`                            | `ဖမ်းပါ`                                   |
| `နောက်ဆုံးတွင်`                            | `finally`                          | `နောက်ဆုံးတွင်`                            |
| `နှင့်`                                    | `and`                              | `(<a>) နှင့် (<b>)`                        |
| `သို့`                                     | `or`                               | `(<a>) (သို့) (<b>)`                       |
| `and` / `or`                               | English `and` / `or`               | `if (a > 0 && b > 0)`                      |
| `throw`                                    | English `throw` (raise)            | `throw <value> as <name>;`                 |

In an if-chain, every condition line after the first is an else-if (`(<cond>) ဖြစ်ရင်`
/ `(<cond>) မဖြစ်ရင်`), so `အခြား` / `သို့မဟုတ်` before it is optional.
`မဖြစ်ရင်` alone on its own line is the else branch; `ပြီး။` closes the chain.

### Arguments-first call

In a call sentence the arguments may come first, then the `ကို` particle,
then the function name: `<arg1>, <arg2> ကို <fn>။` is the same call as
`<fn> ကို လုပ်ရန် <arg1>, <arg2> ဖြင့်။` (and eng's `<fn>(<arg1>, <arg2>);`).
The assigning form puts `<var> အတွက်` in front. The same two forms call a
library function or class method when the name after `ကို` is
`<lib or class> ၏ <fn>`: `<arg> ကို <lib or class> ၏ <fn>။` and
`<var> အတွက် <arg> ကို <lib or class> ၏ <fn>။`.

```
num က [10, 20]။
လုပ်ငန်း add(a, b) သည်
    a + b # last expression, auto return value
ပြီး။
value အတွက် num[0], num[1] ကို add။
print(value);
```

The verbs that end their own `... ကို <verb>။` sentence -- `ဖော်ပြပါ`,
`ပြပါ`, `မေးပါ`, `ရပ်ပါ`, `ဆက်ပါ`, `လုပ်ပါ`, `လုပ်ရန်` and `ပစ်ပါ` -- are not
function names here, so print, input, break, continue and raise sentences
are unchanged.

### Raising and catching on the native backend (`akk build <file>`)

The raise and catch spellings above are all part of the native backend's slice,
with these limits:

- `ပစ်ပါ` / `throw` needs its value to be text (`str`): a catch clause binds
  that text and an uncaught raise prints it. Any other value is refused with
  `E177` (the interpreter accepts every value).
- `<name> ကို ဖမ်းပါ။` (the raise's identity), `E178 ကို ဖမ်းပါ။` (every
  raise) and `E ကို ဖမ်းပါ။` (anything) all work, including a raise made inside
  a called function that unwinds to the caller's clause.
- A clause naming any other `E###` code is refused with `E177`: a compiled
  program has no catchable runtime errors, so such a clause could never run.
- A `break`, `continue` or `return` that would leave a `finally` without
  running it is refused with `E177`.
- An uncaught raise writes `E178 လိုင်း <line> တွင် [<name>] <message>` to
  stderr and exits 1, exactly as the interpreter and the VM do.

### Conditional value in a variable

An if/elseif/else chain can assign a variable directly — the eng
`var = if (<cond>) { <value> } else { <value> };`:

```text
var အတွက် (x > 3) ဖြစ်ရင် "big"။
var အတွက် (x > 3) ဖြစ်ရင် "big"။ မဖြစ်ရင် "small"။
var အတွက် (x > 3) မဖြစ်ရင် "small"။ မဖြစ်ရင် "big"။
var အတွက် (x > 3) ဖြစ်ရင် "big"။ (x > 1) ဖြစ်ရင် "medium"။
```

- `(<cond>) ဖြစ်ရင် <value>။` and `(<cond>) မဖြစ်ရင် <value>။` are a branch:
  it picks its value when the condition holds / does not hold.
- `မဖြစ်ရင် <value>။` after a branch is the chain's else, and a branch after
  it is an else-if (with or without a space before its `(`).
- The whole chain is one statement, and only the picked branch is evaluated: in
  `var အတွက် (y != 0) ဖြစ်ရင် 100 / y။ မဖြစ်ရင် 0။` the division never runs when `y`
  is zero.
- With no else the statement is a conditional assignment: `<name>` keeps its
  previous value when no condition holds, the same as
  `if (<cond>) { <name> = <value>; }`. Declare the name before the chain; a
  name that a branch never assigned has no kind on the native backend and is
  refused with `E177`.

## 5. Arithmetic / assignment keywords

| Myanmar                 | English / meaning                  | Used in                           |
| ----------------------- | ---------------------------------- | --------------------------------- |
| `တိုး` / `တိုးပါ`       | `increase` (`+=`)                  | `<var> ကို 1 တိုးပါ။`             |
| `လျော့` / `လျော့ပါ`     | `reduce` (`-=`)                    | `<var> ကို 1 လျော့ပါ။`            |
| `မြှောက်` / `မြှောက်ပါ` | `multiply` (`*=`)                  | `<var> ကို 2 မြှောက်ပါ။`          |
| `စား` / `စားပါ`         | `divide` (`/=`)                    | `<var> ကို 2 စားပါ။`              |
| `တိုးခြင်းဖြင့်`        | loop step `+`                      | `... တစ်ခုစီ 2 တိုးခြင်းဖြင့်`    |
| `လျော့ခြင်းဖြင့်`       | loop step `-`                      | `... တစ်ခုစီ 1 လျော့ခြင်းဖြင့်`   |
| `မြှောက်ခြင်းဖြင့်`     | loop step `*`                      | `... တစ်ခုစီ 2 မြှောက်ခြင်းဖြင့်` |
| `စားခြင်းဖြင့်`         | loop step `/`                      | `... တစ်ခုစီ 2 စားခြင်းဖြင့်`     |
| `ပြောင်းပါ`             | `convert` (removed verb, reported) | —                                 |

Operator names used in error messages: `ပေါင်း` (+), `နှတ်` (-), `မြှောက်` (\*),
`စား` (/), `ကြွင်းကိန်းရှာ` (%), `ထပ်ကိန်းတင်` (`**`), `အပြည့်ကိန်းစား` (`//`).

## 6. Library keywords

| Myanmar                     | English / meaning                          | Used in                                     |
| --------------------------- | ------------------------------------------ | ------------------------------------------- |
| `သုံးပါ`                    | `use` (import verb)                        | `<lib> ကို သုံးပါ။`                         |
| `နည်းပညာများ` / `သုံးမည်` / `အသုံးပြုပါ` | the removed import spelling (reported as `E180`) | `<lib> ကို သုံးပါ။`                |
| `စောင့်ပါ`                  | `wait` (sleep statement)                   | `10s ကို စောင့်ပါ။`                         |
| `ကျပန်းကိန်း`               | `random_int` (statement)                   | `ကျပန်းကိန်း x သည် 1 နှင့် 10 အကြား ဖြစ်၏။` |
| `အကြား`                     | `between`                                  | `1 နှင့် 10 အကြား`                          |
| `ပို့ပါ`                    | `send` (`request` POST sentence)           | `request ၏ <url> သို့ <data> ကို ပို့ပါ။`   |
| `ဖိုင်` / `ဂျေဆန်` / `ဆာဗာ` | library aliases `file` / `json` / `server` | `ဖိုင် ကို သုံးပါ။`                          |

Language keywords the lexer also peels off when fused to a word:
`ပြောင်းပါ`, `ဖော်ပြပါ`, `မြှောက်ပါ`, `လျော့ပါ`, `စားပါ`, `တိုးပါ`, `မေးပါ`,
`အတွက်`, `ဖြစ်၏`, `သည်`, `မှာ`, `ကို`, `သို့`.

## 7. Type keywords and literals

| Myanmar            | English type            | Notes                    |
| ------------------ | ----------------------- | ------------------------ |
| `စာသား`            | `str`                   | text                     |
| `ကိန်းပြည့်`       | `int`                   | integer                  |
| `ဒဿမ` / `ဒဿမကိန်း` | `float`                 | decimal                  |
| `မှန်` / `မှား`    | `True` / `False` `bool` | booleans                 |
| `စာရင်း`           | `list`                  | `[1, 2, 3]`              |
| `အစု`              | `tuple`                 | `(1, 2, 3)`              |
| `အုပ်စု`           | `set`                   | `{1, 2, 3}`              |
| `အဘိဓာန်`          | `dict`                  | `{ "k" သည် v ဖြစ်၏။ }` / `{ "k" က v။ }` |
| `ဇယား`             | `table`                 | list of lists            |
| `ကိန်း`            | `number`                | broad numeric type-check |
| `null` / `ဗလာ`     | `null`                  | null literal             |

## 8. Conversion functions (core syntax)

| Myanmar                  | English     | Result       |
| ------------------------ | ----------- | ------------ |
| `စာ(x)`                  | `str(x)`    | string       |
| `ကိန်းပြည့်(x)`          | `int(x)`    | integer      |
| `ဒဿမ(x)` / `ဒဿမကိန်း(x)` | `float(x)`  | float        |
| `ဘူးလ်(x)` / `ဘူလ်(x)`   | `bool(x)`   | boolean      |
| `ကိန်း(x)`               | `digits(x)` | numeric text |

## 9. Builtin functions (usable in any statement)

Each row gives the English name and its Myanmar spelling, where one exists.
Both spellings do the same thing.

| Function                                                  | Arguments                | Result             |
| --------------------------------------------------------- | ------------------------ | ------------------ |
| `len(x)` / `အရေအတွက်(x)`                                 | string or collection     | length             |
| `abs(x)`                                                  | number                   | absolute value     |
| `min(...)` / `max(...)` / `အငယ်ဆုံး(...)` / `အကြီးဆုံး(...)` | values or one collection | smallest / largest |
| `sqrt(x)`                                                 | number ≥ 0               | square root        |
| `floor(x)` / `ceil(x)` / `round(x)`                       | number                   | integer            |
| `upper(s)` / `lower(s)` / `trim(s)` / `အကြီးစာလုံး(s)` / `အသေးစာလုံး(s)` / `ဘေးရှင်း(s)` | string                   | new string         |
| `contains(hay, needle)` / `ပါဝင်(hay, needle)`            | string/collection, value | boolean            |
| `split(s, sep)` / `ခွဲ(s, sep)`                           | two strings              | list               |
| `join(list, sep)` / `ပေါင်းစပ်(list, sep)`                 | collection, string       | string             |
| `replace(s, from, to)` / `အစားထိုး(s, from, to)`          | three strings            | string             |
| `find(s, needle)` / `index_of` / `ရှာ(s, needle)`         | two strings              | index              |
| `starts_with(s, part)` / `ends_with(s, part)`             | two strings              | boolean            |
| `keys(d)` / `values(d)` / `entries(d)`                    | dict                     | list               |
| `enumerate(xs)`                                           | collection               | list of pairs      |
| `slice(xs, start, end)`                                   | collection, numbers      | new collection     |
| `sum(xs)` / `စုစုပေါင်း(xs)`                               | collection of numbers    | number             |
| `map(xs, fn)` / `filter(xs, fn)` / `reduce(xs, fn, init)` | collection, callback     | collection / value |
| `push(xs, v)` / `append(xs, v)` / `ထည့်(xs, v)`           | list, value              | mutates list       |
| `pop(xs)` / `ထုတ်(xs)`                                    | list                     | last item          |
| `insert(xs, i, v)` / `remove(xs, i)` / `ဖယ်(xs, i)`       | list, index              | mutates list       |
| `sort(xs)` / `စဉ်(xs)`                                    | list                     | mutates list       |
| `reverse(xs)` / `ပြောင်းပြန်(xs)`                          | collection or string     | reversed copy      |

## 10. Library functions

### `request` (English name only)

| Function          | Arguments      | Result          |
| ----------------- | -------------- | --------------- |
| `get(url)`        | url            | response object |
| `post(url, data)` | url, body (text, or a value sent as its display text) | response object |

Response fields: `အခြေအနေကုဒ်` (status code), `အကြောင်းအရာ` (body),
`အောင်မြင်မှု` (success boolean).

Native backend (`akk build`): `get` and `post` both compile, for `http://` with
a numeric IPv4 host or a host name, and for `https://` on Windows. A URL may be a constant or a value computed
at run time (`base + "/a"`); a constant is read at build time, any other value
where the request is sent. A host name is resolved where the request is sent on
Windows; a Linux build refuses a constant host name, because its runtime links
no resolver (a run-time name fails with `E080` there). A POST body that is not
text is sent as the text `str(body)` writes; a collection body is refused. A
URL may name `user:pass@`; the credentials are sent as `Authorization: Basic
...`. On Windows, `https://` works for a constant and a run-time URL: the program
sends it through WinHTTP (`winhttp.dll`), and WinHTTP validates the server
certificate with the system trust store. There is no certificate-ignore option.
A Linux build links no TLS stack: a constant `https://` URL is refused with
`E177` (the message names TLS), and a run-time `https://` URL fails with
`E080`/`E081`. A failed request raises `E080` for `get` and `E081` for `post`.

### `ကျပန်း` — random

| Myanmar               | English        | Arguments      | Result             |
| --------------------- | -------------- | -------------- | ------------------ |
| `ကိန်း` / `ကိန်ပြည့်` | `random_int`   | `(min, max)`   | integer            |
| `ဒဿမ`                 | `random_float` | `(min, max)`   | float              |
| `တန်ဖိုး`             | `value`        | `(collection)` | one random element |

### `အချိန်` — time

| Myanmar  | English | Arguments   | Result              |
| -------- | ------- | ----------- | ------------------- |
| `စောင့်` | `wait`  | `(seconds)` | none (blocks)       |
| `ယခု`    | `now`   | `()`        | Unix time (integer) |

### `json` / `ဂျေဆန်`

| English     | Myanmar  | Arguments                   | Result             |
| ----------- | -------- | --------------------------- | ------------------ |
| `parse`     | `ဖတ်`    | `(text)`                    | parsed value       |
| `stringify` | `ရေးပါ`  | `(value)`                   | one-line JSON text |
| `pretty`    | `လှပစွာ` | `(value)`                   | indented JSON text |
| `get`       | `ရယူ`    | `(container, key, default)` | member or default  |

### `file` / `ဖိုင်`

| English  | Myanmar      | Arguments      | Result           |
| -------- | ------------ | -------------- | ---------------- |
| `read`   | `ဖတ်`        | `(path)`       | file text        |
| `lines`  | `လိုင်းများ` | `(path)`       | list of lines    |
| `write`  | `ရေး`        | `(path, text)` | none (truncates) |
| `append` | `ထပ်`        | `(path, text)` | none (creates)   |
| `exists` | `ရှိ`        | `(path)`       | boolean          |
| `list`   | `စာရင်း`     | `(folder)`     | sorted names     |
| `size`   | `အရွယ်`      | `(path)`       | bytes            |
| `delete` | `ဖျက်`       | `(path)`       | none             |

### `server` / `ဆာဗာ`

| English    | Myanmar         | Arguments                        | Result               |
| ---------- | --------------- | -------------------------------- | -------------------- |
| `get`      | `ရယူ`           | `(path, handler)`                | registers GET        |
| `post`     | `ပို့`          | `(path, handler)`                | registers POST       |
| `put`      | `အစားထိုး`      | `(path, handler)`                | registers PUT        |
| `delete`   | `ဖျက်`          | `(path, handler)`                | registers DELETE     |
| `patch`    | `ပြင်ဆင်`       | `(path, handler)`                | registers PATCH      |
| `route`    | `လမ်းကြောင်း`   | `(method, path, handler)`        | registers any method |
| `reply`    | `အဖြေ`          | `(status, body[, content_type])` | response             |
| `header`   | `ခေါင်းစီးထည့်` | `(response, name, value)`        | response             |
| `redirect` | `ပြန်ညွှန်း`    | `(url[, status])`                | response             |
| `serve`    | `ဆောင်ရွက်`     | `(port)`                         | none (blocks)        |

Request fields: `method`/`နည်းလမ်း`, `path`/`လမ်း`, `query`/`မေးခွန်း`,
`query_params`/`မေးခွန်းအပိုင်း`, `path_params`/`လမ်းအပိုင်း`,
`body`/`ကိုယ်ထည်`, `headers`/`ခေါင်းစီး`.

Compiled server: the path may be computed while the program runs (text); the
handler name has to be written where the route is registered. A run-time
check (`E130`) runs when the registration executes: `/` first, `:name` not
empty or repeated, no two routes with one method and shape, at most 256 routes.

Compiled `App` may open up to 16 windows; `run(w)` shows every open window and
returns when `w` closes, and only the active window's button callbacks run.
Compiled `App.message`, `App.ask` and `App.pick_file` use the system's own
dialogs (`MessageBoxW`, `GetOpenFileNameW`). `choice` and `listbox` are the
`ComboBox` and `ListBox` controls; their items are text, and `items(widget)` /
`set_items(widget, list)` read and replace them as a list of text. `table`
is a `ListBox` whose lines are the header and the rows (cells joined by
` | `); `cell(t, row, col)` / `set_cell(t, row, col, value)` read and write
one cell as text, `get(t)` / `set(t, index)` read and select a row, and
`items(t)` / `set_items(t, list)` read and replace the rows as a list of rows.
`canvas` is a child window painted with GDI: `rect(c, x, y, w, h, color)`,
`circle(c, x, y, r, color)`, `line(c, x1, y1, x2, y2, color)`,
`text(c, x, y, s, color)` and `clear(c)`; up to 256 shapes are kept, colours
are names (`red`, `blue`, ...) or `#RGB`/`#RRGGBB`, and a bad colour is
`E125`. `image(w, path, x, y)` loads a picture with GDI+ and takes its own
pixel size; `get(image)` returns the path text and `set(image, path)` changes
that text. `get`/`set` on a canvas and a missing picture are `E122`. The
`App.number(x)` reads a widget or text as an int or a float (empty text is
`0`, Myanmar digits count, bad text is `E128`, a checkbox is `E126`).
`App.color(widget, fg, bg)` sets text and background colours (either may be
`null`) through `WM_CTLCOLOR*`, and `App.font(widget, name, size)` creates a
font and sends `WM_SETFONT`. `App.on_key(w, key, "fn")` binds a key name
(`Enter`, `Escape`, `Space`, `Tab`, arrows, `F1`-`F12`, `a`-`z`, `0`-`9`,
`+ - / . ,`) to a function; the key is consumed while the window runs, and a
bad name is `E124`. `App.every(w, ms, "fn")` starts a timer (`SetTimer`) that
calls the function every `ms` milliseconds; zero or a negative interval is
`E124`. Callback names are bound at build time like buttons. No `App`
function is refused with `E177` any more; only the Linux build still refuses
the whole library.

### `App` (English function names only)

| Group            | Functions                                                                                                                                                      |
| ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| window           | `screen(width, height)`, `title(w, text)`, `run(w)`, `close(w)`                                                                                                |
| widgets          | `label`, `button`, `input`, `textarea`, `checkbox`, `choice`, `listbox`, `table`, `image`, `canvas`                                                            |
| values           | `get(widget)`, `set(widget, value)`, `number(widget)`, `items(widget)`, `set_items(widget, list)`, `cell(table, row, col)`, `set_cell(table, row, col, value)` |
| geometry & style | `move`, `size`, `color`, `font`, `show`, `hide`, `enable`, `disable`                                                                                           |
| events           | `on_key(w, "Enter", "fn")`, `every(w, milliseconds, "fn")`                                                                                                     |
| dialogs          | `message(text)`, `ask(text)`, `pick_file()`                                                                                                                    |
| canvas           | `rect`, `circle`, `line`, `text`, `clear`                                                                                                                      |
