# Plan NEXT — `plan.md` ပြီးနောက် ကျန်နေသည့် အလုပ်ငယ်များ

`plan.md` ၏ အဆင့်အားလုံး (၁–၇၊ 8A–8L၊ 8I) ပြီးသွားပြီဖြစ်သည်။
ဤစာရွက်သည် ထို `plan.md` ၏ step မ ဟုတ်ဘဲ သီးခြား ကျန်နေသည့်
အလုပ်ငယ်များကို အဆင့်လိုက် ဖြေရှင်းရန် အစီအစဉ် ဖြစ်သည်။
အလုပ်တိုင်းသည် `plan.md` ၏ နည်းလမ်းအတိုင်း — `Step.md` (သို့မဟုတ်
`Step[NEXT].md`) တွင် check ကို အရင် ရေး → ကုဒ် ပြင် → အပြုသဘော
fixture ထည့် → စစ်ဆေးမှု အောင်မှ ပြီးမြောက်သည်။

## အဆင့် စာရင်း

| အဆင့် | အပိုင်း | အတိုင်းအတာ | အခြေအနေ |
|---|---|---|---|
| N1-1 | `min(null)`/`max(null)` → run-time `E110` (catch ဖမ်းနိုင်) | သေး | **ပြီး** |
| N1-2 | mixed value ကို `null` နှင့် နှိုင်းယှဉ်ခြင်း (`==`/`!=`/`<` ... | အလယ် | **ပြီး** |
| N2 | App callback function ထဲက top-level binding ဖတ်ခြင်း | အလယ် | **ပြီး** |
| N3 | Linux: DNS အမည် (`gethostbyname` အစား resolver) | အလယ် | လုပ်ပြီး |
| N4 | Linux: `App` library | အလွန်ကြီး | N4-1၊ N4-2 ပြီး (X11 window + label/button/click); N4-2b…N4-5 ကျန် |
| N5 | `https` (TLS) — Windows နှင့် Linux | အလွန်ကြီး | **ပြီး** (Windows WinHTTP; Linux `E177`) |

**မှတ်ချက်:** N1-1၊ N1-2၊ N2 သည် ကုဒ် အနည်းငယ်သာ ပြင်ရသည်။ N3 သည်
Linux syscall ဖြင့် DNS query ရေးရသည်။ N4 နှင့် N5 သည် အကြီးဆုံး ဖြစ်ပြီး
လိုအပ်လျှင် "ရိုးသားစွာ ငြင်းဆဲ" ရွေးချယ်မှုကို ဆက်ထားနိုင်သည် (အောက်တွင်
ကြည့်ပါ)။

---

## N1 — `null` ၏ ကျန် ငြင်းဆိုမှုများ

### N1-1 — `min(null)`/`max(null)` → run-time `E110`

- လုပ်: analyzer ၏ `min`/`max` argument စစ်ချက်တွင် `Kind::Null` ကို
  လက်ခံ (ယခု `E177`); `gen.rs` က `min`/`max` တွင် tag တစ်ခုခု `TAG_NULL`
  ဖြစ်လျှင် လိုင်း မ ပါသော `E110` (`min()`/`max()` ကိန်း လိုအပ်ပါသည်)
  ကို `rt_raise_panic` ဖြင့် ပစ်; `try`/`E110` က ဖမ်းနိုင်ရမည်။
  `abs`/`sqrt`/`floor`/`ceil`/`round`/`sum` (8H) ၏ နည်းလမ်းအတိုင်း။
- စစ်: fixture အသစ် `null_minmax.akk` — `min(null, 1)`၊ `max(1, null)`၊
  int/float/null ရော၊ catch မလုပ်လျှင် exit 1 + `E110`။
  `tests/native/main.rs` `CASES` နှင့် `null_is_refused_where_...` /
  `REFUSED` မှ ယခင်ငြင်းဆိုမှုကို ဖယ်; `cargo test --test native`,
  `--test build`, `--bin akk` အောင်။
- မှတ်ချက်: `min(null)`/`max(null)` သည် `E110` ဖြစ်ရမည်; `E177` မ ဟုတ်။
  စာသားသည် ယခင် `null_builtin.akk` အတိုင်း လိုင်း မ ပါ။
- **ရလဒ် — ပြီး။** `tests/native/fixtures/null_minmax.akk` အသစ်; static
  `Kind::Null` argument အားလုံးကို အစဉ်လိုက် eval လုပ်ပြီး လိုင်း မ ပါသော
  `E110` ပစ်သည်; `catch E110` ဖမ်းနိုင်။ `--bin akk` 247/0, `--test build`
  42/0, `--test native` 31/0, `--test parity` 3/0 (app_errors/app_lists ၏
  stale keyword နှစ်ခုကို ပြင်)။ `min(ys[0], 1)` (dynamic) က `E177` ဆဲ။

### N1-2 — mixed value ကို `null` နှင့် နှိုင်းယှဉ်ခြင်း

- လုပ်: analyzer က `null` နှင့် dynamic (mixed collection element,
  function parameter စသည်) ကို `==`, `!=`, `<`, `<=`, `>`, `>=` တွင်
  လက်ခံ; `gen.rs`/`runtime/dynamic.rs` (`rt_dyn_cmp`) က tag `TAG_NULL` ကို
  ကိုင်တွယ် —
  - `==`: dynamic ၏ tag `TAG_NULL` ဖြစ်မှ `True`၊ အခြား tag (int/float/str/
    bool/list/...)     အားလုံး `False`။ `!=` သည် ဆန့်ကျင်ဘက် ဖြစ်သည်။
  - ordering (`<` စသည်): `null` ပါလျှင် value model ၏ `E042` ကို run time
    တွင် ပစ် (လိုင်း ပါ၊ `catch E042` ဖမ်းနိုင်)။
  - static `null` နှင့် static `null` ကို 8H အတိုင်း ထားရှိ (မ ပြောင်း)။
- စစ်: fixture အသစ် `null_compare_dynamic.akk` (`==`/`!=` true/false
  အားလုံး၊ ordering catch)။ `REFUSED`/analyzer unit test မှ ယခင်
  ငြင်းဆိုမှုကို ဖယ်; `tests/native` opt/no-opt၊ `--test build`,
  `--test parity`, `--bin akk` အောင်။
- မှတ်ချက်: error စာသားသည် `rt_dyn_e042` ၏ စာသားအတိုင်း; dynamic ကို
  `(x သည် null)` ဟူသော predicate မ ထည့်ပါ (အဆင့်တွင် မ ပါ)။
- **ရလဒ် — ပြီး။** `tests/native/fixtures/null_compare_dynamic.akk` အသစ်;
  analyzer တွင် dynamic+null ငြင်းဆိုမှု နှစ်ခု ဖယ်; `gen.rs` တွင် dynamic
  branch ကို static null branch ထက် ရွှေ့၍ `rt_dyn_cmp`/`rt_value_eq` က
  TAG_NULL ကို ကိုင်တွယ်သည်; ordering က `rt_dyn_e042` ဖြင့် လိုင်း ပါသော
  `E042` ပစ်သည်။ `--bin akk` 248/0, `--test build` 42/0, `--test parity`
  3/0, `--test native` 31/0။ `min_dynamic_null` refusal test ကို
  `null_min_dynamic` (`E177`) အဖြစ် ဆက်ထား။

## N2 — App callback function ထဲက top-level binding

- ပြဿနာ: top-level variable (`w အတွက် … ကို လုပ်ပါ။`, `xs မှာ … ဖြစ်၏။`)
  သည် function တစ်ခုထဲတွင် ဖတ်လျှင် capture အဖြစ် ပြောင်းပြီး သာမန်
  ခေါ်ပုံတွင် `r11` capture descriptor ဖြင့် ပို့သည်။ `native_app_click`
  (button၊ `on_key`၊ `every` callback) က function ကို တိုက်ရိုက် ခေါ်သဖြင့်
  `r11` မပါ — callback ထဲက top-level binding ဖတ်လျှင် access violation
  (0xC0000005) ဖြစ်သည်။
- လုပ် (နည်းလမ်း ၂ ခုမှ တစ်ခု):
  1. **Capture descriptor ကို callback သို့ ပို့ခြင်း:** build time တွင်
     callback ၏ free-variable capture block ကို `.data`/runtime တွင် ဆောက်
     (သို့မဟုတ် `native_app_click` က active capture block ကို `r11` ဖြင့်
     ပို့) ပြီး သာမန်ခေါ်ပုံနှင့် တူအောင် လုပ်။ `backend::app::callbacks`
     တွင် callback id → function index သာမက capture လိုအပ်မှုကို မှတ်။
  2. **Top-level binding များကို true global slot ဖြစ်စေခြင်း:** ထို
     binding များကို function frame/`r11` capture မ ဟုတ်ဘဲ `.data` slot
     တွင် သိမ်း၍ function အားလုံး တိုက်ရိုက် ဖတ်/ရေးနိုင်အောင် လုပ်။
- စစ်: `tests/app/probe_events.akk` ကို callback ထဲက top-level label/`w` ကို
  ဖတ်/`App.set(kl, …)` ပြန်သုံးနိုင်သည့် ပုံစံသို့ ပြန်၍ (သို့မဟုတ် probe
  အသစ် `probe_callbacks_capture.akk`) `tests/app/appcheck.py` တွင် label
  စာသား `a`, `enter`, `tick` ကို `GetWindowTextW` ဖြင့် စစ်။
  `probe_app.akk` (button callback) သည်လည်း top-level window handle ကို
  ဖတ်နိုင်ရမည်။ `cargo test --test native the_app_library_builds_a_window_program`
  နှင့် `appcheck.py` ၂ ကြိမ် အောင်။
- မှတ်ချက်: ဤပြဿနာကို ဖြေရှင်းလျှင် `Step.md` 8K-6 ၏ "App callback
  များသည် top-level binding ကို မ ဖတ်နိုင်ပါ" ကန့်သတ်ချက်ကို ဖယ်ရမည်;
  `knowledge.md`, `Release.md`, `KEYWORDS_AND_FUNCTIONS.md` တွင် ပြင်။
- **ရလဒ် — ပြီး။** `src/backend/x86_64/gen.rs` တွင် `App.run` ကို ခေါ်သည့်
  နေရာ၌ callback တစ်ခုစီ၏ capture descriptor ကို လက်ရှိ frame မှ ဆောက်၍
  `.data` slot တွင် သိမ်း; `src/backend/app.rs` ၏ `native_app_click` က ထို
  descriptor ကို `r11` ဖြင့် callback သို့ ပို့သည်။ `probe_app.akk` နှင့်
  `probe_events.akk` က top-level `w`/`lbl`/`kl` ကို ဖတ်နိုင်ပြီ။
  `--bin akk` 248/0, `--test build` 42/0, `--test parity` 3/0,
  `--test native` App check 1/0, `appcheck.py` ၂ ကြိမ် အောင်။

## N3 — Linux အတွက် DNS အမည်

- ပြဿနာ: Linux runtime သည် raw syscall သာ ဖြစ်၍ libc resolver
  (`gethostbyname`/`getaddrinfo`) မ ရှိ။ ထို့ကြောင့် Linux build က
  host name ကို `E177` ဖြင့် ငြင်းသည်။ Windows တွင် `ws2_32` မှ
  `gethostbyname` ဖြင့် ရသည်။
- လုပ်: `runtime/net.rs` (Linux branch) တွင် DNS UDP client ကို syscall
  (`socket`/`sendto`/`recvfrom`/`close`/`poll` သို့မဟုတ် `nanosleep`) ဖြင့်
  ရေးသည် — `/etc/resolv.conf` မှ nameserver (default `127.0.0.1`/`8.8.8.8`),
  A record query (type 1, class 1), response parsing (compression pointer ပါ),
  timeout/retry ၂ ကြိမ်; မ ရလျှင် `-1` → request က `E080`။
  `Endpoint::Host::Name` ကို Linux တွင် ခွင့်ပြု; `backend/x86_64/mod.rs`
  ၏ Linux DNS ငြင်းဆိုမှုကို ဖယ်။
- စစ်: `request_name_ok.akk` ကို Linux တွင် build အောင်; `tests/request/probe_dns.akk`
  (`http://localhost:PORT/hello`) ကို Linux တွင် run; `requestcheck.py` ၏
  Linux "E177 + DNS" မျှော်လင့်ချက်ကို Windows အတိုင်း ပြန်; WSL Kali တွင်
  `cargo test --test native`, `requestcheck.py` အောင်; Windows မ ပျက်စေရ။
- မှတ်ချက်: `/etc/hosts` ကို ဖတ်ရန် လိုနိုင်သည် (`localhost` → 127.0.0.1);
  DNS packet compression pointer ကို မှန်စွာ ကိုင်တွယ်ရမည်။ IPv6 AAAA
  မ လုပ်ပါ (IPv4 သာ, ယခု Windows `gethostbyname` အတိုင်း)။

## N4 — Linux `App` library

### N4-2 — label/button ဆွဲခြင်း + click callback + `App.set` — **ပြီး**

- `src/runtime/app_x11.rs`: widget table (64 record × 64 byte), `OpenFont
  fixed`, GC သုံးခု၊ `Expose` တွင် ပြန်ဆွဲ၊ `ButtonRelease` hit-test →
  `native_app_click`၊ `App.set` က label caption ပြောင်း၍ ချက်ချင်း ပြန်ဆွဲ၊
  `App.title` က running window ၏ WM_NAME ပြန်ပို့။ `CreateWindow` တွင်
  `ExposureMask | ButtonReleaseMask`။
- ပြင်ခဲ့သည်: screen width/height က window size ကို ဖျက်ခြင်း; GC/font id
  များ client resource range ပြင်ပ (`BadIDChoice`) ဖြစ်ခြင်း; `ImageText8`
  အတွက် font ကို GC တွင် မ ထည့်ခြင်း။
- စစ်: WSL Kali + Xvfb :99 — `x11check.py` `window_close` + `app_click`
  2/2 အောင်; Windows `cargo build --bin akk` အောင်။
- ကျန်: N4-2b (`input`/`textarea`/`checkbox` + `get`/`move`/`size`/`show`/
  `hide`/`enable`/`disable`)၊ N4-3 … N4-5။

### N4-1 — X11 connection + window + event loop — **ပြီး (spike)**

- `src/runtime/app_x11.rs` အသစ် — Linux `App` runtime (syscall သာ; raw X11):
  `/tmp/.X11-unix/X<n>` (DISPLAY `/proc/self/environ` မှ), setup, CreateWindow,
  ChangeProperty WM_NAME, MapWindow, 32-byte event loop; `ClientMessage`
  (type 33) ရောက်လျှင် socket ပိတ်၍ `App.run` ပြန်။
- `gen.rs` — Linux တွင် `App` ကို လက်ခံ; `screen`/`title`/`label`/`button`/
  `set`/`close`/`run` သာ (အခြား `App.*` ကို `E177`)။ `runtime/mod.rs` — Linux
  တွင် `app_x11::emit`။
- စစ်: WSL Kali + Xvfb :99 — `cargo build --bin akk` အောင်;
  `DISPLAY=:99 AKK=... python3 tests/app/x11check.py window_close` —
  `ok   window_close` (1/1, exit 0)။ Windows `cargo build`/`--bin akk` test အောင်။
- ကန့်သတ်ချက်: label/button မ ဆွဲရ၊ event/click မ လုပ်ရ၊ window တစ်ခုသာ,
  DISPLAY `:N` သာ။ ကျန်: N4-2 (widgets/callbacks) … N4-5။

- ပြဿနာ: `App` သည် Win32 (`user32`/`gdi32`/`comdlg32`/GDI+) ဖြင့် သာ
  ရေးထားသဖြင့် Linux build က library တစ်ခုလုံးကို `E177` ဖြင့် ငြင်းသည်။
- ရွေးချယ်မှု (အဆင့်ကို မ စ မီ ဆုံးဖြတ်ရမည်):
  1. **Linux GUI runtime ရေးခြင်း:** X11 (Unix socket `/tmp/.X11-unix/X0`,
     raw X protocol) ကို syscall ဖြင့် ချိတ်ဆက်၍ window/control များ ဆောက်/
     ဆွဲ/event loop; font/table/canvas/image/dialog များကို X11 အထိ
     ပြန်ရေးရမည်။ အလွန်ကြီး (Win32 runtime နှင့် တူညီသော feature အားလုံး)။
  2. **တစ်စိတ်တစ်ပိုင်း:** Linux တွင် `App` ကို ဆက်ငြင်းဆဲပြီး
     (လက်ရှိအတိုင်း) `Release.md`/`KEYWORDS_AND_FUNCTIONS.md` တွင် တိကျစွာ
     မှတ်အပ်ခြင်း။
- အကြံပြုချက်: လက်ရှိ `plan.md` ၏ "ရိုးသားစွာ ငြင်းဆဲ" မူဝါဒအတိုင်း
  **ရွေးချယ်မှု ၂** ကို ဆက်ထားပြီး Linux App ကို သီးခြားကြီးမားသော
  ပရောဂျက်အဖြစ် သတ်မှတ်ခြင်း ဖြစ်သည်။ ရွေးချယ်မှု ၁ လုပ်လျှင်
  အောက်ပါအတိုင်း အဆင့်ငယ်ခွဲရမည်:
  - N4-1: X11 connection + window show/close + message loop
  - N4-2: label/button/input/textarea/checkbox + callbacks
  - N4-3: choice/listbox/table + `get`/`set`
  - N4-4: dialog (`message`/`ask`/`pick_file`) — Linux native dialog မ ရှိ;
    terminal/zenity fallback သို့မဟုတ် ငြင်းဆဲ
  - N4-5: canvas/image (`XPutImage`/libpng မ ရှိ; PNG decode ကို Rust
    compiler ဘက်တွင် build time လုပ်နိုင်သလော စစ်)၊ style (`color`/`font`),
    `on_key`/`every` (`poll` timeout)။
- စစ် (ရွေးချယ်မှု ၁): `appcheck.py` ၏ Linux equivalent (X11 message/event
  driver); WSL တွင် headless X (Xvfb) လိုနိုင်သည်။
- မှတ်ချက်: လက်ရှိ `tests/app/appcheck.py` သည် Windows-only (ctypes
  `user32`); Linux အတွက် သီးခြား driver လိုသည်။

## N5 — `https` (TLS)

**ရွေးချယ်မှု (ပြီး):** Windows တစ်ဖက်တည်း — `winhttp.dll` ကို static PE
import ဖြင့် ခေါ်သည်။ Linux တွင် `https://` ကို `E177` (constant) /
`E080`/`E081` (run time) ဆဲ ငြင်းသည်။ အဆင့်ခွဲ: N5-1 (runtime imports +
URL split), N5-2 (request/response), N5-3 (errors/tests), N5-4 (docs)။

### N5-1 — runtime imports နှင့် URL split — **ပြီး**

- `src/runtime/winhttp.rs` အသစ်: `winhttp.dll` entry point ၉ ခု
  (`WinHttpOpen` … `WinHttpCloseHandle`) ကို `request` သုံးသော Windows
  program အတွက်သာ reserve (slots တစ်ဆက်တည်း); `rt_winhttp_utf16`
  helper (text descriptor → `{length, utf16...}`)။
- `backend/request_url.rs`: `Scheme` (`Http`/`Https`), `parse()` က
  `https://` ကို ခွဲ (default port 443, `Host` header က default port ကို
  မ ထည့်); `check`/`read` က secure URL ကို N5-2 အထိ `E177` ဆဲ ငြင်းသည်။
- `runtime/http_url.rs`: `S_HTTPS` flag, `https://` ကို ခွဲ, default port
  443, `Host` header rule; send မလုပ်မီ `hu_https_stub` က `E080`/`E081`
  ဆဲ (N5-2 တွင် WinHTTP လမ်းသို့ ပြောင်း)။
- စစ်: `cargo build --bin akk` အောင်; `cargo test --bin akk` 253/0;
  `cargo test --test build` 42/0; `cargo test --test native
  the_server_library_builds_a_serving_program` 1/0;
  `python tests/request/requestcheck.py` အောင် (14 + 10 lines); PE unit
  tests (request program တွင် `winhttp.dll` ၉ ခု၊ plain program တွင် မ ပါ)။

### N5-2 — WinHTTP request/response — **ပြီး**

- `runtime/winhttp.rs` — `rt_winhttp_request(parts, body)` က WinHTTP entry
  point ၉ ခုကို အစဉ်လိုက် ခေါ် (default proxy, `WINHTTP_FLAG_SECURE`, status
  query, body cap 32 KiB, handle ပိတ်ခြင်း); ရလဒ်ကို `request-response`
  object အဖြစ် ပြန်; ကျလျှင် `E080`/`E081` တင်။ Cert validation ကို
  WinHTTP က ကိုင်; cert-ignore option မ ပါ။
- `backend/request_url.rs` — `check`/`check_post` က `Target` ယူ; Windows
  တွင် `https://` လက်ခံ, Linux တွင် `E177` (TLS) ဆဲ ငြင်; `parse()` ကို
  analyzer က သုံး; `connect_host()`, `target()`, `winhttp_headers(post)`။
- `backend/x86_64/gen.rs` — constant `https://` GET/POST အတွက်
  `winhttp_block` + `rt_winhttp_request`။
- `runtime/http_url.rs` — dynamic `https://` က host lookup ကျော်၍ Windows
  (`uses_request`) တွင် `hu_winhttp_prepare`/`hu_https_call`; Linux တွင်
  `hu_https_stub` (`E080`/`E081` ဆဲ)။
- စစ်: `cargo build --bin akk`; `cargo test --bin akk` 253/0;
  `cargo test --test build` 42/0; `cargo test --test native
  the_server_library_builds_a_serving_program` 1/0; `requestcheck.py` exit 0;
  example.com GET 200/`True`, httpbin POST 200/`True` (Content-Length 24,
  UTF-8 body/form), dynamic GET/POST/auth 200; local self-signed TLS server
  တွင် GET `E080`, POST `E081`, server က TLS ClientHello `0x16` လက်ခံ။
- ကျန်: N5-4 (docs — `Release.md`, `KEYWORDS_AND_FUNCTIONS.md`, `knowledge.md`
  တွင် "Windows `https` ရ၊ Linux `E177`" ဟု တိကျစွာ ရေး)။

### N5-3 — Errors နှင့် စမ်းသပ်မှုများ — **ပြီး**

- `tests/request/requestcheck.py` — self-signed TLS server (`openssl` cert၊
  port 8797၊ `TlsRecorder` က ပထမ byte မှတ်); constant
  `https://127.0.0.1:8797/a` GET `E080`၊ POST `E081`၊ server က `0x16` ကို
  နှစ်ကြိမ် လက်ခံ; Linux build က `E177` + `TLS`။ `AKK_HTTPS_URL` (default
  `https://example.com/`) URL ကို interpreter နှင့် compiled နှစ်ဖက်လုံး
  တူညီစွာ ဖတ်; ကွန်ရက် မ ရှိလျှင် မှတ်ချက်ဖြင့် ကျော်။
- `request_https_refused.akk` → `request_https.akk`; `tests/native/main.rs` က
  Windows တွင် build အောင်၊ Linux တွင် `E177` + `TLS` ဟု စစ်။
- စစ်: `cargo build --bin akk`; `cargo test --bin akk` 253/0;
  `cargo test --test build` 42/0; `cargo test --test native` 31/0
  (1199.91 s); `requestcheck.py` exit 0 (14 + 10 lines, https checks ran)။

### N5-4 — Platform စာရွက်များ — **ပြီး**

- `Release.md` — v3.1.11 အပိုင်းတွင် Windows `https` (WinHTTP၊ constant နှင့်
  run-time၊ system trust store၊ cert-ignore မ ပါ) ကို ရေး; ကန့်သတ်ချက်ပိုင်းတွင်
  Windows/Linux ကွဲမှု (Linux: `E177` + TLS / `E080`/`E081`) နှင့် WinHTTP
  body cap 32768 byte ကို ရေး။ ယခင် "`https` (constant) က `E177`" စာသား
  (v3.1.11 အပိုင်း) ကို ဖယ်။
- `KEYWORDS_AND_FUNCTIONS.md` — `request` အပိုင်းတွင် Windows WinHTTP `https`
  နှင့် Linux `E177` (TLS) / `E080`/`E081` ကို ရေး; "no TLS stack" စာသား ဖယ်။
- `src/stdlib/request/README.md` ("Compiled programs") — Windows `https` (WinHTTP၊
  system trust store၊ cert-ignore မ ပါ) နှင့် Linux `E177`/`E080`/`E081` ကို ရေး။
- `CHANGELOG.md` — 3.1.11 ၏ Added တွင် Windows WinHTTP `https` bullet ထည့်။
- `knowledge.md` — N5 အားလုံး ပြီးကြောင်း ပြင်။ `docs/ARCHITECTURE.md` တွင်
  `https`/`TLS`/`winhttp` အကြောင်း ဆန့်ကျင်စာသား မ ရှိသည်ကို စစ် (မ ပြင်)။
- စစ်ဆေးမှု: စာသား ဖတ်၍ စစ်သည် (ကုဒ် မ ပြင်သဖြင့် build/test မ လို)။
  `cargo test --test docs_collections` ကို စမ်းကြည့်ရာ `docs/COLLECTIONS.md`
  sample 15/16/20 ကြောင့် ကျသည်; sample 15/16 ကို ပြင်ပြီး `tests/docs_collections.rs`
  က `akk-build` sample ၏ error ကို built exe run ၍ စစ်အောင် တိုးချဲ့ (sample 20
  က `akk-build` သို့ ပြန်); ထို test ကို ပြန် run ၍ 2/0 အောင်။
- ကန့်သတ်ချက်: Linux executable ကို မ run ရ; docs က `E177` အပြုအမူကို
  unit test နှင့် driver build-ငြင်းဆိုမှုအပေါ် အခြေခံသည်။

- ပြဿနာ (မူလ): `https://` ကို Windows/Linux နှစ်ခုလုံးတွင် မ ထောက်ပံ့ပါ။
  Constant URL → `E177` ("TLS"); run-time URL → `E080`/`E081`။ 8I တွင်
  "ရိုးသားစွာ ငြင်းဆဲ" ဟု ဆုံးဖြတ်ထားသည်။
- ရွေးချယ်မှု (အဆင့်ကို မ စ မီ ဆုံးဖြတ်ရမည်):
  1. **Windows တစ်ဖက်တည်း:** static PE import ဖြင့် `winhttp.dll`
     (`WinHttpOpen`, `WinHttpConnect`, `WinHttpOpenRequest`,
     `WinHttpSendRequest`, `WinHttpReceiveResponse`, `WinHttpQueryHeaders`,
     `WinHttpReadData`, `WinHttpQueryDataAvailable`, `WinHttpCloseHandle`)
     ကို ခေါ်; URL ကို host/port/path/method/auth ခွဲ (ရှိပြီးသား
     `backend/request_url.rs`/`runtime/http_url.rs` ကို `https` အတွက်
     တိုးချဲ့), UTF-16 host/path (`rt_app_utf16` စသည့် helper) ဆောက်,
     response status/body ကို ရှိပြီးသား `request-response` object အဖြစ်
     ပြန်ပေး။ Windows မှာ certificate validation/proxy ကို WinHTTP က ကိုင်။
     စစ်: local TLS server (Python `ssl`, self-signed → WinHTTP cert error
     စစ်) သို့မဟုတ် အင်တာနက် `https://example.com` (flaky မ ဖြစ်အောင်
     local test ကို ဦးစားပေး; cert ignore flag ကို test-only မ ထည့်ရ).
  2. **Linux လည်း:** OpenSSL dynamic linking ကို ELF image က မ လုပ်နိုင်သဖြင့်
     raw machine code တွင် TLS 1.2/1.3 (X25519/ECDHE, AES-GCM/ChaCha20,
     SHA-256/384, cert chain validation, SNI, ALPN) ကို ရေးရမည် — အလွန်ကြီး။
     Linux ကို `E177` ငြင်းဆဲထားနိုင်သည် (platform အလိုက် ကွဲမှုကို
     စာရွက်တင် ရမည်)။
- အကြံပြုချက်: ကုဒ် အလုပ်မစ မီ ရွေးချယ်မှုကို `Step` ထဲတွင် အရင်
  ရေးမှတ်ရမည်။ Windows WinHTTP ကို ရွေးလျှင် N5-1 (runtime/imports +
  URL split), N5-2 (request/response), N5-3 (errors/tests), N5-4 (docs) ဟု
  ခွဲ။ Linux TLS ကို မ လုပ်လျှင် `Release.md`/`KEYWORDS_AND_FUNCTIONS.md`/
  `knowledge.md` တွင် "Windows `https` ရ၊ Linux `E177`" ဟု တိကျစွာ ရေး။
- စစ် (ပြီး): `tests/request/requestcheck.py` ကို HTTPS case များဖြင့်
  တိုးချဲ့ (`request_https_refused` → `request_https`);
  `cargo test --test native` 31/0၊ `--test build` 42/0၊ `--bin akk` 253/0၊
  Windows `requestcheck.py` အောင် (Linux ကို unit test ဖြင့်သာ စစ်)။

---

## လုပ်ဆောင်ပုံ (အဆင့်တိုင်းအတွက်)

1. `Step.md` (သို့မဟုတ် `Step[NEXT].md`) တွင် check ကို အရင် ရေး။
2. ကုဒ် ပြင်; ငြင်းဆိုမှု ဖယ်တိုင်း အပြုသဘော fixture ထည့်။
3. `cargo build --bin akk`; သက်ဆိုင်ရာ `cargo test --test build` /
   `--test native` / `--bin akk` / `python tests/...` စစ်။
4. Linux နှင့် ဆိုင်လျှင် WSL Kali တွင် `cargo test --test native` ကို
   အပြည့် run (8L အတိုင်း; `CARGO_TARGET_DIR=/home/Ko/akk-target`,
   PATH ကို script ဖြင့် ရှင်းရန်)။
5. `plan[NEXT].md`, `Step.md`, `Release.md`, `KEYWORDS_AND_FUNCTIONS.md`,
   `knowledge.md` ကို ကုဒ်နှင့် တစ်ပြိုင်နက် ပြင်။
6. Commit ကို အသုံးပြုသူ ခွင့်ပြုမှသာ; `knowledge.md` ကို untracked
   အတိုင်း ထား။
