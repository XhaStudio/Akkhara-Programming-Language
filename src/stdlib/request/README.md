# request — an HTTP library for Akkhara

Akkhara's equivalent of Python's `requests`. It is a **built-in**
library compiled into the `akk` binary (like `ကျပန်း` and `အချိန်`),
because real network I/O can't be written in plain Akkhara source.

## Import

```
request ကို သုံးပါ။
```

## Syntax

The library uses the `၏` ("of") member particle:

```
<lib> ၏ <mod>
<var> သည် <lib> ၏ <mod> ဖြစ်၏။
```

### GET

```
response သည် request ၏ "https://api.example.com/data" ဖြစ်၏။
```

### POST

```
y အတွက် request ၏ "https://api.example.com/submit" သို့ "a=1&b=2" ကို ပို့ပါ။
```

### Named functions

The same GET/POST calls are also available through the general library
function-call syntax, which spells out the function name:

```
response အတွက် request ၏ get("https://api.example.com/data") ကို လုပ်ပါ။
y အတွက် request ၏ post("https://api.example.com/submit", "a=1&b=2") ကို လုပ်ပါ။

request ၏ get("https://api.example.com/data") ကို လုပ်ရန် "..." ဖြင့်။
```

Either spelling of the argument list works: `(<arg>)` or a bare `<arg>`
with `ကို လုပ်ရန် ... ဖြင့်`; multiple arguments are comma-separated.
`get` takes one URL argument, `post` takes a URL and a body.

## The response object

Both GET and POST produce a response object (`တုံ့ပြန်ချက်`). Read its
fields with the same `၏` particle. The object carries exactly three:

| Field           | Type       | Meaning                                  |
| --------------- | ---------- | ---------------------------------------- |
| `အခြေအနေကုဒ်`   | ကိန်းပြည့် | HTTP status code, e.g. `200`             |
| `အကြောင်းအရာ`   | စာသား      | response body as text                    |
| `အောင်မြင်မှု`    | မှန်/မှား  | `မှန်` when the status is below 400      |

```
response ၏ အခြေအနေကုဒ် ကို ဖော်ပြပါ။
response ၏ အကြောင်းအရာ ကို ဖော်ပြပါ။
response ၏ အောင်မြင်မှု ကို ဖော်ပြပါ။
```

## Full example

```
request ကို သုံးပါ။

response သည် request ၏ "https://api.example.com/data" ဖြစ်၏။
response ၏ အခြေအနေကုဒ် ကို ဖော်ပြပါ။
response ၏ အကြောင်းအရာ ကို ဖော်ပြပါ။

y အတွက် request ၏ "https://api.example.com/submit" သို့ "a=1&b=2" ကို ပို့ပါ။
y ၏ အခြေအနေကုဒ် ကို ဖော်ပြပါ။
```

## Content type

The POST body is always sent as `application/x-www-form-urlencoded`, the
same encoding Python's `requests.post(url, data="...")` uses. There is no
automatic JSON or plain-text content type: write the body in that form,
and let the server read it.

## Errors

A non-2xx response is **not** an error — you get a normal response
object so you can inspect `အခြေအနေကုဒ်` and `အကြောင်းအရာ` yourself (an API's
JSON error message is often the useful part). Only the problems below
raise a catchable Akkhara error:

| Code   | Cause                                                                                |
| ------ | ------------------------------------------------------------------------------------ |
| `E079` | the URL is empty, or does not start with `http://` or `https://`                     |
| `E080` | transport failure on a GET — no internet, DNS failure, connection refused, TLS error, timeout |
| `E081` | transport failure on a POST — the same causes                                        |

All of them work with `စမ်းရန် / ဖမ်းပါ`:

```
စမ်းရန်
    response သည် request ၏ "https://api.example.com/data" ဖြစ်၏။
    response ၏ အကြောင်းအရာ ကို ဖော်ပြပါ။
E080 ကို ဖမ်းပါ။
    "အင်တာနက် ချိတ်ဆက်၍ မရပါ" ကို ဖော်ပြပါ။
ပြီး။
```

Use `E ကို ဖမ်းပါ။` to catch any error regardless of code.

## Limits

- 20-second connect and request timeout
- non-UTF-8 responses are decoded leniently rather than failing

## Compiled programs (`akk build`)

The library also compiles. A compiled program supports part of what an
interpreted run does:

- `http://` on Windows and Linux; `https://` on Windows only. A Windows
  program sends `https://` through WinHTTP (`winhttp.dll`), for a constant
  and a run-time URL, and WinHTTP validates the server certificate with the
  system trust store (there is no certificate-ignore option). A Linux build
  links no TLS stack, so a constant `https://` URL is refused with `E177`
  (the message names TLS), and a run-time `https://` URL fails with
  `E080`/`E081`
- a dotted IPv4 address, or a host name that the Windows runtime resolves
  where the request is sent (`gethostbyname`). A Linux program links no
  resolver, so a Linux build refuses a host name
- the URL may be a constant (its request line and address are built before
  the program runs) or a value computed at run time (`base + "/a"`), which
  is parsed where the request is sent. A run-time URL with a bad scheme
  raises `E079`; a run-time host name needs the Windows resolver (on Linux it
  fails with `E080`)
- a URL that names `user:pass@` sends the credentials as
  `Authorization: Basic ...`, for a GET and a POST alike
- A GET is written `<var> သည် request ၏ "http://127.0.0.1/a" ဖြစ်၏။` or
  `request.get(...)`; a POST is `request.post(url, body)` (or `ပို့`), and
  its body is built at run time. A body that is not text is sent as the
  text `str(body)` writes (a number's digits, `True`/`False`, `null`); a
  collection body is refused

Those refusals are reported with `E177`, naming what has to be written
instead (see `KEYWORDS_AND_FUNCTIONS.md`). A failed compiled request
raises the same `E080` (GET) and `E081` (POST) an interpreted run does.

## Files

```
main.rs     <- Rust source, compiled into the akk binary
README.md   <- this file
```
