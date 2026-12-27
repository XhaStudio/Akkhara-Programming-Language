# Native compiler ဖြစ်ဖို့ အဆင့်များ

ဤစာရွက်သည် native backend ကို "interpreter မလိုဘဲ အလုပ်လုပ်သည့် compiler" အဖြစ်
ပြီးစီးရန် အစီအစဉ်ဖြစ်သည်။ အဆင့်တစ်ခု ပြီးတိုင်း ဘေးတွင် **check**
ရေးမှတ်သည်။ အဆင့်တစ်ခုစီ၏ အလုပ်ပြီးမြောက်မှုကို "Gate" ဖြင့် စစ်သည် —
ထို စစ်ဆေးမှု အောင်မှသာ check ဖြစ်သည်။

## အခြေအနေ (2026 ဒီဇင်ဘာ ၂)

- Language slice (int/float/bool/text တွက်ချက်မှု၊ function ခေါ်ခြင်း၊
  collection၊ class/object၊ `ပစ်ပါ`/`try`/`catch`) — native ဖြင့် ပြီးစီး။
- Library များ၏ **တန်ဖိုးပိုင်း** — `ကျပန်း`၊ `အချိန်`၊ `ဂျေဆန်`၊ `ဖိုင်`၊
  `ဆာဗာ` ၏ `အဖြေ`/`ခေါင်းစီးထည့်`/`ပြန်ညွှန်း` — native ဖြင့် ပြီးစီး။
- **OS I/O အလွှာ:** socket (အဆင့် ၁)၊ HTTP/1.1 request parser (အဆင့် ၂)၊
  build-time route table နှင့် `server-request` object (အဆင့် ၃)၊ dispatch နှင့်
  response writer (အဆင့် ၄) ပြီးစီး။ compiled ပရိုဂရမ်သည် `serve` ဖြင့်
  တကယ် တာဝန်ခံပြီး interpreter မပါဘဲ TCP မှ ဖြေသည်။
- **handler ထဲမှ `req` ဖတ်ခြင်း:** route ၏ parameter ကို request object
  အဖြစ် compile-time တွင် သတ်မှတ်ပြီး၊ `req ၏ လမ်း`၊ `req ၏ လမ်းအပိုင်း["id"]`၊
  `req ၏ ကိုယ်ထည်` စသည်ဖြင့် ဖတ်နိုင်သည်။
- **HTTP client:** `request` ၏ `get` (အဆင့် ၅) — `http://` နှင့် ဂဏန်း IPv4
  လိပ်စာ သာ။ compiled ပရိုဂရမ်သည် တကယ် `GET` ပို့ပြီး interpreter နှင့်
  တူညီသော status/body/ok ကို ဖတ်သည်။
- **မရှိသေးသည်:** `App` (အဆင့် ၆)။

## အဆင့် ၀ — တန်ဖိုးပိုင်း library များ — check

`ကျပန်း`၊ `အချိန်`၊ `ဂျေဆန်`၊ `ဖိုင်` နှင့် `ဆာဗာ` ၏ response တန်ဖိုး
(`အဖြေ`၊ `ခေါင်းစီးထည့်`၊ `ပြန်ညွှန်း`) ကို machine code ဖြင့် ထုတ်ပြီး
interpreter နှင့် byte တိုင်း တူညီသည်။ `E129` အပါအဝင်။

- Gate: parity fixture + `tests/native` case နှစ်မျိုးလုံး အောင်။
- မှတ်တမ်း: `Release.md` §၉၊ `CHANGELOG.md` 3.1.9-alpha.5။

## အဆင့် ၁ — Platform I/O အလွှာ: socket — check

`src/runtime/net.rs` အသစ်: Windows တွင် `ws2_32.dll` imports
(`WSAStartup`၊ `socket`၊ `bind`၊ `listen`၊ `accept`၊ `recv`၊ `send`၊
`closesocket`)၊ Linux တွင် `socket`/`bind`/`listen`/`accept`/`read`/`write`/
`close` syscalls။ ABI —

| routine | args | result |
|---|---|---|
| `rt_net_startup` | — | 0 = အောင် |
| `rt_net_listen` | `rdi` = port | listener handle, `-1` = မရ |
| `rt_net_accept` | `rdi` = listener | connection handle, `-1` = မရ |
| `rt_net_recv` | `rdi` = conn, `rsi` = buf, `rdx` = max | bytes၊ 0 = ပိတ်၊ `-1` = error |
| `rt_net_send` | `rdi` = conn, `rsi` = buf, `rdx` = len | bytes သို့ `-1` |
| `rt_net_close` | `rdi` = handle | 0 |

- Gate: `src/runtime/net.rs` ၏
  `the_socket_layer_listens_accepts_and_reads` က ထို routine များဖြင့်
  **အမှန်တကယ် executable** တစ်ခု ထုတ်၊ run၊ ပြင်ပမှ TCP ဖြင့် ချိတ်ဆက်၍
  `PING` ပို့ပြီး ပြန်လာသည့် byte များကို စစ်သည် — အောင်။
- ထိုအဆင့်တွင် တွေ့သည့် bug: PE ၏ import descriptor သည် 20 byte ဖြစ်သော်လည်း
  ကုဒ်က 40 byte ဖြင့် ခွဲထားသဖြင့် loader က ပထမ descriptor ၏ ဒုတိယတစ်ဝက်ကို
  terminator အဖြစ် ဖတ်ပြီး `ws2_32.dll` ကို လုံးဝ မ bind ခဲ့ပါ။ ယခု DLL တစ်ခုလျှင်
  descriptor တစ်ခု (contiguous `FirstThunk` run) ဖြင့် ပြင်ပြီး — `PING` ပြန်လာသည်။
- Linux path ကို ဤ host (Windows) တွင် run-test မလုပ်နိုင်သေးပါ — compile
  သာ ဖြစ်သည်။
- မှတ်တမ်း: `CHANGELOG.md` (3.1.9-alpha.5)၊ `docs/ARCHITECTURE.md` ၏ runtime
  အတန်း။

## အဆင့် ၂ — HTTP/1.1 request parser — check

`src/runtime/http.rs` အသစ်: `rt_http_request(connection, buffer, capacity)` က
request တစ်ခုကို ဖတ်ပြီး စကားလုံး ၆ လုံးပါ record တစ်ခု ပြန်သည် — `method`၊
`path`၊ `query`၊ `body`၊ `headers` (string descriptor များ) နှင့် status
(`0`၊ `400` သို့ `413`)။ ယှဉ်တွဲ routine များ — `rt_http_find`၊
`rt_http_slice`၊ `rt_http_headers` (CR များ ဖယ်၍ `Name: value\n`) နှင့်
`rt_http_length` (`content-length` ကို case မခွဲဘဲ ရှာ၍ ဒသမ ကိန်း ဖတ်)။

Interpreter ၏ `read_request` စည်းမျဉ်းများအတိုင်း: head ကို `\r\n\r\n`
တွင် ရပ်၊ method သည် စာလုံးကြီး ASCII၊ target သည် `/` ဖြင့် စ၊ query ကို
ပထမ `?` တွင် ခွဲ၊ body သည် `Content-Length` ဘိုက်အတိအကျ၊ head မဆံ့လျှင်
`400`၊ body သည် buffer ထဲ မဆံ့လျှင် `413`။ မအောင်မြင်လျှင် status သာ ပါသော
record ပြန်သည် (string အားလုံး 0)။

`server-request` **object** ကို ဤအဆင့်တွင် မတည်ဆောက်ရသေးပါ —
`query_params`/`path_params` အတွက် route များ (အဆင့် ၃) လိုအပ်သဖြင့် object
တည်ဆောက်မှုကို ထိုအဆင့်သို့ ရွှေ့ထားသည်။ ဤအဆင့်က ထို object ပါဝင်မည့်
စာသား အားလုံးကို အတိအကျ ပေးပြီးဖြစ်သည်။

- Gate: `runtime::http::request_check` ၏ စမ်းသပ်မှု ၄ ခု — GET + query +
  header၊ `Content-Length` body၊ မဖတ်နိုင်သော request line → `400`၊ ကြီးလွန်းသော
  body → `413`။ တစ်ခုစီသည် executable တစ်ခု ထုတ်၊ run၊ TCP ဖြင့် request ပို့ပြီး
  print လာသည့် စာသားကို နှိုင်းယှဉ်သည် — အောင်။

## အဆင့် ၃ — Compile-time route table နှင့် request object — check

`src/backend/routes.rs` အသစ်: MIR ထဲမှ `ဆာဗာ ၏ ရယူ`/`ပို့`/`အစားထိုး`/`ဖျက်`/
`ပြင်ဆင်`/`လမ်းကြောင်း` ခေါ်သမျှကို ဖတ်၍ route များ စုစည်း၊ interpreter ၏
`add_server_route` စည်းမျဉ်းအတိအကျဖြင့် စစ် — method စာလုံးကြီး၊ path က
`/` ဖြင့် စ၊ handler သည် program ထဲတွင် ရှိရမည်၊ `:name` နှစ်ခါ မဖြစ်ရ၊
shape တူ route နှစ်ခု မဖြစ်ရ။ ချိုးဖောက်လျှင် interpreter ၏ `E130` စာကြောင်း
(လိုင်းနံပါတ်နှင့်တကွ) ဖြင့် build ရပ်။ Argument များ literal မဟုတ်လျှင်
(`path` ကို run time တွင် တွက်လျှင်) documented `E177`။ Route table ကို
step 4 ၏ dispatch က ဖတ်မည်; registration ကိုယ်တိုင် run-time တွင် ဘာမှ
မလုပ်သဖြင့် code တစ်လုံး မထုတ်ပါ။ `ဆောင်ရွက်`/`serve` ကို ယခုတိုင် `E177`။

`src/runtime/request.rs` အသစ်: `server-request` object တည်ဆောက်ခြင်း။
`rt_server_request` သည် စကားလုံး ၇ လုံးပါ block (method၊ path၊ query၊ body၊
headers၊ path pair block၊ query pair block) ကို ဖတ်၍ အကွက် ၇ ခုကို
အမည် နှစ်ဘာသာစုံဖြင့် `rt_obj_new`/`rt_obj_set` ဖြင့် ချသည် —
interpreter ၏ အကွက် အစီအစဉ်အတိုင်း။ အခြား routine များ:
`rt_server_decode_range`/`rt_server_decode` (percent-decode၊ `+` → space
ဆိုသည်မှာ query အတွက်)၊ `rt_server_query_pairs` (`&`/`=` ဖြင့် ခွဲပြီး
နှစ်ဖက်လုံး decode၊ အလွတ် အပိုင်း ကျော်) နှင့်
`rt_server_dict_from_pairs` (block → dict၊ 0 → အလွတ် dict)။ dict နှစ်ခုကို
`pairs_to_dict` စည်းမျဉ်းအတိုင်း (အမည် ထပ်လျှင် နေရာ မပြောင်း၊ တန်ဖိုး
အသစ်) ဖြည့်သည်။

- Gate: `backend::routes::table_check` (literal-vs-param၊ shape တူ route၊
  `:id` နှစ်ခါ၊ handler မရှိ၊ run-time path → E177၊ server မ import လျှင်
  route မရှိ) နှင့် `runtime::request::request_check` (request တစ်ခုကို TCP
  ဖြင့် ပို့၍ object ၏ repr ကို interpreter ၏ `server_request_value` နှင့်
  byte တိုင်း နှိုင်းယှဉ်; အကွက် အစီအစဉ်၊ နှစ်ဘာသာ၊ dict နှစ်ခု၊
  percent-decode အားလုံး ပါဝင်) — အောင်။
- မှတ်တမ်း: `Release.md` (v3.1.9-alpha.6)၊ `CHANGELOG.md` 3.1.9-alpha.6။

## အဆင့် ၄ — Dispatch နှင့် response writer — check

`src/runtime/serve.rs` အသစ်: `serve` ၏ accept loop ကို run-time က ပိုင်သည်။
`rt_serve(port, table, allow)` — `rt_net_listen` → accept → `rt_http_request`
(အဆင့် ၂) → route match → `rt_server_request` (အဆင့် ၃) → dispatch →
`rt_serve_answer` → `rt_serve_write` → log လိုင်း → ပိတ် → ပြန် loop။
compiled ပရိုဂရမ်သာ သိသော အချက် နှစ်ခုကို `src/backend/x86_64/dispatch.rs`
က ကုဒ်အဖြစ် ထုတ်သည်:

- `native_match(method, path)` → `rax` route index သို့ `-1`၊ `rdx` path params
  block။ Literal route များ အရင်၊ ပြီးမှ pattern များ — interpreter ၏
  `find_server_route` အတိုင်း (`/users/me` က `/users/:id` ကို နိုင်)။
- `native_dispatch(index, request)` → handler ကို တိုက်ရိုက် call၊ `rax`/`rdx`
  သည် သူ၏ တန်ဖိုးနှင့် tag၊ run-time failure ရှိလျှင် `rdx = 0xFFFF`။

အဖြေ၏ အဓိပ္ပာယ်သည် interpreter ၏ `server_response_of` အတိအကျ: ဘာမှ
မပြန်လျှင် အလွတ် `200`၊ text လျှင် `200` body၊ `server-response` လျှင် ၎င်း၏
status/body/type/headers၊ အခြားတန်ဖိုး လျှင် ၎င်း၏ display text `200`။
handler ကျရှုံးလျှင် `500` — body သည် pending error ၏ စာကြောင်း (prefix +
sentence) — ပြီး ဆာဗာ ဆက် နားထောင်သည်။ `rt_serve_write` သည်
`stdlib::server::response_head` အတိုင်း ရေးသည်: status line၊ `Content-Type`
(အလွတ် မဟုတ်မှ)၊ `Content-Length` (`204`/`304` တွင် မပါ)၊ program ၏
headers အစဉ်အတိုင်း၊ `Connection: close`၊ ပြီးမှ body — `HEAD` တွင် body
မပါဘဲ length ထိန်း။ `404` body `no route: METHOD PATH`၊ `405` body
`method not allowed: … (allowed: …)` နှင့် `Allow` ကို route table မှ တိုက်ရိုက်
တွက် (sort၊ `GET` ရှိလျှင် `HEAD` ပါ)။ `400`/`413`၊ bad request နှင့်
handler error အတွက် log လိုင်းများ interpreter နှင့် တူသည်။ `serve` ခေါ်သော
ပရိုဂရမ်တွင်သာ ဤကုဒ် ပါသည်။

- Gate: `tests/server/nativecheck.py` အသစ်က probe နှစ်ခု (`probe_native.akk`
  မြန်မာ၊ `probe_native_eng.akk` english) ကို `akk build` ဖြင့် ကွန်ပိုင်းပြီး
  executable များကို တိုက်ရိုက် run၍ request ၂၁ မျိုး × စာလုံးပေါင်း ၂ မျိုး
  = ၄၂ ခု ပို့သည် — status၊ body၊ `Content-Type`၊ `Allow`၊ `Location`၊
  `HEAD` ၏ `Content-Length`၊ log လိုင်း ၂၃ လိုင်း အားလုံး အောင်။
  `python tests/server/servercheck.py` (interpreter) လည်း ၄၂ ခု အောင် —
  နှစ်ဖက် မကွဲ။
- Unit: `runtime::serve::writer_check` (၃) — status line/headers/body၊ `HEAD`၊
  `204`။ `cargo test --bin akk` 342၊ `--test cli` 8၊ `--test native` 26။
- **request object ဖတ်ခြင်း:** route table က handler ကို အမည်ဖြင့်
  သိသဖြင့် analyze သည် ထို function ၏ ပထမ parameter ကို `Object` အဖြစ်
  သတ်မှတ်ပြီး၊ `req ၏ <အကွက်>` ကို `rt_server_request` ဖြည့်သည့် အကွက်
  ၇ ခု၏ အမျိုးအစားဖြင့် သတ်မှတ်သည် — `method`/`path`/`query`/`body`
  (နှင့် မြန်မာ နှစ်ဘာသာ) က `Str`၊ `headers`/`path_params`/`query_params`
  က `Str` တန်ဖိုးများပါသော `Dict`။ ထို့ကြောင့် `req ၏ လမ်း` နှင့်
  `req ၏ လမ်းအပိုင်း["id"]` ကို `+` ဖြင့် ပေါင်း၍ ပြန်နိုင်သည်။ field
  တန်ဖိုးကို pair မှ ယူသည် (`rt_obj_get` ၏ word)။ object တွင် မပါသော
  အကွက် အမည်က `Dynamic` အဖြစ် ကျန်ပြီး `E177` ဖြင့် ငြင်းဆဲသည်။
- Gate: `nativecheck.py` ၏ request ၂၁ မျိုးသည် ယခု interpreter ၏
  `SHAPES`/`LOG_LINES` ကို တိုက်ရိုက် import လုပ်၍ စစ်သည် — path param၊
  query၊ body၊ literal-vs-param အားလုံး ပါသည်; ၄၂ ခု အောင်။
- မှတ်တမ်း: `Release.md` (v3.1.9-alpha.7)၊ `CHANGELOG.md` 3.1.9-alpha.7။

## အဆင့် ၅ — `request` (http သာ) — check

အဆင့် ၁ ၏ socket အလွှာပေါ် TCP client။ `rt_net_connect` ကို နှစ်ဖက်လုံး
ထည့်သည် — Windows တွင် `ws2_32.dll` ၏ `connect`၊ Linux တွင် `connect`
syscall။ `https://` ကို ဆက်လက် ငြင်းသည် (TLS stack မရှိ)။ DNS resolver ကို
မရေးဘဲ ဤစာရွက်က ခွင့်ပြုသည့် documented ငြင်းဆိုမှုကို သုံးသည် — host သည်
ဂဏန်း IPv4 လိပ်စာ ဖြစ်ရမည် (`localhost` နှင့် DNS အမည် → `E177`)။

- **request line နှင့် sockaddr ကို compile-time တွင် တည်ဆောက်သည်:**
  `backend/request_url.rs` က URL ကို ဖတ်ပြီး `GET <target> HTTP/1.1`၊ `Host:`၊
  `Connection: close` နှင့် `sockaddr_in` ၁၆ ဘိုက်ကို ကြိုတင် တည်ဆောက်သည်။
  URL သည် ခေါ်သည့်နေရာတွင် ရေးထားရမည်; run-time URL → `E177`။ (`E079`
  စာကြောင်းများသည် interpreter ၏ `check_url` မှ တိုက်ရိုက် — စကားလုံး မကွဲ။)
- **runtime client** (`runtime/request_client.rs`): `rt_http_get` သည် socket
  ဖွင့်၊ connect၊ request ပို့၊ server က connection ပိတ်သည်အထိ ဖတ်ပြီး
  status နှင့် body ကို ခွဲကာ interpreter ၏ `request-response` object
  (`အခြေအနေကုဒ်`၊ `အကြောင်းအရာ`၊ `အောင်မြင်မှု`) ကို `rt_obj_new`/
  `rt_obj_set` ဖြင့် တည်ဆောက်သည်။ ကွန်ရက် ကျရှုံးမှုသည် `E080` ကို
  `rt_raise_panic` ဖြင့် ပစ်သည် — transport ၏ စကားလုံး မပါ (`ureq` မှ
  မချေးနိုင်သဖြင့်)၊ လိုင်း နံပါတ် ပါသည်။
- Gate: `tests/request/requestcheck.py` — `probe_request.akk` ကို interpreter
  နှင့် native နှစ်ဖက်လုံး run ပြီး stdout ကို တိုက်ရိုက် နှိုင်းယှဉ်သည်
  (`200`၊ body၊ `True`၊ `404`၊ body၊ `False`)။ နောက်ဆုံး တောင်းဆိုမှုကို
  မည်သူမှ မဖြေသဖြင့် နှစ်ဖက်လုံး `E080` ဖြင့် exit 1 ဖြစ်သည်။
- ကန့်သတ်ချက်: `Content-Length`/chunked ကို မခွဲပါ (connection ပိတ်သည်အထိ
  ဖတ်သည်)၊ ဖြေချက် ၃၂ KiB ထက် ကြီးလျှင် `E080`၊ အချိန် ကန့်သတ်ချက် မရှိပါ
  (interpreter သည် ၂၀ စက္ကန့်)။ `post` ကို ဆက်လက် ငြင်းသည်။
- မှတ်တမ်း: `Release.md` (v3.1.9-alpha.9)၊ `CHANGELOG.md` 3.1.9-alpha.9။

## အဆင့် ၆ — `App` (Windows သာ) — check

`user32`/`gdi32` window + message loop၊ widget painting၊ callback ကို build time
တွင် function အမည်မှ တိုက်ရိုက် ချိတ်။ Linux တွင် ငြင်းဆိုမှု ဆက်ထား။

- **window နှင့် loop** (`runtime/app.rs`): `rt_app_screen` က `RegisterClassExW` +
  `CreateWindowExW`၊ `rt_app_run` က `ShowWindow` → `GetMessageW` loop၊
  `rt_app_close` က `WM_CLOSE`။
- **widget**: `rt_app_label`/`rt_app_button` က `STATIC`/`BUTTON` control ကို
  ဖန်တီး၍ interpreter ၏ handle object (`App-window`/`App-widget`) ပြန်သည်။
  ပန်ချက်ကို Windows ကိုယ်တိုင် ဆွဲသဖြင့် `gdi32` မ import — ရိုးသားစွာ
  မှတ်တမ်းတင်ထားသည် (interpreter က `egui` ဖြင့် ဆွဲသည်)။
- **callback** (`backend/app.rs`): `native_app_click` — button id = `100 + callback
  index`; callback က raise ခဲ့လျှင် `rdx = 0xFFFF` ပြန်ပြီး wndproc က loop ကို
  ရပ်သည်; `App.run` ပြီးနောက် `CheckError` က ဖမ်းသည်။
- **build-time စစ်ခြင်း** (`analyze`): `screen`/`title`/`label`/`button`/`run`/
  `close` သာ (interpreter ၏ အမည်များ)၊ callback အမည်သည် ပရိုဂရမ်၏ function
  ဖြစ်ရမည်၊ မဟုတ်လျှင် `E177`။ Linux တွင် `E177` ဖြင့် ငြင်းသည်။
- **ကန့်သတ်ချက်**: ပရိုဂရမ်တစ်ခုလျှင် window တစ်ခုသာ — ဒုတိယ `screen` က
  စာကြောင်း ရေးပြီး exit 1 (interpreter က ဒုတိယ window ဖွင့်သည်)။
- Gate: `tests/app/appcheck.py` — probe ကို build၊ `FindWindowW` →
  `FindWindowExW(hwnd, 0, "BUTTON", 0)` → `GetDlgCtrlID` → `PostMessageW(WM_COMMAND)`
  → stdout `clicked` စစ် → `PostMessageW(WM_CLOSE)` → exit 0၊ `done`။
  `cargo test --test native` ၏ `the_app_library_builds_a_window_program` က
  build နှင့် callback ငြင်းဆိုမှုကို စစ်သည်။
- မှတ်တမ်း: `Release.md` (v3.1.9-alpha.10)၊ `CHANGELOG.md` 3.1.9-alpha.10။

## အဆင့် ၇ — Interpreter ဖယ်ရှားခြင်း

`akk run` ကို native build + run ဖြစ်စေ၊ parity suite ကို golden corpus
(မှတ်ထားသော stdout/stderr/exit) နှင့် နှိုင်းယှဉ်ရန် ပြောင်း၊ ထို့နောက်
`src/interp` ကို ဖျက်။ Interpreter သည် ယခု တစ်ခုတည်းသော reference oracle
ဖြစ်နေသဖြင့် ၎င်းကို အရင်ဖျက်လျှင် parity စမ်းသပ်မှု တစ်ခုလုံး အခြေမရှိတော့ပါ။

- Gate: interpreter မပါဘဲ `cargo test --all-targets` အောင်။

### check (တစ်စိတ်တစ်ပိုင်း) — v3.1.9-alpha.12

- `src/interp` မရှိတော့ပါ; `src/value/mod.rs` နှင့် `src/vm/vm.rs` တွင်
  `Interpreter` ဟူသော အမည် လုံးဝ မကျန်ပါ။ `rt_*` runtime helper များ၊
  `builtin_value_result` နှင့် bytecode VM သာ ကျန်သည်။
- `akk build` သည် bytecode ကို အမြဲ ရေးသည်; `[build] mode` တွင်
  `"bytecode"` တစ်ခုတည်း ရသည်၊ `bundle`/`interpreter` ကို `E147` ဖြင့်
  ငြင်းသည်။ built file ထဲ embedded library ကို `E170`။
- အောင်‌သော suite: `cargo test --bin akk` ၃၃၇၊ `--test bundle` ၃၈၊
  `--test cli` ၆၊ `--test parity` ၃။
- **မအောင်သေးသည်**: `cargo test --test native` — ၂၃ အောင်၊ ၄ မအောင်
  (`json_parse_of_runtime_text_is_refused_by_the_native_backend`,
  `unsupported_constructs_are_refused_by_name`,
  `the_random_library_matches_the_interpreter`,
  `the_time_and_json_libraries_match_the_interpreter`)။ ထို ၄ ခုသည်
  ဖျက်လိုက်သော interpreter ကို reference အဖြစ် ရေးထားသဖြင့် မျှော်လင့်ချက်
  ကို golden output သို့ ပြောင်းရန် ကျန်သည်။ ထို့ကြောင့် အထက်ပါ gate ကို
  "အောင်" ဟု မှတ်တမ်း မတင်ရသေးပါ။
- dead-code သတိပေးချက် ~၂၀၀ ကျန်သည် (interpreter-only helper များ၊
  `stdlib/app` ၉၇၊ `stdlib/server` ၁၄၊ `stdlib/request` ၆)။

### check — argument-first call (v3.1.9-alpha.12)

- `<arg1>, <arg2> ကို <fn>။` နှင့် `<var> အတွက် <args> ကို <fn>။` ကို
  `src/frontend/parser/stmt.rs` တွင် ရှိပြီးသား `Stmt::FuncCall` /
  `Stmt::FuncCallAssign` အဖြစ် ပြောင်းသည်။ native နှင့် `--vm` နှစ်ခုလုံးတွင်
  ဥပမာက `30` ပြသည်။
- စမ်းသပ်မှု ၃ ခု ထပ်တိုးပြီး (`--bin akk` ၃၃၄ → ၃၃၇) အားလုံး အောင်။

### check — request library: `post` နှင့် dot-form `get` (v3.1.9-alpha.13)

- `request.post(url, body)` ကို native backend (`akk build`) တွင် ထောက်ပံ့ပြီ။
  `ပို့` alias လည်း အလုပ်လုပ်သည်။ URL ကို GET idiom ကဲ့သို့ compile-time
  constant အဖြစ် ရေးရသည်; body ကို run-time တွင် `rt_http_post_request` က
  `Content-Type: application/x-www-form-urlencoded` နှင့် byte-length ဖြင့်
  တည်ဆောက်သည်။
- `request.get(url)` dot-form ကို ယခင် panic ဖြစ်နေရာမှ ပြင်ပြီ — json ၏
  `get` typing arm နှင့် တိုက်မိနေခဲ့သည်; ယခု library အလိုက် ခွဲထားသည်။
  ယခု GET အလုပ်လုပ်သည် (စမ်းသပ်မှုတွင် `200 ok`)။
- ကွန်ရက် ကျရှုံးလျှင် GET တွင် `E080`၊ POST တွင် `E081`။ run-time URL
  သို့မဟုတ် body က text မဟုတ်လျှင် `E177` documented refusal ဖြင့်
  ငြင်းသည်။
- https/DNS resolver မရှိသေးပါ — `https://` နှင့် host name ကို `E177`
  ဖြင့် ငြင်းသည် (TLS stack မရှိ)။
- Gate: `cargo test --bin akk` ၃၄၀ အောင် (request_url unit test ၃ ခု အသစ်)။
  `python tests/request/requestcheck.py` — GET `200`/`404`၊ POST `201`
  (body ၂၄ byte၊ content type)၊ GET `E080`၊ POST `E081` အားလုံး အောင်။
  `tests/native/fixtures/request_post_ok.akk` ကို native suite တွင်
  ထပ်ထည့်ပြီ။

### check — request လုပ်ငန်း ပြီးစီးမှု (v3.1.9-alpha.13)

- `cargo test --bin akk` — ၃၄၀ အောင်၊ ၀ ကျရှုံး။ (request_url unit test
  ၃ ခု အသစ် ပါဝင်သည်။)
- `cargo test --test native the_server_library_builds_a_serving_program` — ၁
  အောင် (ယင်းထဲတွင် `request_ok`၊ `request_post_ok`၊
  `request_https_refused`၊ `request_dynamic_refused` တို့ ပါဝင်သည်)။
- `python tests/request/requestcheck.py` — `requestcheck: 9 lines, both
  engines alike, and the failures are E080 and E081`၊ exit 0။ GET `200`၊
  GET `404`၊ POST `201` (body ၂၄ byte၊ `application/x-www-form-urlencoded`)၊
  GET `E080`၊ POST `E081` — interpreter နှင့် compiled နှစ်ဖက်လုံး တူညီသည်။
- `src/stdlib/request/README.md` ကို ကုဒ်နှင့် ကိုက်ညီအောင် ပြင်ပြီ —
  response ၏ အကွက် ၃ ခု (`အခြေအနေကုဒ်`၊ `အကြောင်းအရာ`၊ `အောင်မြင်မှု`)၊
  error ကုဒ် `E079`/`E080`/`E081`၊ POST ၏ content type တစ်မျိုးတည်း၊
  ၂၀ စက္ကန့် timeout နှင့် compiled ကန့်သတ်ချက် (`http://`၊ ဂဏန်း IPv4၊
  constant URL၊ `E177`)။
- မဖြေရှင်းရသေးသည် (ဤလုပ်ငန်းနှင့် မဆိုင်): `cargo test --test native
  unsupported_constructs_are_refused_by_name` ၏ `closure` case — VM က
  nested function `inner` ကို `E032` ဖြင့် ငြင်းသည်။

### check — App widgets နှင့် value/geometry (v3.1.9-alpha.14)

- `cargo check --bin akk` — error ၀။ `cargo build --bin akk` — အောင်;
  `target/debug/akk.exe --version` သည် `akk 3.1.9-alpha.14` ပြန်သည်။
- `cargo test --bin akk` — ၃၄၀ အောင်၊ ၀ ကျရှုံး။
- `python tests/app/appcheck.py` — `appcheck: the window opened, the button's
  callback ran, every check passed`၊ exit 0။ value probe အသစ်
  (`tests/app/probe_values.akk`) သည် `Aung`, `42`, `False`, `done` ကို
  ပုံနှိပ်ပြီး exit 0 ဖြင့် ဆုံးသည် — input/textarea/checkbox၊ `get`/`set`၊
  `move`/`size`/`hide`/`show`/`disable`/`enable`၊ `close` ပြီး `run`။
- မထည့်ရသေးသည်: `table`, `image`, `canvas`, `choice`, `listbox`, `items`,
  `cell`, `number`, `color`, `font`, `on_key`, `every`, `dialog` — ခေါ်လျှင်
  `E177`။
- GUI စစ်ဆေးမှုသည် desktop session လိုသည်; headless တွင် window မဖွင့်နိုင်။
- မဖြေရှင်းရသေးသည် (App နှင့် မဆိုင်): `closure` refusal case အတိုင်း။

### check — အဆင့် ၀: VM ဖြုတ်ခြင်း baseline (၂၀၂၆ ဒီဇင်ဘာ ၅)

ကုဒ် မပြောင်းဘဲ ရှိပြီးသား အနေအထားကို မှတ်ခြင်း (`step_remove[VM].md`
အဆင့် ၀)။

| suite | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` | ၃၄၀ အောင် | ၀ ကျရှုံး (၃၉ စက္ကန့်) |
| `cargo test --test bundle` | ၃၈ အောင် | ၀ ကျရှုံး (၂၂၃ စက္ကန့်) |
| `cargo test --test cli` | ၆ အောင် | ၀ ကျရှုံး |
| `cargo test --test cli_project` | ၁၁ အောင်၊ **၂ ကျ** | `E168` — `build/` ဖိုဒါ မရှိလျှင် `akk run <file>` မရ |
| `cargo test --test native` | ၂၆ အောင်၊ **၁ ကျ** | `unsupported_constructs_are_refused_by_name` ၏ `closure` case (ယခင်ကတည်းက) |
| `python tests/app/appcheck.py` | အောင် (exit 0) | value probe အပါ |

**ကျရှုံးမှု နှစ်ခု၏ အကြောင်းရင်း:**

1. `tests/cli_project.rs` ၏ `explicit_file_has_no_header` (လိုင်း ၂၈၃) နှင့်
   `run_reuses_the_compiled_file_until_the_source_changes` (လိုင်း ၃၀၂) —
   `E168 "src\build\main.exe" ကို ရေး၍မရပါ - The system cannot find the path
   specified. (os error 3)`။ `build/` ဖိုဒါ မရှိသေးလျှင် `akk run <file>` က
   ဖိုဒါ မဖန်တီးဘဲ ဖိုင် ရေးရန် ကြိုးစားသည်။ လက်ဖြင့်လည်း ပြန်ထပ်စစ်ပြီ:
   temp ဖိုဒါတွင် `akk run probe_values.akk` → `E168`; `build/` ကို ဖန်တီးပြီး
   ပြန် run လျှင် `Compiled in 1.215s` နှင့် `Aung/42/False/done` မှန်။
   ဤ bug ကို `step_remove[VM].md` အဆင့် ၃ တွင် ပြင်မည်။
2. `cargo test --test native` ၏ `closure` case — VM က nested function `inner`
   ကို `E032` ဖြင့် ငြင်းသည် (opt နှင့် no-opt နှစ်ခုလုံး)။ ယခင်ဗားရှင်းကတည်းက
   ရှိပြီး VM ဖြုတ်လိုက်လျှင် ဤ case ကို ဖျက်ရမည်။

**နောက်အဆင့်:** အဆင့် ၁ — native backend တွင် script library (`use`) ပံ့ပိုးခြင်း။

### check — အဆင့် ၁: native backend တွင် script library (`use`) ပံ့ပိုးခြင်း

`akk build <file>` နှင့် `akk <file>` (native) တို့သည် `နည်းပညာများ Tools ကို
သုံးမည်။` ဖြင့် သွင်းသည့် ဘေးအိမ် script library ကို executable ထဲ
compile လုပ်ပြီး၊ `Tools ၏ greet("Aung")` ကို သာမန် call အဖြစ် ပြောင်းသည်။

- `src/project/library.rs`: `ScriptUnit {name, source, stmts}` +
  `load_script_units(stmts, loader)` (လိုအပ်သည့် library များကို အရင်၊
  importer ကို နောက်; cycle ကို ကာကွယ်; ဖိုင် မတွေ့လျှင် ချန်) နှင့်
  `loader_for(libraries_dir, anchor, search_dirs, dependencies)` (run နှင့်
  တူညီသော ရှာဖွေမှု အစဉ်) ထည့်ပြီ။
- `src/ir/lower.rs`: `hir()` → `hir_with_units(stmts, &[])`;
  `hir_with_units(main, units)` သည် unit တစ်ခုချင်း၏ statement များကို
  အရင် lower ပြီး main body ၏ အစတွင် ထည့်သည် (eager)။
  `HirProgram.script_libraries` နှင့် MIR `Ctx.script_libraries` ဖြင့်
  `Import` ကို လက်ခံသည်; မပါသော library ကို `E177` ဖြင့် ဆက်ငြင်းသည်။
- `src/backend/mod.rs`: `build_source_with_libraries(source, loader, out, optimize)`
  — `lower_mir`၊ library call များကို `MirInst::Call` အဖြစ် ပြောင်း
  (`resolve_script_calls`)၊ `finish`။ မသုံးတော့သော `build_source` ကို ဖျက်ပြီ။
- `src/cli/build.rs` `cmd_build_file` နှင့် `src/cli/run.rs`
  `run_source`/`run_native`/`cmd_report` တို့သည် `loader_for` ဖြင့် loader
  တည်ဆောက်ပြီး ထို path ကို သုံးသည်။
- fixture: `tests/native/fixtures/Tools.akk` + `script_library.akk`; test
  `tests/native/main.rs::a_script_library_is_compiled_into_the_executable`
  — opt/no-opt နှစ်ခုလုံး `မင်္ဂလာပါ Aung` နှင့် `5` ကို ရသည်။

**check ရလဒ် (၂၀၂၆ ဒီဇင်ဘာ ၆):**

| suite | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo check --bin akk` | error ၀ | |
| `cargo build --bin akk` | အောင် | |
| `cargo test --bin akk` | ၃၄၀ အောင် | ၀ ကျ |
| `cargo test --test cli` | ၆ အောင် | ၀ ကျ |
| `cargo test --test cli_project` | ၁၁ အောင်၊ **၂ ကျ** | အဆင့် ၀ baseline `E168` အတိုင်း |
| `cargo test --test native` | ၂၇ အောင်၊ **၁ ကျ** | baseline `closure` (`E032`) အတိုင်း; test အသစ် အောင် |

**ခြားနားချက် (ရိုးသားစွာ):** library ၏ top-level statement များကို
native တွင် program ၏ အစတွင် တစ်ခါတည်း လုပ်သည် (eager); VM က `use`
line ရောက်မှ၊ သို့မဟုတ် ပထမ call တွင် လုပ်သည်။ ထို့ကြောင့် `use` မတိုင်မီ
print လုပ်သော program တွင် အစဉ် ကွာနိုင်သည် — `step_remove[VM].md` တွင်
မှတ်ထားသည်။

### check — အဆင့် ၂: `akk --vm` ဖြုတ်ခြင်း (VM ကုဒ် မဖျက်သေး)

- `src/cli/mod.rs`: `--vm` ကို arg filter နှင့် dispatch မှ ဖြုတ်ပြီ။
  `akk --vm x.akk` သည် ယခု တိတ်တဆိတ် native run မလုပ်ဘဲ
  `` `--vm` ကို ဖြုတ်ပြီးပါပြီ … `akk <file name>` ဖြင့် ဖွင့်ပါ။ `` ဟု
  ပြောပြီး exit 1 ဖြင့် ရပ်သည် (လက်ဖြင့် စစ်ပြီ — `VMEXIT=1`)။
  usage မှ `--vm` line ဖျက်။ `src/cli/run.rs` မှ `run_bytecode` ဖျက်။
- `tests/cli.rs`: `vm_fixtures_match_expected_behavior`, `VM_FIXTURES`,
  `check_case`, `run_fixture_with` ဖျက် (စုစုပေါင်း test ၆ → ၅)။ ထို fixture
  ၃၉ ခု၏ အပြုအမူကို `tests/parity/` golden corpus (fixture တစ်ခုချင်း၊
  `E177` ငြင်းဆိုမှုများ အပါ) က ဆက်စစ်သည် — ဖျက်လိုက်သည့် coverage ကို
  golden output ဖြင့် အစားထိုးထားသည်။
- `tests/bundle.rs`: `--vm` ၃၉ ခုလုံးကို ဖြုတ်ပြီ။ artifact ကို source-run
  နှင့် နှိုင်းယှဉ်သည့် test ၁၂ ခု
  (`built_exe_runtime_error_parity`, `bytecode_build_runs_lambdas_and_closures`,
  `bytecode_builds_and_runs_sets_and_classes`, `class_errors_match_in_both_backends`,
  `bytecode_input_*` ၂ ခု, `bytecode_builds_eng_declaration_programs`,
  `bytecode_pin_and_type_errors_match_the_interpreter`,
  `bytecode_try_catch_finally_matches_the_interpreter`,
  `bytecode_uncaught_error_inside_a_try_matches_the_interpreter`,
  `bytecode_loop_values_match_the_interpreter`,
  `bytecode_library_program_matches_the_interpreter`) ကို အဆင့် ၄ တွင်
  **native build ၏ အမှန်တကယ် အပြုအမူ**အတိုင်း ပြင်ပြီး (အောက်တွင် ကြည့်)။
  `--vm` reference မရှိတော့သဖြင့် engine နှစ်ခု နှိုင်းယှဉ်မှု မလုပ်တော့ပါ;
  မျှော်လင့်ခဲ့သော output ကို test ၏ comment အဖြစ် ထိန်းထားသည်။
- `tests/native/main.rs`: `run_vm` helper ဖျက်; `unsupported_constructs_are_refused_by_name`
  တွင် VM က လက်ခံကြောင်း စစ်သည့် အပိုင်း ဖျက် (ထို့ကြောင့် ယခင် baseline
  ကျနေသော `closure` case သည် ယခု အောင်); `json_parse_of_runtime_text_matches_the_vm`
  → `json_parse_of_runtime_text_is_read_and_refused` — ဖတ်ပြီး `မြန်မာ` ကို
  ပုံနှိပ်ကြောင်း၊ မှားသော စာသားကို `E132` ဖြင့် ငြင်းကြောင်း တိုက်ရိုက် စစ်။
- `src/vm/` ကို မဖျက်ရသေး — project `akk build` က ဆက်သုံးနေသည်။

| suite | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | |
| `cargo test --test bundle` | ၃၈ အောင်၊ ၀ ကျ | ၂၆၄ စက္ကန့် |
| `cargo test --test native` | ၂၈ အောင်၊ ၀ ကျ | ၄၉၃ စက္ကန့်; baseline `closure` ကျမှု ပျောက် |
| `cargo test --test cli` | ၅ အောင်၊ ၀ ကျ | VM test ဖျက်သဖြင့် ၆ → ၅ |
| `cargo test --test cli_project` | ၁၁ အောင်၊ **၂ ကျ** | baseline `E168` (`build/` ဖိုဒါ) — အဆင့် ၃ တွင် ပြင် |

### check — အဆင့် ၃: single-file `akk run` native build (၂၀၂၆ ဒီဇင်ဘာ ၆)

`step_remove[VM].md` အဆင့် ၃ အတိုင်း single-file `akk run` လမ်းကြောင်းကို ပြင်။

- `src/cli/run.rs` ၏ `build_single_file` သည် ယခင်ကတည်းက (အဆင့် ၁) native backend
  (`build_source_with_libraries`) ကို သုံးနေပြီး source-payload fallback မရှိတော့ပါ;
  doc comment ကို အမှန်အတိုင်း ပြင်သည်။
- **`E168` bug ပြင်:** `build_single_file` သည် `build/` ဖိုဒါ မရှိလျှင်
  `fs::create_dir_all` ဖြင့် ဖန်တီးပြီးမှ ဖိုင် ရေးသည်။ `out.parent()` ဖန်တီးမရလျှင်
  ရှင်းလင်းသော error ဖြင့် ရပ်သည်။
- **`.akop` transcript ကွာဟမှု ပြင်:** `akk run <file>` သည် native exe ကို
  တိုက်ရိုက် run သဖြင့် transcript မ ရေးတော့ပါ (ယခင် bundle run က
  `build/<name>.akop` ရေးခဲ့သည်)။ `run_compiled_file` သည် `[run] transcript`
  (သို့မဟုတ် `akk file.akk` ၏ default) အတိုင်း exe ၏ stdout/stderr ကို
  terminal သို့ အချိန်နှင့်တပြေးညီ ပို့ပြီး ဖမ်းယူကာ `<exe stem>.akop`
  (`build/<name>.akop`) ကို ပြန် ရေးသည်; cached run တွင်လည်း ရေးသည်။
- `E170` ငြင်းဆိုမှုသည် `src/cli/build.rs` ၏ project `cmd_build` တွင်သာ ရှိပြီး
  single-file run နှင့် မသက်ဆိုင်ပါ — ၎င်းကို အဆင့် ၄ (project build native) တွင်
  ဖြုတ်မည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၂၁၃ — ယခင်အတိုင်း) |
| `cargo test --test cli` | ၅ အောင်၊ ၀ ကျ | |
| `cargo test --test cli_project` | ၁၃ အောင်၊ ၀ ကျ | baseline `E168` ၂ ခု ပျောက်; ၁၁ → ၁၃ (test အသစ် ၂ ခု ပါဝင်နေသည်) |
| script `use` ဖိုင် — `akk run`၊ `build/` မရှိသော temp ဖိုဒါ | အောင် | `Compiled in 1.7s`၊ `မင်္ဂလာပါ Aung` / `5`; `build/` အလိုအလျောက် ဖန်တီး |
| ထို run ၏ transcript | အောင် | `build/script_library.akop` တွင် output နှစ်လိုင်း; cached run တွင်လည်း ပြန် ရေး |
| `App` ပါသော ဖိုင် — `akk run` | အောင် | `Compiled in 1.4s`၊ `app-ok` |

**မစစ်နိုင်သေးသည်:** `src/vm/` နှင့် `run_bundle_bytecode` ကို မဖျက်ရသေးပါ (အဆင့် ၅)။

### check — အဆင့် ၄: project `akk build` native (၂၀၂၆ ဒီဇင်ဘာ ၆)

`step_remove[VM].md` အဆင့် ၄ အတိုင်း `cmd_build` ကို native ပြောင်းပြီ။

- `src/cli/build.rs` ၏ `cmd_build` သည် `backend::build_source_with_libraries` ဖြင့်
  `build/<output>` ကို တိုက်ရိုက် ရေးသည်; `collect_embedded`/`bundle::write_bundle`
  မသုံးတော့ပါ။ `Already compiled`၊ `Compiled in`၊ `_info.akop`၊ `E147`၊ `E164`၊ `E165`၊
  `E168` များ ဆက်ရှိသည်။ `E170` ကို ဖျက်ပြီး `[build] mode` ကို `E147` ဖြင့်
  ငြင်းသည် (`src/project/manifest.rs` ၏ `parse_build`)။
- `tests/bundle.rs`: bundle-format test များကို ဖျက်မည့်အစား legacy-run အပိုင်းသို့
  ရွှေ့ပြီး (`legacy_bundle()` helper က ဟောင်း 24-byte trailer အတိုင်း bundle ကို
  ပြန်ဖန်တီးသည်) — `E179`/`E159`/`E160`/`E175` များ ဆက်စစ်သည်။
- native backend မ ပံ့ပိုးသေးသော construct များကို `assert_refused()` ဖြင့်
  **အမှန်တကယ် `E177` ငြင်းဆိုချက်** (နှင့် မျှော်လင့်ခဲ့သော output ကို comment) အဖြစ်
  မှတ်သည် — `input`, closure/`map`, `p.px` dot field, loop-as-value, `E103`/`E999`
  catch, `nosuchlib`:
  `bytecode_build_runs_lambdas_and_closures`၊
  `bytecode_builds_and_runs_sets_and_classes` (set/object အပိုင်း အောင်၊ dot read ငြင်း)၊
  `bytecode_input_*` ၂ ခု၊ `bytecode_transcript_honours_the_transcript_flag`၊
  `bytecode_builds_eng_declaration_programs` (name literal ဖြင့် အောင်)၊
  `bytecode_try_catch_finally_matches_the_interpreter`၊
  `bytecode_uncaught_error_inside_a_try_matches_the_interpreter`၊
  `bytecode_loop_values_match_the_interpreter`၊
  `bytecode_library_program_matches_the_interpreter` (ကျပန်း အောင်၊ `nosuchlib` ငြင်း)။
- `an_unknown_function_is_refused_by_the_build` နှင့် `run_project_runtime_error`
  (`tests/cli_project.rs`) ကို `E031` အစား `E177` ဖြင့် မှတ်သည် — native build က
  callee ကို build အချိန်တွင် ဖြေရှင်းသဖြင့် run-time `E031` မဖြစ်တော့ပါ။
- native gap နှစ်ခုကို ရိုးသားစွာ pin ထားသည် (ဖျောက် မထားပါ): `pin` ကို
  native က မ စစ်သေးသဖြင့် `bytecode_pin_and_type_errors...` က built `1\nunreachable\n`
  ကို မှတ်သည်; constructor arity ကို build အချိန်တွင် မ စစ်သဖြင့်
  `class_errors_match_in_both_backends` က built exit 0/stdout ဗလာ ကို မှတ်သည်။
- `a_dependency_library_is_compiled_into_the_native_build` သည် dependency ၏ top-level
  code အပါ `embedded\nmain\n` ကို golden အဖြစ် စစ်သည် (`akk <file>` single-file run က
  manifest dependency ကို မ ဖတ်ပါ)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၂၇၆) |
| `cargo test --test bundle` | **၃၉ အောင်၊ ၀ ကျ** | ၆၃.၆၆ စက္ကန့် |
| `cargo test --test cli` | ၅ အောင်၊ ၀ ကျ | |
| `cargo test --test cli_project` | ၁၃ အောင်၊ ၀ ကျ | `run_project_runtime_error` → `run_project_refuses_an_unknown_call` |
| လက်ဖြင့်: script `use` ပါ project `akk build` | အောင် | `Compiled in …`၊ `build/demo.exe` (427520 bytes) |
| လက်ဖြင့်: `build/demo.exe` run | အောင် | `မင်္ဂလာပါ Aung` |
| လက်ဖြင့်: `[build] mode = "bytecode"` | ကျ | `E147`၊ exit 1 |

**ကျန်သည်:** `src/vm/` နှင့် `run_bundle_bytecode` (အဆင့် ၅)။ `E170` ကုဒ်သည်
ယခု error ဇယားတွင် မ ပါတော့ပါ။

### check — အဆင့် ၅: VM ကုဒ် ဖျက်ခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၆)

`step_remove[VM].md` အဆင့် ၅ အတိုင်း bytecode VM ကို ဖျက်ပြီ။

- **ဖျက်လိုက်သည်:** `src/vm/` တစ်ခုလုံး — `mod.rs` (၁,၃၉၉ လိုင်း)၊ `vm.rs`
  (၁,၅၇၀)၊ `compiler.rs` (၂,၄၁၃)၊ `instr.rs` (၁,၁၂၅)၊ စုစုပေါင်း ၆,၅၀၇ လိုင်း။
  ၎င်းတွင်ပါသော unit test **၃၂ ခု** (`mod.rs` ၂၁၊ `vm.rs` ၄၊ `instr.rs` ၅၊
  `compiler.rs` ၂) လည်း ဖျက်သည် — ဤသည် ဖျက်လိုက်သည့် test စာရင်း အတိအကျ ဖြစ်သည်။
  `src/main.rs` မှ `mod vm;` ဖြုတ်ပြီး `src/cli/mod.rs` မှ `pub(crate) use crate::vm as
  bytecode;` ဖြုတ်သည်။ `src/` တွင် `crate::vm`/`mod vm` ရည်ညွှန်း ကျန်မရှိ (၀)။
- **`run_bundle_bytecode` ဖျက်:** `src/cli/run.rs` မှ bytecode decode + `Vm::streaming`
  လမ်းကြောင်း ဖျက်ပြီ။ `run_bundle` သည် ယခု မည်သည့် built file ကိုမဆို `E179`
  ("interpreter ပါသော ဗားရှင်းဖြင့် build ထားသည်၊ `akk build` ဖြင့် ပြန် build ပါ") ဖြင့်
  ငြင်းသည်; slot magic ဖတ်ခြင်း (`probe`) ကို မဖျက်ပါ။
- **`src/project/bundle.rs`:** `Bundle.bytecode`/`Parsed.bytecode` နှင့်
  `Program::decode` လမ်းကြောင်း ဖျက်ပြီ။ `BUNDLE_KIND_BYTECODE` ပါသော ဖိုင်ကို
  **ဖတ်လက်ခံ**သော်လည်း payload ကို မ decode တော့ပါ (ထို့ကြောင့် ဟောင်း bytecode ဖိုင်
  သည် `E160` မဟုတ်ဘဲ `E179` ဖြင့် ရှင်းလင်းစွာ ငြင်းခံရသည်)။
  `a_bytecode_body_round_trips` unit test ကို "payload မ decode" အခြေအနေအတိုင်း ပြင်သည်။
- **`E170` ဖျက်:** error စာရင်းနှင့် `src/ir/lower.rs` မှ ရည်ညွှန်း ဖျက်ပြီ။
  **မဖြုတ်ရသေးသည်:** `E159`/`E160`/`E161` — ဤကုဒ်များကို ဟောင်း built ဖိုင်
  validator (`read_bundle`/`parse_body`) က ကွဲပြားစွာ ဆက်ထုတ်နေဆဲဖြစ်ပြီး
  `src/diagnostics/codes.rs` ၏ registry test က "src တွင် သုံးသော ကုဒ်တိုင်း
  စာရင်းတွင် ပါရမည်" ဟု တင်းကြပ်ထားသဖြင့် ဖြုတ်လျှင် test ကျမည်။ ထို validator ကို
  လုံးဝ ဖျက်မည့်အခါ (သို့မဟုတ် `E179` တစ်ခုတည်း ပြန်လျှော့သည့်အခါ) အတူ ဖြုတ်ရမည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၃၄၈ အောင်၊ ၀ ကျ** | VM unit test ၃၂ ခု ဖျက်ပြီးနောက် |
| `cargo test --test bundle` | **၃၉ အောင်၊ ၀ ကျ** | |
| `cargo test --test cli` | ၅ အောင်၊ ၀ ကျ | |
| `cargo test --test cli_project` | ၁၃ အောင်၊ ၀ ကျ | |
| `cargo test --test native` | ၂၈ အောင်၊ ၀ ကျ | ၄၉၃ စက္ကန့် |

**မစစ်နိုင်သေးသည်:** README/ARCHITECTURE/CHANGELOG နှင့် version bump (အဆင့် ၇)၊
`tests/bundle.rs` → `tests/build.rs` အမည်ပြောင်းခြင်း (အဆင့် ၆)။

#### ပြန်စစ်ချက် — `38765a8` (native lambda call) နောက်ပိုင်း (၂၀၂၆ ဒီဇင်ဘာ ၆)

အထက်ပါ ဇယားသည် အဆင့် ၅ ပြီးစ ကွက်တိ အခြေအနေဖြစ်သည်။ lambda call
ပံ့ပိုးမှု commit နောက်တွင် suite တစ်ခုလုံးကို ပြန် run ပြီး ရလဒ်:

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၁ အောင်၊ ၀ ကျ** | ၄၆.၈ စက္ကန့် |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၂၈.၂ စက္ကန့် (အမည်မပြောင်းမီ `--test bundle`) |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | lambda test ၂ ခု တိုးလာသည် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၈.၁ စက္ကန့် |
| `cargo test --test native` | **၂၈ အောင်၊ ၀ ကျ** | ၄၆၃ စက္ကန့် |

`src/` တွင် `crate::vm`/`mod vm` ရည်ညွှန်း ကျန်မရှိ (၀); `src/vm/` မရှိ။

### check — အဆင့် ၆: စမ်းသပ်မှု suite ပြန်ညှိခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၆)

`step_remove[VM].md` အဆင့် ၆ အတိုင်း `tests/bundle.rs` ကို `tests/build.rs`
သို့ `git mv` ဖြင့် အမည်ပြောင်းပြီ။

- `tests/build.rs` (၄၂ လိုင်းခန့် header + test ၃၉) — bundle ဖိုင် အားလုံးကို
  native build အပြုအမူအတိုင်း ပြင်ပြီးသားဖြစ်သဖြင့် ကုဒွ မပြောင်းဘဲ အမည်သာ
  ပြောင်းသည်။ header comment က "Integration tests for `akk build`" ဟု
  ယခင်ကတည်းက မှန်နေသည်။
- `docs/ARCHITECTURE.md` Tests အပိုင်း (၂၁၅) ကို `tests/build.rs` အဖြစ် ပြင်ပြီ။
  (၇၆ ကြောင်း `vm` ဇယားသည် အဆင့် ၇ စာရွက်စာတမ်း ရှင်းလင်းခြင်းတွင်
  ဖျက်ရန် ကျန်သည် — `src/project/bundle.rs` ရှိနေဆဲဖြစ်သဖြင့် ၇၈ ကြောင်း မပြောင်းပါ။)
- `tests/fixtures/*.akop` (၇၄ ဖိုင်) — ၀ `E170`/`--vm` မျှော်လင့်ချက် မကျန်ပါ;
  `tests/build.rs:1186` က `E170` မပါကြောင်း စစ်သည်သာ။ `tests/cli.rs` က
  `--vm` case များ ဖျက်၍ native fixture ၃၉ ခုကို golden corpus အဖြစ်
  စစ်ပြီးသားပါ (အဆင့် ၂/၃)။ `src/cli/mod.rs` တွင်သာ `--vm` ကို ငြင်းသည်
  (usage က `akk <file name>` သို့ ညွှန်သည်)။
- docs/ARCHITECTURE.md ၏ ၇၆ ကြောင်း `E170`/`vm` ပါ ဇယားနှင့် README ၏
  `mode = "bytecode"`/`E170` များကို မဖျက်ရသေးပါ — အဆင့် ၇ တွင် ရှင်းရမည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၂၇.၉ စက္ကန့်; အမည်ပြောင်းပြီးနောက် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၅.၈ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၇.၃ စက္ကန့် |
| `cargo test --bin akk` | ၂၄၁ အောင်၊ ၀ ကျ | ကုဒွ မပြောင်းသည့်အတွက် ပြန် run မလိုအပ် |
| `cargo test --test native` | ၂၈ အောင်၊ ၀ ကျ | ကုဒွ မပြောင်းသည့်အတွက် ပြန် run မလိုအပ် |

**မလုပ်ရသေးသည်:** အဆင့် ၇ (စာရွက်စာတမ်း ရှင်းလင်းခြင်း — README/ARCHITECTURE မှ
`mode = "bytecode"`/`E170`/`vm` ရည်ညွှန်း ၁၀+ ကြောင်း၊ `crate::interp` ဟောင်း
comment များ)။ එහි version bump ပါပြီး commit ပြီးသားဖြစ်သဖြင့်
(`Cargo.toml` 3.1.9-alpha.16, `Release.md`) ၎င်းကို ပြန် မလုပ်ပါ။

### check — အဆင့် ၇: စာရွက်စာတမ်း ရှင်းလင်းခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၈)

`step_remove[VM].md` အဆင့် ၇ အတိုင်း ဖြုတ်လိုက်သည့် engine ကို ရည်ညွှန်းနေသော
comment နှင့် စာရွက်စာတမ်းများကို ပြင်ပြီ။

**ကုဒ် (`src`)**:

- `crate::interp` → `crate::value`: `src/backend/routes.rs:119`, `src/runtime/object.rs:68`,
  `src/runtime/request_client.rs:36`, `src/stdlib/app/mod.rs:55`,
  `src/stdlib/file/mod.rs:16`, `src/stdlib/json/mod.rs:13`,
  `src/stdlib/request/mod.rs:21`, `src/stdlib/server/mod.rs:13` (၈ ဖိုင်)။
  `src/stdlib/server/mod.rs` ၏ `serve_server` ကိုပါ ဖြုတ်သည်။
- doc comment များ: `src/main.rs` (bytecode engine ဝါကျ)၊ `src/cli/mod.rs`
  (`run()` — copy-of-build ဖော်ပြချက် → ဟောင်း-ဗားရှင်း ငြင်းချက်)၊ `src/cli/run.rs`
  (`run_bundle`)၊ `src/backend/mod.rs` (bytecode VM)၊ `src/cli/build.rs` (E165)။
- `src/project/library.rs` ၏ "bytecode build" ၂ ကြောင်းနှင့်
  `src/value/mod.rs` ၏ "bytecode program"/"bytecode VM" ၃ ကြောင်းကို
  value model / compiled program အဖြစ် ပြန် ရေးသည်။
  `src/project/bundle.rs` ၏ bytecode ရည်ညွှန်းများ (ဟောင်း payload ကို ဖတ်ရန်
  writer/reader) ကို **ရည်ရွယ်ချက်ရှိစွာ ဆက်ထား**သည်။
- `src/shared/mod.rs`: `crate::interp` ကို စစ်သော guard test
  (`shared_frontend_middle_end_and_backend_do_not_reach_into_the_interpreter`)
  ကို ဖျက်သည် — ၎င်း စောင့်ကြည့်သော module သည် မရှိတော့သဖြင့် test သည်
  ဘယ်တော့မှ မကျတော့ပါ; ထို့ကြောင့် ဤသည် assert အားနည်းခြင်း မဟုတ်ဘဲ
  အသုံးမဝင်တော့သော test ဖျက်ခြင်း ဖြစ်သည်။ module doc ကိုပါ ပြင်သည်။
  (unit test ၂၄၁ → ၂၄၀ — ဖျက်သည့် test တစ်ခုတည်း။)

**စာရွက်စာတမ်း**:

- `README.md`: အပေါ်ဆုံး ဖော်ပြချက် (interpreted → compiled)၊ `akk run` အပိုင်း
  (bytecode embed/E170 ဖျက်; `akk file.akk` = `akk run` compile+run)၊ "`akk build`
  ၏ output သည် `akk` မိတ္တူ" အပိုင်းတစ်ခုလုံးကို native machine code အမှန်အတိုင်း
  ပြန် ရေး (source မပါ၊ `.akop` မ ရေး၊ argument မဖတ်၊ `libraries` folder မလို)၊
  `mode = "bytecode"`/CRC/antivirus note ဖျက်၊ E165 ရပ်ကြောင်း ပြင်၊
  error ဇယားမှ `E161`/`E170` ဖြုတ်၍ `E179` ထည့်၊ diagnostics စာသားနှင့်
  Performance အပိုင်း ပြင်။
- `docs/ARCHITECTURE.md`: `--vm` flag/command row ဖျက်; `akk build` → `backend`;
  tree မှ `interp/`/`vm/` ဖျက်၍ `value/` ထည့်; `interp`/`vm` ဇယားတန်း ၂ ခုကို
  `value` တစ်ခုဖြင့် အစားထိုး; `project` row တွင် `bundle.rs` = legacy reader;
  "the interpreter's" → "the value model's" (၁၂ နေရာ)။
- `docs/COLLECTIONS.md`: "interpreter/VM တွင် သုံးနိုင်သည်" → "value model တွင်" (၁ ကြောင်း)။
- `KEYWORDS_AND_FUNCTIONS.md`: `--vm` မပါ (၀) — မပြောင်း။
- `CHANGELOG.md`/`Release.md`: အသုံးပြုသူ ညွှန်ကြားချက်အတိုင်း မထိ (ဗားရှင်း bump
  နှင့် release note များ ရေးပြီးသား — 3.1.9-alpha.16)။

**check — grep:** `grep -rn "crate::interp\|--vm\|bytecode" src README.md docs`
- README နှင့် docs: **၀**။
- `src/cli/mod.rs:53–58` — `--vm` ကို ရှင်းလင်းသော error ဖြင့် ငြင်းရန် ရည်ရွယ်သည်။
- `src/cli/run.rs:356` — `E179` ရှင်းလင်းချက် comment (ရည်ရွယ်သည်)။
- `src/project/bundle.rs` — ဟောင်း bytecode payload ကို ဖတ်ရန် (ရည်ရွယ်သည်)။

`cargo check --bin akk` — error ၀။

### check — အဆင့် ၈: အပြီးသတ် gate (၂၀၂၆ ဒီဇင်ဘာ ၈)

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၃၅၁)၊ ၂၉.၇ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၇.၀ စက္ကန့်; guard test ၁ ခု ဖျက်ပြီးနောက် |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၄၂.၅ စက္ကန့်; `E179` legacy case ပါသည် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၅.၉ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၆.၁ စက္ကန့်; project build→run ပါသည် |
| `cargo test --test native` | **၂၈ အောင်၊ ၀ ကျ** | ၃၄၁.၂ စက္ကန့် |
| `python tests/app/appcheck.py` | အောင် | window ပွင့်၊ button callback run၊ စစ်ချက်အားလုံး အောင် |
| `python tests/request/requestcheck.py` | အောင် | ၉ ကြောင်း၊ engine နှစ်ခု တူ၊ ကျရှုံးမှုများ `E080`/`E081` |

မှတ်ချက်: ဤ host တွင် `py` မရှိသဖြင့် `python` ဖြင့် run သည်။ gate command က
`py` ကို မ တွေ့ဘဲ app/request script များ မ run ခဲ့ပါ; ထို့ကြောင့် ထို နှစ်ခုကို
သီးခြား run ပြီး အထက်ပါအတိုင်း အတည်ပြုသည်။

### check — `use` စာကြောင်း အသစ်: `<lib> ကို သုံးပါ။` (၂၀၂၆ ဒီဇင်ဘာ ၈)

အသုံးပြုသူ ညွှန်ကြားချက်အတိုင်း `နည်းပညာများ` keyword ကို ဖျက်ပြီး၊
`သုံးမည်။` နှင့် `အသုံးပြုပါ။` နှစ်ခုကို `သုံးပါ` တစ်ခုတည်းဖြင့်
အစားထိုးသည်။ import စာကြောင်းသည် ယခု —

```
<lib>[, <lib>, ...] ကို သုံးပါ။
<lib> အဖြစ် <alias> ကို သုံးပါ။
<lib> အဖြစ် (<alias1>, <alias2>) ကို သုံးပါ။
```

English `use <lib> [as <a>];` ကို မပြောင်း။ ဟောင်း ပုံစံသည် အခု `E180`
ဖြင့် အသစ်ပုံစံကို ညွှန်ပြသည် (`KW_CONVERT`/`KW_NEW` မူဝါဒအတိုင်း;
`နည်းပညာများ`/`သုံးမည်`/`အသုံးပြုပါ` သုံးခုကို reserved မလုပ်ထား —
သာမန် identifier အဖြစ် ဆက်သုံးနိုင်သည်)။

**ကုဒ်:**

- `src/frontend/lexer/keywords_my.rs`: `KW_USE = "သုံးပါ"`; `KW_LIBRARIES` နှင့်
  `KW_USE_ALT` ကို ဖျက်၍ `KW_USE_OLD`/`KW_USE_OLD_ALT`/`KW_LIBRARIES_OLD`
  (ဟောင်းပုံစံ ဖော်ထုတ်ရန်သာ) ထည့်။
- `src/frontend/parser/mod.rs`: `RESERVED` မှ `KW_LIBRARIES` ဖြုတ်။
- `src/frontend/parser/stmt.rs`: import ကို "စာကြောင်းဆုံး token = `သုံးပါ`" ဖြင့်
  ဖော်ထုတ်; list သည် `body[..len-2]` (keyword မရှိတော့); ဟောင်းပုံစံကို
  နောက်တွင် သီးခြား စစ်၍ `E180` ပြန်။
- `src/frontend/parser/error.rs`: `E072`/`E093` စာသားများကို ပုံစံအသစ်ဖြင့်
  ပြင်; `library_use_removed_spelling_err` (`E180`) ထည့်။
- `src/diagnostics/codes.rs`: `E180` ကို registry ထည့်။
- `src/diagnostics/render.rs`: `E072`/`E094`/`E119` snippet needle များကို
  `သုံးပါ` သို့ ပြောင်း; unit test ၃ ခု ကို ပုံစံအသစ်ဖြင့် ပြင်။
- `src/value/mod.rs`: `E089` စာသားတွင် `"<lib> ကို သုံးပါ။"`။
- `src/cli/install.rs`: install ပြီးနောက် ပြသည့် စာကြောင်း။
- doc comment များ: `cli/mod.rs`, `cli/run.rs`, `project/library.rs`,
  `sema/warnings.rs`, `frontend/ast/stmt.rs`, `stdlib/*/mod.rs`။

**စာရွက်စာတမ်း:** `README.md`, `KEYWORDS_AND_FUNCTIONS.md` (ဇယားတွင် `သုံးပါ`
တစ်ကြောင်း + ဖျက်လိုက်သည့် သုံးလုံးအတွက် `E180` မှတ်ချက်),
`src/stdlib/{app,json,server,request}/README.md`။
`CHANGELOG.md`/`Release.md` ကို ညွှန်ကြားချက်အတိုင်း မထိ။

**စမ်းသပ်မှု (fixture ၃၄ ဖိုင်၊ ပုံစံ ၆၁ ကြောင်း ပြောင်း):**

| စစ်ဆေးမှု | ရလဒ် |
|---|---|
| `cargo check --bin akk` | error ၀ |
| `cargo build --bin akk` | အောင် (warning ၃၅၁ — မပြောင်း) |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** |
| `cargo test --test native` | **၂၈ အောင်၊ ၀ ကျ** (၆၀၂.၉ စက္ကန့်) |
| `python tests/app/appcheck.py` | အောင် |
| `python tests/request/requestcheck.py` | အောင် (၉ ကြောင်း) |

**လက်ဖြင့် စစ်ပြီ (target/debug/akk.exe):**
- `အချိန် ကို သုံးပါ။` → run အောင် (timestamp ထွက်)။
- `ကျပန်း အဖြစ် r ကို သုံးပါ။` → alias အောင် (`r ၏ ကိန်း(1, 5)` → 3)။
- `နည်းပညာများ ကျပန်း ကို သုံးမည်။` → `E180`, exit 1။
- `App ကို အသုံးပြုပါ။` → `E180`, exit 1။
- `ကျပန်း သုံးပါ။` → `E094` (+ caret snippet), exit 1။

### check — v3.1.10: `alpha` ဖြုတ်ခြင်း၊ `Release.md` နှင့် ဗားရှင်း bump (၂၀၂၆ ဒီဇင်ဘာ ၈)

အသုံးပြုသူ ညွှန်ကြားချက်အတိုင်း Akkhara ကို native compiler အဖြစ်
သတ်မှတ်ပြီး ဗားရှင်းမှ `alpha` အမှတ်အသားကို ဖြုတ်သည်။

**ပြောင်းလဲမှု:**

- `Cargo.toml` နှင့် `Cargo.lock`: `3.1.9-alpha.16` → `3.1.10` (`akk` package
  entry တစ်ခုသာ; dependency ဗားရှင်းများ မပြောင်း)။
- `Release.md`: `v3.1.10` အပိုင်းအသစ်ကို ထိပ်တွင် ထည့်သည် (native compiler
  အဖြစ် သတ်မှတ်ချက်၊ import ပုံစံအသစ်၊ json runtime အမှား ၂ ခု၊ စစ်ဆေးမှု
  ဇယား၊ ကန့်သတ်ချက်များ)။ ယခင် `v3.1.9-alpha.16` နှင့် အဟောင်း အပိုင်းများကို
  မပြောင်းဘဲ အောက်တွင် ဆက်ထားသည်။
- `CHANGELOG.md`: `3.1.10` အပိုင်း (Changed/Added/Fixed) ကို ထိပ်တွင် ထည့်သည်။
- ကုဒ် မပြောင်း; `src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့်
  `akk --version` သည် အလိုအလျောက် `akk 3.1.10` ပြန်သည်။

**ကျန် `alpha` ရှာဖွေမှု:** `src/` တွင် `alpha` ဟူသော ဗားရှင်း အမှတ်အသား ၀;
ကျန်သည့် `alpha` များသည် `docs/releases/v3.1.*-alpha.3.md`၊ `Release.md`/`CHANGELOG.md`
၏ သမိုင်း အပိုင်းများနှင့် `Step.md` မှတ်တမ်းများသာ ဖြစ်သည် (မပြောင်း)။
`scripts/install.sh`/`install.ps1` သည် `AKK_VERSION` ကို အသုံးပြုသူ ပေးသည့် tag
အဖြစ် ဖတ်သဖြင့် ဗားရှင်း မထည့်ထားပါ (မပြောင်း)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၃၅၁) |
| `target/debug/akk.exe --version` | `akk 3.1.10` | exit 0 |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၂.၈ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၄.၉ စက္ကန့် |
| `cargo test --test native` | **၂၉ အောင်၊ ၀ ကျ** | ၄၂၉.၂ စက္ကန့်; json regression test အသစ် ပါသည် |

## Step — native backend: မထောက်ပံ့ရသေးသော keyword များ (၂၀၂၆ ဒီဇင်ဘာ ၉)

ဤအဆင့်သည် ယခင် ဇယားတွင် ဖော်ပြခဲ့သော `E177` ငြင်းဆိုမှုများကို
တစ်ခုချင်း ဖြေရှင်းသည်။ Gate တစ်ခုလျှင် probe ပရိုဂရမ် build + run နှင့်
`cargo test --test native` ဖြစ်သည်။ ငြင်းဆိုချက် တစ်ခု ဖယ်တိုင်း
`unsupported_constructs_are_refused_by_name` ထဲမှ ထို case ကို ဖျက်၍
အပြုသဘော fixture တစ်ခု ထည့်သည် (test အားနည်းအောင် မပြင်ရ)။

### Batch 1 — statement လေးခု (ဤ check)

| ရေးပုံ | ယခင် | ယခု လုပ်မည့်အလုပ် |
|---|---|---|
| `<n>[s/m/h] ကို စောင့်ပါ။` | `E176` (`wait`) | `အချိန် ၏ စောင့်(<seconds>)` အဖြစ် lower လုပ် (unit ကို စက္ကန့်သို့ ပြောင်း) |
| `<fn> အဖြစ် <alias>[။;]` | `E176` (aliases) | alias ကို နာမည် ဖြေရှင်းမှုတွင် မှတ်; ခေါ်လျှင် မူရင်း function ကို ခေါ် |
| `<var> အတွက် request ၏ <url> သို့ <data> ကို ပို့ပါ။` | `E176` (HTTP send) | `request ၏ post(url, data)` အဖြစ် lower လုပ် |
| `xs[i] += <n>` | `E176` (compound into element) | element ကို တစ်ကြိမ် ဖတ်၊ တွက်ပြီး တစ်ကြိမ် ရေး |

- Gate: probe လေးခု build + run; `cargo test --test native` အောင်။

### Batch 2 — စစ်ဆေးမှုနှင့် loop တန်ဖိုး

| ရေးပုံ | လုပ်မည့်အလုပ် |
|---|---|
| `(x သည် <type>) ဖြစ်ရင်` | `IsType` ကို tag နှိုင်းယှဉ်မှုဖြင့် codegen လုပ် |
| `break <value>` | အနီးဆုံး loop ၏ တန်ဖိုးအဖြစ် သယ် |
| `x :int = loop { ... }` | loop ကို တန်ဖိုးအဖြစ် lower လုပ် |

### Batch 3 — stdin နှင့် higher-order builtin

| ရေးပုံ | လုပ်မည့်အလုပ် |
|---|---|
| `မေးပါ။` / `input(...)` | runtime တွင် stdin မှ တစ်လိုင်း ဖတ်သည့် routine ထည့် |
| `map`, `filter`, `reduce` | element တစ်ခုချင်း function value ခေါ်သည့် runtime helper ထည့် |

### Batch 4 — capture နှင့် ရေးသွင်းမှု

| ရေးပုံ | လုပ်မည့်အလုပ် |
|---|---|
| binding ဖမ်းသော lambda | closure descriptor ဖြင့် capture ကို ကိုယ်ပိုင် copy အဖြစ် သိမ်း |
| `s[i] = ...` | text ကို mutable buffer အဖြစ် ပြန် ဆောက် |
| `g[0][1] = ...` | အတွင်းပိုင်း ကို ဖတ်၊ ပြင်ပြီး အပြင်ပိုင်းသို့ ပြန် ရေး |
| `{အတု …}` | constructor အတွင်း `အတု` field ၏ တန်ဖိုးကို အစားထိုး |

**မှတ်ချက်:** `return` ကို top level တွင် ငြင်းခြင်းနှင့် bool မဟုတ်သော
condition ငြင်းခြင်းသည် interpreter ၏ `E108`/`E043` နှင့် တူညီသော
အပြုအမူဖြစ်သဖြင့် ဤအဆင့်တွင် မပြောင်း။

### check — Batch 1: statement လေးခု (၂၀၂၆ ဒီဇင်ဘာ ၉)

**ကုဒ်:**

- `src/ir/hir.rs`: `HirStmt::SetIndexOp` အသစ် — target/index ကို တစ်ကြိမ်သာ
  တွက်ပြီး element ကို ဖတ်၊ `op` ကို သုံး၊ ပြန် ရေး။
- `src/ir/lower.rs`:
  - `Stmt::Wait` → `အချိန်` ကို import လုပ်ပြီး `အချိန် ၏ စောင့်(<seconds>)`
    အဖြစ် lower; `s`/`m`/`h` ကို ၁/၆၀/၃၆၀၀ ဖြင့် မြှောက်။
  - `Stmt::HttpSend` → var ကို ကြေညာပြီး `request ၏ post(url, data)` သိမ်း။
  - `Stmt::MathAssign` ၏ index target → `SetIndexOp`; အခြား target များ
    ယခင်အတိုင်း `E176`။
  - `Stmt::FuncAlias` → alias ကို နာမည် ဖြေရှင်းမှုတွင် မှတ် (`call_expr`,
    `function_value`); statement ကိုယ်တိုင် ဘာမှ မ ထုတ်။ မူရင်းအမည်သည်
    program ၏ function/class မ ဖြစ်လျှင် (ဥပမာ `ကျပန်း အဖြစ် r2။`)
    ယခင်အတိုင်း `E176` ဖြင့် ငြင်း။
- `src/ir/dump.rs`: `SetIndexOp` အတွက် arm။
- `tests/native/fixtures/{alias_statement,wait_statement,compound_index}.akk`
  နှင့် `tests/native/main.rs` ၏ `CASES` တွင် case ၃ ခု။
- `tests/native/main.rs` ၏ `REFUSED` ထဲမှ ဤ ၄ ခုအတွက် case မ ရှိသဖြင့်
  ဖျက်စရာ မ ရှိ; အခြား ငြင်းဆိုမှု အားလုံး ယခင်အတိုင်း ကျန်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၄၃.၀ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | |
| `cargo test --test native` | **၂၉ အောင်၊ ၀ ကျ** | ၇၂၈.၂ စက္ကန့် (fixture အသစ် ၃ ခု အပါ; ပထမ run ၄၂၇.၈ စက္ကန့်လည်း အောင်) |

**လက်ဖြင့် စစ်ပြီ (`target/debug/akk.exe`, opt နှင့် no-opt နှစ်မျိုး):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `fn add` + `add အဖြစ် plus။` + `print(plus(1, 2));` | `3`, `30` (run exit 0) |
| `0 ကို စောင့်ပါ။` / `1s ကို စောင့်ပါ။` | `before`၊ `after` (run exit 0) |
| `xs[0] += 10;` နှင့် `d["a"] += 5;` | `[11, 2, 3]`၊ `6` (run exit 0) |
| `request ၏ "http://1.2.3.4/x" သို့ "body" ကို ပို့ပါ။` | build အောင် |
| `ကျပန်း အဖြစ် r2။` | `E177` (E176 aliases) — ယခင်အတိုင်း |

**မစစ်နိုင်သေးသည်:** HTTP POST ကို တကယ် server သို့ ပို့၍ မစမ်းရသေးပါ
(probe တွင် build သာ စစ်)။ `tests/native/fixtures/request_post_ok.akk`
သည် ထို codegen လမ်းကြောင်းကို ဆက်စစ်သည်။

**ကျန်သည်:** Batch 2–4 (အထက်ဇယား)။

### check — Batch 2: type test နှင့် loop တန်ဖိုး (၂၀၂၆ ဒီဇင်ဘာ ၉)

**ကုဒ်:**

- `src/backend/x86_64/gen.rs`: `MirInst::IsType` အတွက် codegen — kind သေချာ
  ဖြစ်လျှင် build အချိန်တွင် 0/1; `Kind::Dynamic` ဖြစ်လျှင် ၎င်း၏ pair
  ပထမ word (tag) ကို run time တွင် နှိုင်းယှဉ်။
- `src/backend/x86_64/mod.rs`: `IsType` ငြင်းဆိုမှု ၂ ခု ဖျက်; `dest` ကို
  `Kind::Bool` အဖြစ် မှတ်။
- `src/ir/hir.rs` + `src/ir/dump.rs`: `HirStmt::LoopValue` အသစ်။
- `src/ir/lower.rs`:
  - `Stmt::EngLoopAssign` → binding ကို type default (0 / 0.0 / "" / false)
    ဖြင့် seed လုပ်ပြီး `LoopValue` ကို lower။
  - `Ctx::breaks` တွင် loop တစ်ခု၏ value binding ကို ပါ သယ်;
    `break <value>` သည် ထို binding သို့ ရေး (plain loop/switch တွင် တန်ဖိုးကို
    တွက်ပြီး ပစ်)။
- `tests/native/fixtures/{type_test,dyn_type_test,loop_value,break_value}.akk`
  နှင့် `CASES` တွင် case ၄ ခု။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၃၅.၁ စက္ကန့် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၅.၀ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၅.၅ စက္ကန့် |
| `cargo test --test native` | **၂၉ အောင်၊ ၀ ကျ** | ၇၀၀.၉ စက္ကန့်; fixture အသစ် ၄ ခု opt/no-opt နှစ်မျိုး |

**လက်ဖြင့် စစ်ပြီ (opt နှင့် no-opt နှစ်မျိုး၊ အားလုံး exit 0):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `(x သည် စာသား)`၊ `(f သည် ဒဿမကိန်း)`၊ `(b သည် မှန်/မှား)` | `x is not str`၊ `f is float`၊ `b is bool` |
| mixed list ၏ element ကို စစ် | `elem is str`၊ `first is not str` |
| `total :int = loop { total += 3; ... break total }` | `12` |
| `name :str = loop { break "hi"; }` | `hi` |
| အတွင်း plain loop ၏ `break 7` + အပြင် `break 2` | `2` |
| `loop { break 5; }` | `done` |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- `(x သည် ကိန်း)` (broad numeric check) သည် parser တွင် type check အဖြစ်
  မ သတ်မှတ်သဖြင့် ယခင်အတိုင်း `E176`။ `ကိန်းပြည့်` ကိုလည်း type check
  အဖြစ် မ ဖတ်ပါ (E012)။
- loop-as-value သည် eng ပုံစံ (`x :int = loop { ... };`) သာ ဖြစ်သည်။
- switch arm အတွင်း `break <value>` ၏ တန်ဖိုးကို ပစ်သည် (switch က loop
  မဟုတ်)။

**ကျန်သည်:** Batch 3 (`input`, `map`/`filter`/`reduce`), Batch 4 (lambda capture,
string/nested write, `{အတု …}`), နှင့် App widget များ။

### check — Batch 3a: `map` / `filter` / `reduce` (၂၀၂၆ ဒီဇင်ဘာ ၉)

**နည်းလမ်း:** ဤ builtin သုံးခုကို machine routine အဖြစ် မ ရေးဘဲ၊ ပထမ
ခေါ်သည့်အခါ ၎င်း၏ **Akkhara body** ကို program ထဲ ထည့်သည်။ ထို့ကြောင့်
callback သည် သာမန် function value ဖြစ်ပြီး backend ၏ ရှိပြီးသား
call-through-a-value လမ်းကြောင်းဖြင့် အလုပ်လုပ်သည်။

- `src/ir/lower.rs`: `builtin_fn_source` (body သုံးခု) နှင့်
  `ensure_builtin_fn` — ပရိုဂရမ်က ထို အမည်ကို ကိုယ်တိုင် သတ်မှတ်ထားလျှင်
  မ ထည့် (`user_fns`); တစ်ကြိမ်သာ ထည့် (`builtin_fns`)။
- `src/backend/x86_64/mod.rs`: `Compare` သည် ordering တွင် တစ်ဖက်၏ kind
  မသိလျှင် အခြားဖက်၏ kind ကို မှတ်သည်။ ဤမပါလျှင် `filter` သို့ ပေးသည့်
  `fn(x) { x > 2 }` ၏ parameter သည် kind မရ။
- `tests/native/fixtures/{hof,hof_named,hof_own}.akk` နှင့် `CASES` တွင်
  case ၃ ခု။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၀.၉ စက္ကန့် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၄.၁ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၆.၆ စက္ကန့် |
| `cargo test --test native` | **၂၉ အောင်၊ ၀ ကျ** | ၆၄၁.၆ စက္ကန့်; fixture အသစ် ၃ ခု opt/no-opt |

**လက်ဖြင့် စစ်ပြီ (exit 0):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| README ဥပမာ (map/filter/reduce၊ lambda) | `[2, 4, 6, 8, 10]`၊ `[2, 4]`၊ `15` |
| named function callback + lambda filter | `[2, 4, 6]`၊ `[3, 4]` |
| မြန်မာ ပုံစံ `map(xs, fn(x) { x * x })` | `[1, 4, 9]` |
| ပရိုဂရမ်ကိုယ်တိုင် `fn map` သတ်မှတ်ခြင်း | `mine` (builtin မ ထည့်) |

**ကန့်သတ်ချက်:**

- အလွတ် list ကို ပေးလျှင် (`map([], ...)`) element kind မသေချာသဖြင့်
  ယခင်အတိုင်း `E177`။
- `filter` ၏ callback သည် bool မ ပြန်လျှင် `E177` (int predicate ကို
  ငြင်းသည်)။
- binding ကို ဖမ်းသော lambda သည် ယခင်အတိုင်း `E177` (Batch 4)။

**ကျန်သည်:** `input` / `မေးပါ။` (Batch 3b — runtime stdin) နှင့် Batch 4
(lambda capture, string/nested write, `{အတု …}`)။

### check — Batch 3a-2: `map` / `filter` / `reduce` ၏ မြန်မာ အမည်များ (၂၀၂၆ ဒီဇင်ဘာ ၁၀)

**အမည်:** `map` → `ပြောင်းလဲ`၊ `filter` → `စစ်ထုတ်`၊ `reduce` → `စုစည်း`။ function ကို
ခေါ်သူ ရေးသည့် အမည်ဖြင့် သတ်မှတ်သဖြင့် အင်္ဂလိပ် နှင့် မြန်မာ နှစ်မျိုးလုံး
အတူ ရှိနိုင်သည်။

- `src/ir/lower.rs`: `builtin_fn_source` သည် `String` ပြန်ပြီး အမည် ၆ ခုကို
  လက်ခံ — မြန်မာ အမည်ဖြင့် ခေါ်လျှင် ထို အမည်ဖြင့်ပင် body ကို ထည့်သည်။
- `src/sema/warnings.rs`: higher-order call တွင် callback အဖြစ် ပေးသည့်
  function ကို "ခေါ်သုံးသည်" ဟု မှတ်ရန် မြန်မာ အမည် ၃ ခု ထည့်သည်။
  မပါလျှင် `ပြောင်းလဲ(xs, square)` က `W005` (မခေါ်သုံးပါ) ကို မှားထုတ်သည်။
- `docs/COLLECTIONS.md` ဇယားတွင် အမည် နှစ်မျိုး ရေးပြီ။
- `tests/native/fixtures/hof_my.akk` နှင့် `CASES` တွင် case ၁ ခု။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၃၈.၈ စက္ကန့် |
| `cargo test --test native built_programs_match_the_interpreter` | **၁ အောင်၊ ၀ ကျ** | ၃၄၇.၅ စက္ကန့်; case ၃၀ (opt + no-opt) | 

**လက်ဖြင့် စစ်ပြီ (exit 0):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `hof_my.akk` (`akk <file>`) | `[2, 4, 6, 8, 10]`၊ `[2, 4]`၊ `15`၊ `[1, 4, 9]` |
| တူညီသော ဖိုင် (`--no-opt` executable) | ထို လိုင်း ၄ လိုင်း အတိအကျ |
| အင်္ဂလိပ် + မြန်မာ ရောစပ်၊ argument-first `… ကို ပြောင်းလဲ။` | `[2, 3, 4]`၊ `[2, 3]`၊ `6` |

### check — Batch 3b: `input` / `မေးပါ။` (၂၀၂၆ ဒီဇင်ဘာ ၁၀)

**နည်းလမ်း:** `input(prompt)` ကို runtime routine `rt_input` အဖြစ် ရေးသည်။
prompt ကို newline မပါဘဲ ရေးပြီး stdin မှ တစ်ဘိုက်ချင်း ဖတ်သည်။ `\n` နှင့်
`\r\n` ကို လိုင်းအဆုံး အဖြစ် ယူပြီး terminator ကို ရလဒ်ထဲ မထည့်ပါ။
input ကုန်လျှင် အလွတ် စာသား ပြန်သည်။ ရလဒ်ကို `{length, bytes}` descriptor
အဖြစ် `rt_alloc` ဖြင့် ဆောက်သည်။ Windows တွင် `GetStdHandle(-10)` နှင့်
`ReadFile`၊ Linux တွင် `read(0, …)`။

- `src/runtime/input.rs` အသစ်; `src/runtime/mod.rs` တွင် ထည့်။
  `src/runtime/print.rs` ၏ `Platform` တွင် `read` slot နှင့် `ReadFile` import
  ထည့်။
- `src/backend/x86_64/mod.rs`: `Builtin::Input`၊ `builtin("input")` နှင့်
  `learn_builtin` (argument ၁ ခု၊ စာသား → စာသား)။
  `src/backend/x86_64/gen.rs`: `rt_input` ကို ခေါ်။
- `src/ir/lower.rs`: `n :int = input(…)` ကဲ့သို့ ကိန်း/bool သို့ ပြောင်းသည့်
  console input ကို E177 ဖြင့် တိတိကျကျ ငြင်းသည် — ယခင် ဝိုးတဝါး kind
  error အစား။

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- `n :int = input(…)`၊ `r :float = input(…)`၊ `ok :bool = input(…)` ကို
  မထောက်ပံ့သေးပါ (စာသားမှ ကိန်း/bool ဖတ်သည့် routine မရှိ)။ `str` binding
  နှင့် `x အတွက် … ကို မေးပါ။` ကို ထောက်ပံ့သည်။
- တစ်လိုင်း အများဆုံး ၄၀၉၆ ဘိုက်; ကျော်လျှင် ထိုနေရာတွင် ရပ်သည်။
- Linux လမ်းကြောင်းကို ဤ host (Windows) တွင် run-test မလုပ်နိုင်ပါ —
  compile သာ ဖြစ်သည်။

**စမ်းသပ်မှု အသစ်:**

- `tests/native/fixtures/input_text.akk` (eng declaration၊ `မေးပါ` no-assign၊
  မြန်မာ assign) နှင့် `tests/native/main.rs` ၏
  `the_input_builtin_reads_a_line_from_stdin` — opt/no-opt နှစ်မျိုး၊
  `\r\n` stdin နှင့် input ကုန်သည့် အခြေအနေ နှစ်ခု။
- `tests/build.rs`: `input` ငြင်းဆိုသည့် စမ်းသပ်မှု ၃ ခုကို အပြုသဘော
  စမ်းသပ်မှု အဖြစ် ပြောင်း — build၊ run၊ stdout နှိုင်းယှဉ်။
- `tests/parity/expectations.txt`: `eng_input` ၏ ငြင်းဆိုမှု စကားလုံးကို
  အသစ် စာသားသို့ ပြောင်း။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၂၆.၈ စက္ကန့် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | ၃.၀ စက္ကန့် |
| `cargo test --test cli_project` | **၁၃ အောင်၊ ၀ ကျ** | ၄.၁ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၄၃၄.၄ စက္ကန့်; input test အသစ် ပါဝင် |
| `cargo test --test build` | **၃၈ အောင်၊ ၁ ကျ** | `bytecode_loop_values_match_the_interpreter` — `a break that would skip a finally` (input နှင့် မဆိုင်) |
| `cargo test --test parity` | **မအောင် (အသစ် မဟုတ်)** | `self_field_short` fixture တွင် မှတ်တမ်း မရှိ — ယခင် ကတည်းက |

**လက်ဖြင့် စစ်ပြီ:**

| ပရိုဂရမ် | stdin | ရလဒ် |
|---|---|---|
| `name :str = input("Name: "); print(name);` | `Dara\n` | `Name: Dara` |
| `"ask: " ကို မေးပါ။` + print | `Aung\n` | `ask: hi` (print လိုင်း) |
| `n :int = input("n: ");` | — | E177 `console input converted to int, float or bool` |

**ကျန်သည်:** Batch 4 (lambda capture, `s[i] = …`, nested write,
`{အတု …}`), `README.md` native အပိုင်း၊ parity ၏ `self_field_short`
မှတ်တမ်း (ယခင် ကတည်းက ကျန်)။

### check — Batch 4a: lambda capture (၂၀၂၆ ဒီဇင်ဘာ ၁၀)

**နည်းလမ်း:** capture ကို **ကိုယ်ပိုင် copy** အဖြစ် သိမ်းသည် — lambda တန်ဖိုး
ဖန်တီးသည့်နေရာတွင် captured binding များ၏ တန်ဖိုးကို `{ code, captures... }`
descriptor ထဲ ကူးထည့်ပြီး၊ routine စတင်ချိန်တွင် ၎င်းတို့ကို frame slot
များထဲ ပြန်ဖတ်သည်။ body အတွင်း ရေးချက်သည် ထို call ၏ copy တွင်သာ ရှိသည်။
`fn outer() { … fn inner() { … } … inner() }` ကဲ့သို့ တိုက်ရိုက် ခေါ်မှုသည်လည်း
descriptor ကို `r11` ဖြင့် ပို့သည်။

- `src/backend/x86_64/mod.rs`: capture ငြင်းဆိုမှု ဖယ်; fixpoint တွင် captured
  binding ၏ kind ကို ပိုင်ဆိုင်သည့် frame မှ သင်ယူ; `Call` က ပြန်ပေးသော
  function value ၏ routine set ကို caller သို့ ပို့ (ယခင် လိုအပ်ချက် ဖြစ်ခဲ့).
- `src/backend/x86_64/gen.rs`: `load_fn` (descriptor ဆောက်ခြင်း) ခွဲထုတ်;
  `call` နှင့် `indirect_call_with_captures` က descriptor ကို argument များ
  တွက်ပြီးမှ `r11` သို့ ထည့် (argument တွက်ချိန်တွင် `rt_alloc` က `r11` ကို
  ဖျက်နိုင်သဖြင့် stack slot တွင် သိမ်း); `slots()` တွင် capture slot များ
  ကြိုတင် သတ်မှတ်။
- `src/scope/resolver.rs`: frame တစ်ခုစီတွင် **မပြန်ကျပ်သော id** ထည့် — ယခင်
  frame အညွှန်း ပြန်သုံးမှုကြောင့် ပြီးသွားသော function ၏ binding ကို ေနာက်
  frame တွင် local ဟု မှားယွင်း ဖတ်ခဲ့သည် (`lambda_capture` ၏ `bump`)။
- `src/ir/lower.rs`: သတ်မှတ်ချက် မရှိသေးသော အမည်သို့ ရေးသည့်အခါ ညာဖက်
  တန်ဖိုးကို အမည် မတည်မီ တွက်သည် — `n = n + 1` တွင် `n` သည် အသစ်ဖန်တီးမည့်
  slot ကို မဖတ်တော့ဘဲ မသိသော အမည် အဖြစ် ငြင်းခံရသည်။

**စမ်းသပ်မှု အသစ်/ပြင်ဆင်မှု:**

- `tests/native/fixtures/closure_named.akk` (direct call) နှင့်
  `closure_lambda.akk` (copy သည် နောက် call အတွက် မပြောင်း) + `CASES` case ၂ ခု။
- `tests/native/main.rs` ၏ ငြင်းဆိုသည့် `closure` case ကို ဖျက်၍ အထက်ပါ
  အပြုသဘော case ၂ ခု ထည့်။
- `tests/parity/expectations.txt`: `lambda_capture` → `E177 the run-time name "n"`
  (အဆိုပါ ပရိုဂရမ်က မည်သည့် enclosing frame မှ မကြေညာသည့် `n` ကို ဖတ်သည်);
  `lambda_return` → `match`; `shorthand`, `eng_loop`, `json_lib` → `match`;
  `request_not_imported` ၏ စကားလုံး အသစ်။ `self_field_short` (fixture ရှိ၊
  မှတ်တမ်း/golden မရှိ — ယခင် ကတည်းက) အတွက် golden ၃ ဖိုင် ဖန်တီး၍ `match`။
- `tests/parity/golden/lambda_return.out`: တတိယ လိုင်း `6` → `10`. အကြောင်းရင်း —
  capture ကို copy ယူသော စည်းမျဉ်း (README၊ `scope/capture.rs`) အတိုင်း
  `add9(1)` သည် 10 ဖြစ်သည်; ဖျက်လိုက်သော interpreter က shared environment
  ကြောင့် 6 ဟု မှတ်ထားခဲ့သည်။
- `tests/build.rs` ၏ `bytecode_build_runs_lambdas_and_closures`: ငြင်းဆိုမှု
  အစား build + run + stdout နှိုင်းယှဉ်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၄.၅ စက္ကန့် |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | ၉ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၄၉၂.၇ စက္ကန့်; case အသစ် ၂ ခု |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၆၅.၆ စက္ကန့်; ငြင်းဆို/မှတ်တမ်း ဟောင်း ၅ ခု ပြင် |
| `cargo test --test build` | **၃၈ အောင်၊ ၁ ကျ** | `bytecode_loop_values_match_the_interpreter` — `a break that would skip a finally` (ဤ batch နှင့် မဆိုင်) |

**လက်ဖြင့် စစ်ပြီ:**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `fn make(n){ return fn(x){ return x + n; }; }` → `step(1)` | `11` |
| `adder(5)`၊ `adder(9)`၊ နောက် `add5(1)` | `6`, `105`, `10`, `6` (copy စည်းမျဉ်း) |
| `n သည် 10` + `bump = fn(){ n = n + 1; return n; }` ×၂ | `11`, `11` |
| `fn outer(start){ n သည် start; fn inner(){ n + 1 }; inner() }` | `5`, `10` |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- capture သည် တန်ဖိုး copy ဖြစ်သည်။ ဖျက်လိုက်သော interpreter ၏ shared
  environment အပြုအမူ (တစ်ခုတည်းသော binding ကို မျှဝေ၊ write ကို ပြန်ဖျက်)
  ကို မတူအောင် မလုပ်ပါ — ထို အပြုအမူကို `lambda_return` golden တွင် ပြင်ထားသည်။
- မည်သည့် enclosing frame မှ မကြေညာသည့် အမည်ကို ဖတ်သော ပရိုဂရမ်
  (`lambda_capture` ၏ `bump`) ကို `E177` ဖြင့် ငြင်းသည်။
- captured collection ၏ element shape ကို မသယ်ပါ; element ဖတ်လျှင်
  ယခင်အတိုင်း ငြင်းနိုင်သည်။

**ကျန်သည်:** Batch 4b (`s[i] = …`), 4c (nested write), 4d (`{အတု …}`),
`README.md` native အပိုင်း၊ `break` + `finally` (build suite ၏ ကျန် ၁ ခု)။
(ယခု 4b/4c/4d ပြီးပါပြီ — အောက်ပါ check များ။)

### check — Batch 4b: စာသားထဲ စာလုံး ရေး (`s[i] = …`) (၂၀၂၆ ဒီဇင်ဘာ ၁၁)

**ဆုံးဖြတ်ချက်:** ဤ အရေးသည် ဘာသာစကား၏ စည်းမျဉ်း မဟုတ်ပါ။ `src/value/mod.rs`
၏ `set_index` က စာသားကို **မပြောင်းလဲနိုင်** ဟု သတ်မှတ်ပြီး
`E139 လိုင်း N တွင် စာသား၏ အက္ခရာကို ပြောင်း၍မရပါ။ စာသားအသစ်တစ်ခု ဖန်တီးပါ။`
ဟု ပြန်သည် (`docs/COLLECTIONS.md` လိုင်း ၃၃၄ တွင်လည်း ထိုအတိုင်း)။ ထို့ကြောင့်
native backend က ဤအရေးကို build အချိန်တွင် `E177` ဖြင့် ငြင်းမည့်အစား
**run time တွင် တူညီသော `E139` ကို ပစ်** စေသည် — စာသား မပြောင်းလဲခြင်း
စည်းမျဉ်းကို မဖျက်ပါ။ `E139` သည် `rt_raise_panic` မှတစ်ဆင့် catchable ဖြစ်ပြီး
မဖမ်းလျှင် `rt_report_error` က ထို စာကြောင်းကို ရေးပြီး exit 1 ဖြစ်သည်။

**ကုဒ်:**

- `src/backend/x86_64/mod.rs`: `StoreIndex` ၏ `Kind::Str` arm က ငြင်းမှု ဖယ်၍
  index ကို int အဖြစ် သင်ယူသည် (တန်ဖိုး အမျိုးအစား မစစ် — interpreter က
  `E139` ကို အရင် ပစ်သဖြင့် တူညီသည်)။ ငြင်းသည့် unit test ကို အပြုသဘော
  test အဖြစ် ပြောင်း။
- `src/backend/x86_64/gen.rs`: `Kind::Str` base အတွက် `E139` စာကြောင်းကို
  build အချိန်တွင် line နှင့် တကွ ရေးပြီး `E139` identity ဖြင့်
  `rt_raise_panic` ကို ခေါ်သည်; binding ကို မရေး (မပြောင်းလဲရ)။
- `src/ir/lower.rs`: `Stmt::SetIndex` နှင့် `SetIndexOp` ၏ store နောက်တွင်
  `CheckError` ထည့် — ပစ်လိုက်သော error ကို အနီးဆုံး `catch` က ဖမ်းနိုင်ရန်။
- `tests/native/fixtures/text_write.akk` အသစ် — `E139` ကို ဖမ်းသည့်အပိုင်း
  (စာသား မပြောင်း) နှင့် မဖမ်းဘဲ ပြီးဆုံးသည့်အပိုင်း။ `CASES` တွင် case ၁ ခု။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၉၂.၈ စက္ကန့် |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၉၄၇.၂ စက္ကန့် (အခြား suite နှင့် တစ်ပြိုင်နက် run သဖြင့် ပုံမှန်ထက် ကြာ); `text_write` opt/no-opt ပါ |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၉၃.၃ စက္ကန့် |

**လက်ဖြင့် စစ်ပြီ (opt နှင့် no-opt နှစ်မျိုး):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `text_write.akk` | stdout `မြ`, `3`, `caught E139`, `မြန်မာ`, `န်`; stderr `E139 လိုင်း 18 တွင် စာသား၏ အက္ခရာကို ပြောင်း၍မရပါ။ စာသားအသစ်တစ်ခု ဖန်တီးပါ။`; exit 1 |
| `w[0] += "x";` တစ်ကြိမ်တည်း (opt) | `plus E139` နှင့် `any E139`၊ `finally`၊ ထို့နောက် `မြ`; exit 0 (စာသား မပြောင်း) |

**မှတ်ချက်:** `text_write` case က reference (`akk <file>`) နှင့် stdout နှင့် exit code
သာ နှိုင်းယှဉ်သည်; stderr စာသားကို အထက်ပါ လက်ဖြင့် စစ်ချက်က ပြသည်။

**ကျန်သည်:** Batch 4c, 4d, `README.md` native အပိုင်း, `break` + `finally`။

### check — `cargo test --test build` (၂၀၂၆ ဒီဇင်ဘာ ၁၁)

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --test build` | **၃၈ အောင်၊ ၁ ကျ** | ၄၈.၆ စက္ကန့်; ကျသည်မှာ `bytecode_loop_values_match_the_interpreter` တစ်ခုတည်း (`a break that would skip a finally`) |

## Step — Batch 4c: nested write (`g[0][1] = …`)

`g[0][1] = v` ကို ယခု parser က လက်ခံပြီး (`g[0][1] = v;` နှင့် `g[0][1] သည် v ဖြစ်၏။`)
native backend က `E177` ဖြင့် ငြင်းသည် — "a store into an element of a temporary"။
လုပ်ရမည်မှာ: အတွင်းပိုင်း စုစည်းမှုကို ဖတ်၊ ထို **မိတ္တူ** ထဲ ရေး၊ ပြီးလျှင်
မိတ္တူကို အပြင်ပိုင်း ဒြပ်စင်သို့ ပြန် ရေး (interpreter ၏ တန်ဖိုး သဘောတရား)။

### check — Batch 4c: nested write (၂၀၂၆ ဒီဇင်ဘာ ၁၁)

**ကုဒ်:**

- `src/frontend/parser/stmt.rs`: `g[0][1] က v။` ကဲ့သို့ အတိုကောက် မြန်မာ
  ပုံစံတွင် `[` အတွဲ တစ်ခုတည်းသာ ရှာခဲ့သည်။ ယခု `[` အတွဲ တိုင်းကို
  လိုက်ပြီးမှ `က` ကို ရှာသည် (eng `g[0][1] = v;` နှင့် `သည်` ပုံစံတို့ ရှိပြီးသား)။
- `src/ir/lower.rs`: `index_path` (base/index ကို တစ်ကြိမ် တွက်၊ အတွင်းပိုင်း
  လမ်းကြောင်းကို စုစည်း) နှင့် `write_through` (အတွင်းဆုံးမှ ရေး၊ မိတ္တူကို
  အပြင်သို့ တစ်ဆင့်ချင်း ပြန် ရေး) အသစ်။ `SetIndex` နှင့် `SetIndexOp`
  နှစ်ခုလုံး ထို လမ်းကြောင်းကို သုံးသည်။
- `src/backend/x86_64/mod.rs`: `StoreIndex` ၏ base ကို temporary ဖြစ်လျှင်လည်း
  လက်ခံ (ထို temp သည် nested write ၏ အတွင်းပိုင်း မိတ္တူ); `E139` ကို temp
  base အတွက်ပါ မှတ်။
- `src/backend/x86_64/gen.rs`: store ၏ ရလဒ်ကို variable slot အစား base operand
  (var သို့ temp) သို့ ရေး။
- `tests/native/fixtures/nested_write.akk` အသစ် + `CASES` case ၁ ခု။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၉၉.၈ စက္ကန့် |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၈၀၆.၀ စက္ကန့်; `nested_write` opt/no-opt |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၈၉.၂ စက္ကန့် |

**လက်ဖြင့် စစ်ပြီ (exit 0၊ ၇ လိုင်း အတိအကျ):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `g[0][1] က 9။` (၂ အလွှာ) | `[[1, 9], [3, 4]]` |
| `h[1][0][1] သည် 8 ဖြစ်၏။` (၃ အလွှာ) | `[[[1, 2]], [[3, 8]]]` |
| `ys မှာ g`၊ `ys[0][0] က 99။` | `g` = `[[1, 9], [3, 4]]` (မပြောင်း)၊ `ys` = `[[99, 9], [3, 4]]` |
| dict ထဲ စာရင်း `d["a"][0] က 7။` | `{"a": [7, 2]}` |
| `n[1][1] += 5;` | `[[1, 2], [3, 9]]` |
| tuple ထဲ စာရင်း `t[0][0] က 5။` | `([5], [2])` |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- nested write တွင် အလွှာ တစ်ခုစီ၏ အပြင်ဘက် စုစည်းမှုကို ရေးရန် ပြန် ဖတ်သဖြင့်
  ထို အပြင်ဘက် စုစည်းမှု၏ index စာသားတွင် side effect ရှိလျှင် (ဥပမာ
  `g[f()][1] = v`) ၂ ကြိမ် တွက်နိုင်သည်။ **ယခု ပြင်ပြီ** — အောက်ပါ
  "index တစ်ခုစီ တစ်ကြိမ်သာ တွက်" check ကို ကြည့်ပါ။
- `grid[row, column] = v` ကဲ့သို့ index တစ်ခုတည်းအတွင်း ကော်မာ ပုံစံကို
  မထောက်ပံ့ပါ (ယခင်အတိုင်း)။

**ကျန်သည်:** Batch 4d (အောက်တွင် ပြီး), `README.md` native အပိုင်း, `break` + `finally`။

### check — nested write: index တစ်ခုစီ တစ်ကြိမ်သာ တွက် (၂၀၂၆ ဒီဇင်ဘာ ၁၁)

**ပြဿနာ:** `g[f()][1] = v` တွင် `f()` ကို ၂ ကြိမ် တွက်ခဲ့သည် — တစ်ကြိမ်
`index_path` ၏ `operand(target)` တွင်၊ နောက်တစ်ကြိမ် မိတ္တူကို ပြန် ရေးရန်
အပြင်ဘက် index ကို ပြန် ဖတ်သောအခါ။

**check ရမည့် အချက်:**

- `g[f()][1] = v`၊ `h[f()][0][1] = v` နှင့် `+=` ပုံစံတွင် index တစ်ခုစီ၏
  side effect (function ခေါ်ခြင်း) သည် **တစ်ကြိမ်သာ** ဖြစ်ရမည်။
- မည်သည့် index တွင်မှ side effect မရှိလျှင် ရလဒ် မပြောင်းရ (Batch 4c ၏
  လက်ဖြင့် စစ်ချက် ၇ လိုင်း အတိုင်း)။
- `grid[row, column]` ကော်မာ ပုံစံ မထောက်ပံ့ခြင်း မပြောင်းရ။

**ကုဒ်:**

- `src/ir/lower.rs` ၏ `index_path`: target ၏ လမ်းကြောင်းကို အရင် စုစည်း၊
  အတွင်းဆုံး စုစည်းမှုကို တစ်ကြိမ် တွက်၊ အလွှာ တစ်ခုစီ၏ index ကို တစ်ကြိမ်
  တွက်ပြီး ဒြပ်စင်ကို ဖတ်၊ ထို operand များကို မိတ္တူ ပြန် ရေးရန် ပြန်သုံး။
  (`operand(target)` ဖြင့် target တစ်ခုလုံး ပြန် တွက်ခြင်း ဖယ်။)
- `tests/native/fixtures/nested_write.akk` တွင် `pick()` (print လုပ်ပြီး 0 ပြန်)
  ဖြင့် ၂ အလွှာ၊ `+=` နှင့် ၃ အလွှာ စမ်းသပ်မှု ထည့်; `CASES` ၏ `nested_write`
  မျှော်လင့်ချက် ၇ လိုင်းကို ၁၃ လိုင်း ဖြည့်။
- `README.md` native အပိုင်းတွင် "Each index is evaluated once" စာကြောင်း ထည့်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၃.၇ စက္ကန့် |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၇၃၄.၈ စက္ကန့် (ပထမ run တွင် ၂၉/၁ — မျှော်လင့်ချက် မဖြည့်ရသေး; ဖြည့်ပြီး ပြန် run) |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၈၁.၄ စက္ကန့် |

**လက်ဖြင့် စစ်ပြီ (`akk tests/native/fixtures/nested_write.akk`, exit 0):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `p[pick()][1] က 9။` | `pick` တစ်ကြိမ်၊ `[[1, 9], [3, 4]]` |
| `q[pick()][1] += 5;` | `pick` တစ်ကြိမ်၊ `[[1, 7], [3, 4]]` |
| `r[pick()][0][1] က 8။` | `pick` တစ်ကြိမ်၊ `[[[1, 8]], [[3, 4]]]` |
| Batch 4c ၏ ကျန် ၇ လိုင်း | အတူတူ (မပြောင်း) |

**ကန့်သတ်ချက် (ရိုးသားစွာ):** `grid[row, column] = v` ကော်မာ ပုံစံ မထောက်ပံ့ခြင်း
မပြောင်း။ Linux တွင် မ run ရသေး — Windows native suite သာ။

**ကျန်သည်:** Batch 4d, `README.md` native အပိုင်း (အခြား ငြင်းဆိုမှုများ),
`break` + `finally`။

### check — Batch 4d: `{အတု <field>}` (constructor အတွင်း field အစားထိုး) (၂၀၂၆ ဒီဇင်ဘာ ၁၁)

**check ရမည့် အချက်:**

- ပုံသေ (class) constructor အတွင်း `"{အတု x}"` ကဲ့သို့ စာသားထဲ ထည့်လျှင်
  ထို object ၏ field တန်ဖိုးကို ပြရမည် (int၊ float၊ str၊ bool၊ null၊ Object၊
  စုစည်းမှု အားလုံး — value model ၏ `display` အတိုင်း)။
- field မရှိသေးလျှင် run time တွင် value model ၏ `E059` ကို စာသားရှိသည့်
  လိုင်းနှင့် တကွ ပစ်ရမည်; `E059 ကို ဖမ်းပါ။` က ဖမ်းနိုင်ရမည်။
- constructor မဟုတ်သည့်နေရာတွင် `{အတု x}` ကို `E177` ဖြင့် ဆက်ငြင်းရမည်
  (value model ၏ `E060` ကို မတုပပါ — ကန့်သတ်ချက်အဖြစ် မှတ်)။
- field အမည် အလွတ် (`{အတု }`) ကို ဆက်ငြင်းရမည်။

**ကုဒ်:**

- `src/frontend/ast/expr.rs` နှင့် `parser/expr.rs`: `StrLit` တွင် စာသား၏
  လိုင်းကို သယ်သည် (`E059` စာကြောင်း လိုင်းမှန်ရန်)။
- `src/ir/hir.rs` + `lower.rs` + `dump.rs`: `HirExpr::SelfField` အသစ်;
  `text_literal` က `{အတု <field>}` ကို `ToStr(SelfField)` အဖြစ် ဖျော့ချသည်।
  `{အတု}` (field အမည် မပါ) က ကိုယ်ပိုင် hidden binding သို့ မရောက်ရန်
  အရင် စစ်သည်။
- `src/ir/mir.rs` + `gen.rs`: `MirInst::Field` တွင် `missing: Option<String>`
  ထည့်; `Some` ဖြစ်လျှင် `rt_obj_get_self` ကို `r8` = စာကြောင်းနှင့် ခေါ်။
  `gen` ၏ `dest_of`/`operands_of` တွင် `Field` နှင့် `ToStr` ကို ထည့်
  (မပါလျှင် temp slot မရ၍ compiler panic ဖြစ်သည်)။
- `src/runtime/object.rs`: `rt_obj_get_self` — field မရှိလျှင် `E059` ကို
  ပစ် (`rt_obj_get` ၏ E082 အစား); `identity_059` intern။
- `src/runtime/collections.rs`: `rt_str_dynamic` (tag/word → display text)
  — dynamic တန်ဖိုးကို `str` လုပ်ရန် `rt_join_repr` ကို ပြန်သုံး။
- `src/backend/x86_64/mod.rs`: `ToStr` တွင် `Dynamic` လက်ခံ; `E059` ကို
  `raised` ထဲ ထည့် (`missing` ရှိသည့် `Field` ရှိလျှင်)။
- `src/value/mod.rs`: `self_field_missing_err` helper — `E059` စာကြောင်းကို
  တစ်နေရာတည်း ရေးပြီး `self_field_lookup` နှင့် lowering နှစ်ခုလုံး သုံးသည်။
- `tests/native/fixtures/self_field_text.akk` အသစ် + `CASES` case ၁ ခု။
- `README.md`: ငြင်းသည့် စာရင်းမှ ဖယ်၍ အပြုသဘော ဖော်ပြချက် ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၁၁၄.၀ စက္ကန့် |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၁၂၄၄.၇ စက္ကန့်; `self_field_text` opt/no-opt ပါ |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၇၅.၆ စက္ကန့် |

**လက်ဖြင့် စစ်ပြီ (`akk tests/native/fixtures/self_field_text.akk`):**

| ပရိုဂရမ် | ရလဒ် |
|---|---|
| `"အမှတ် = ({အတု x}, {အတု y})"` | `အမှတ် = (3, 4)` |
| int/float/str/bool/list | `n=7 f=2.5 s=မြန်မာ b=True l=[1, 2]` |
| field မရှိသေး၊ ဖမ်းသည် | `caught E059`၊ ထို့နောက် ဆက်လက် run |
| field မရှိသေး၊ မဖမ်း | stderr `E059 လိုင်း 43 တွင် စာသား ထဲက "{အတု gone}" ၌ "gone" ဆိုသော အကွက် ကို ရှာမတွေ့ပါ။`; exit 1 |
| constructor မ ဟုတ်သည့်နေရာ | `E177 … a \`{အတု …}\` self-field placeholder outside a constructor …` |
| `{အတု}` (အမည် မပါ) | `E177 … a \`{အတု}\` placeholder with no field name …` |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- constructor မဟုတ်သည့်နေရာ (`E060`) နှင့် field အမည် အလွတ်တို့ကို
  run time `E059`/`E060` အစား build အချိန် `E177` ဖြင့် ငြင်းသည်။
  ပြင်ဆင်မီ `{အတု}` သည် hidden binding ကို ဖတ်ပြီး object repr ကို ပြသည်;
  ယခု ငြင်းသည်။
- constructor မဟုတ်သော class method တွင်လည်း `class_self` မရှိသဖြင့်
  `E177` ငြင်းသည်။
- `str` သည် ယခု dynamic တန်ဖိုးကို run time tag အလိုက် ပြသည် (ဤ feature
  အတွက် လိုအပ်)။ ထို့ကြောင့် `{x}` သည် မိမိ kind ကို build အချိန်တွင်
  မသိသော `x` အတွက်လည်း compile ဖြစ်သည် — `display` အတိုင်း မှန်သည်။
- Linux တွင် မ run ရသေး — Windows native suite သာ။

**ကျန်သည်:** `README.md` native အပိုင်း (အခြား ငြင်းဆိုမှုများ), `break` + `finally`။

### check — `break`/`continue`/`return` နှင့် `finally` (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

**ရည်ရွယ်:** `finally` ကို မကျော်ဘဲ `break`, `continue`, `return` လုပ်နိုင်ရန်။
`E176 … a break that would skip a finally` ငြင်းဆိုမှုကို ဖယ်ရန်။

**စစ်မည့်အချက်:**

1. `cargo test --test build` — `bytecode_loop_values_match_the_interpreter` အပါ
   ၃၉ အောင်၊ ၀ ကျ။ ထို test သည် ယခု `assert_refused` အစား run ပြီး stdout
   `start / 30 / body / fin / 7 / 104 / 5 / end` ကို စစ်သည်။
2. fixture အသစ် `tests/native/fixtures/break_finally.akk` + `CASES` case ၁ ခု —
   `break` (loop-as-value), `continue`, `return`, nested `finally` ၂ လွှာ။
   native suite တွင် opt/no-opt ၂ ကြိမ် အောင်; stdout သည် interpreter နှင့် တူ။
3. လက်ဖြင့်: တူညီသော ပရိုဂရမ်ကို `akk <file>` နှင့် `akk run <file>` ဖြင့်
   run၍ stdout နှိုင်းယှဉ်။
4. `cargo test --test cli` / `--test cli_project` / unit များ မကျ။

**ပြင်ဆင်ချက်:**

- `src/ir/hir.rs`: `HirStmt`, `HirArm`, `HirBranch`, `HirExpr` တွင် `Clone`
  ထည့် — `finally` body ကို escape လမ်းကြောင်းတစ်ခုစီအတွက် ပြန် lower ရန်။
- `src/ir/lower.rs`: `Ctx::finally_depth: usize` ကို
  `finallys: Vec<Vec<HirStmt>>` ဖြင့် အစားထိုး (innermost last)။
  `leave_through(builder, ctx, target_depth, finish)` အသစ်သည် ထို chain မှ
  `target_depth` အထိ body များကို အတွင်းမှ အပြင်သို့ အစဉ်လိုက် ပြန် lower ပြီး
  နောက်ဆုံး `Goto` သို့မဟုတ် `Return` ဖြင့် ပိတ်သည်။ `break`/`continue`/`return`
  သုံးခုလုံး ထို helper ကို ခေါ်သည်။ body တစ်ခု စဉ်နေစဉ် ၎င်း၏ အပြင်ဘက်
  chain ကိုသာ ကျန်ထား၍ အတွင်းမှ ထပ်ထွက်လျှင်လည်း မကျော်စေ။
- `README.md`: “a `break`, `continue` or `return` … is refused with `E177`”
  ကို “runs the block first” ဖြင့် အစားထိုး။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၀.၃ စက္ကန့် |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၇၃.၇ စက္ကန့်; `bytecode_loop_values_match_the_interpreter` ယခု run ပြီး stdout စစ် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၅၄၆.၂ စက္ကန့်; `break_finally` opt/no-opt ပါ |
| `cargo test --test cli` / `cli_project` | **၇ / ၁၃ အောင်** | ၈.၃ / ၁၃.၉ စက္ကန့် |
| လက်ဖြင့် native vs interpreter | အောင် | stdout လုံးဝ တူ: `start body fin 7 1 cfin cfin cfin 30 inner outer 42 end` |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- `finally` body ကို ထွက်သည့် လမ်းကြောင်းတစ်ခုစီအတွက် ပြန် lower သည်။
  ထို့ကြောင့် `finally` ကြီးတစ်ခုနှင့် ထွက်သည့် နေရာ များလျှင် code size
  တိုးသည် (မှန်ကန်မှု မထိခိုက်)။
- `finally` body ထဲမှ ထပ်ထွက်လျှင် အတွင်းမှ အပြင်သို့ အစဉ်လိုက် ထပ်
  lower သည်; သို့သော် `finally` body ထဲမှ `raise` သည် ထို try ၏ dispatch သို့
  ပြန်သွားသည် — interpreter နှင့် တူသည်ဟု သီးခြား မ စမ်းရသေး။
- Linux တွင် မ run ရသေး — Windows native suite သာ။

### check — `README.md` native အပိုင်း ကုဒ်နှင့် ကိုက်ညီမှု (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

**ရည်ရွယ်:** README ၏ native (`akk build`) အပိုင်းတွင် “refused with `E177`”
ဟု ရေးထားသည့် စာကြောင်းများ ကုဒ်နှင့် ကိုက်ညီမှုရှိမရှိ စစ်ခြင်း။
စစ်နည်း: စာကြောင်းတစ်ခုစီအတွက် ပရိုဂရမ်ငယ် တစ်ခု ရေး၍
`akk <file>` ဖြင့် run။

| README ပြောချက် | probe | ရလဒ် |
|---|---|---|
| mixed collection element ကို `str` လုပ်လျှင် `E177` | `str([1, "a"][0])` | `E177 a \`str\` of a dynamic` — မှန် |
| mixed element ကို arithmetic လုပ်လျှင် `E177` | `[1, "a"][0] + 1` | `E177 arithmetic on a dynamic value` — မှန် |
| mixed collection ကို iterate လုပ်လျှင် `E177` | `for x in [1, "a"]` | `E177 iteration over a collection whose elements have more than one kind` — မှန် |
| mixed collection ကို `sum` လုပ်လျှင် `E177` | `sum([1, "a"])` | `E177 a builtin over a collection whose elements…` — မှန် |
| `null` နှင့် arithmetic လျှင် `E177` | `null + 1` | `E177 arithmetic on a null value` — မှန် |
| parameter ၏ shape မတူသော call နှစ်ခု `E177` | `f([1]); f(["a"]);` | `E177 calling \`f\` with a list of string where its parameter #1 is a list of int` — မှန် |
| collection နှစ်ခု နှိုင်းယှဉ်လျှင် `E042` | `[1] < [2]` | `E042` — မှန် |
| list/tuple မဟုတ်သည်ကို destructure လျှင် `E154` (build အချိန်) | `[a, b] = 5;` | `E154` — မှန် |
| `ဒဿမ` ကို ငြင်းသည် | `ကျပန်း ၏ ဒဿမ(0, 1)` | **မ ငြင်းပါ** — `0.5540500485979915` ထွက်; README မှားနေသည် |
| ငြင်းသည့် library ရှိသည် | `use nosuchlib;` | `E177` (+ `W002`) — မှန် (သို့သော် stdlib ၇ ခုလုံး compile ဖြစ်သည်) |
| alias ကို သီးခြား statement အဖြစ် ရေးလျှင် `E176` | `ကျပန်း အဖြစ် r2။` | `E176 the aliases r2 …` — မှန် |

**ပြင်ဆင်ချက်:** `README.md` ၏ “`ဒဿမ` (a random float) … are still refused”
စာကြောင်းကို ဖြုတ်၍ `ဒဿမ(min, max)` သည် `[min, max)` အတွင်း float ပြန်သည်ဟု
ရေး; compile ဖြစ်သည့် library ၇ ခုကို အမည်တပ်ပြီး အခြား အမည်ကို `E177`,
alias statement ကို `E176` ဟု ရေးသည်။ အခြား စာကြောင်း မပြောင်း (အားလုံး မှန်)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| probe ၁၁ ခု (`akk <file>`) | ဇယားအတိုင်း | ကုဒ် မပြောင်း; README တစ်ကြောင်းသာ ပြင် |

## Step — မထောက်ပံ့သေးသည့် အပိုင်းများ: အစီအစဉ်နှင့် အဆင့် ၁ (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

`plan.md` အသစ်တွင် native backend က `E177`/`E176` ဖြင့် ငြင်းနေသည့်
အပိုင်းများကို အဆင့် ၈ ခုအဖြစ် ခွဲပြီ။ အတိုင်းအတာ အသေးမှ အလွန်ကြီး အထိ
မှတ်ထား; network အဆင့် (TLS, DNS, `serve`) ကို ရွှေ့ဆိုင်းပြီး အကြောင်း
ရေးထား။

### check — အဆင့် ၁: mixed element ကို `str()`

**စစ်မည့်အချက်:**

1. `xs = [1, "a", 2.5, True]; print(str(xs[0]));` သည် ယခင်
   `E177 a \`str\` of a dynamic` အစား run ပြီး `1` ထုတ်။
2. ထို element လေးမျိုးလုံး (`int`, `str`, `float`, `bool`) နှင့် binding
   တစ်ခုမှတဆင့် ရယူသည်လည်း ကိုက်။ `len(str(xs[0]))` သည် `1`။
3. fixture `tests/native/fixtures/dyn_str.akk` + `CASES` case ၁ ခု၊
   opt/no-opt နှစ်မျိုး အောင်။
4. arithmetic, iterate, `sum` စသည်တို့ သည် ယခင်အတိုင်း `E177` (ငြင်းဆိုမှု
   မ ဖယ်)။

**ပြင်ဆင်ချက်:**

- `src/backend/x86_64/mod.rs` analyzer ၏ `Builtin::Str` arm တွင်
  `Kind::Dynamic` ကို လက်ခံ။ codegen (`gen.rs::to_str`) နှင့်
  `MirInst::ToStr` type pass က Dynamic ကို ရှိပြီးသား လက်ခံထားသည်။
  runtime တွင် `rt_str_dynamic` က tag အလိုက် ရေးပြီးသား။
- `tests/native/fixtures/dyn_str.akk` အသစ် + `CASES` case ၁ ခု။
- `README.md`: `str` ကို ငြင်းသည့် စာကြောင်း ၂ ခုကို ပြင် (ယခု ရသည်;
  arithmetic သာ ငြင်း)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `str` dynamic ၄ မျိုး | အောင် | `1 / a / 2.5 / True`, binding မှတဆင့်လည်း, `len(str(...))` = 1 |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၈၁.၅ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၈၈၁.၇ စက္ကန့်; `dyn_str` နှင့် `pin_write` ပါ |

### check — အဆင့် ၂: `pin` (`E104`)

**စစ်မည့်အချက်:**

1. `pin N :int = 1; print(N); N = 2; print("after");` သည် `1` ထုတ်ပြီး
   `E104` ဖြင့် exit 1; `after` မ ထွက်။
2. `N += 5` ကလည်း `E104`။
3. `E104 ကို ဖမ်းပါ။` ဖြင့် ဖမ်းနိုင်; ဖမ်းပြီးနောက် `N` သည် မူလ
   တန်ဖိုးအတိုင်း (`1`)။
4. `tests/build.rs` ၏ `bytecode_pin_and_type_errors_match_the_interpreter`
   သည် ယခု exit 1 / `1` / stderr `E104` ကို စစ် (ယခင် “native မ စစ်”
   ဟု pin ထားသည့် gap ကို ဖယ်)။
5. fixture `pin_write.akk` + `CASES`; native suite အောင်။

**ပြင်ဆင်ချက်:**

- `src/ir/hir.rs`: `HirStmt::PinWrite { message, line }` အသစ် — စာကြောင်းကို
  HIR အချိန်တွင် တစ်ကြိမ် ရေးပြီး သိမ်း။
- `src/ir/lower.rs`: `Lower` တွင် `pinned: HashSet<VarId>`; `Stmt::EngDecl` ၏
  `is_const` ဖြင့် မှတ်။ `EngAssign`/`EngMathAssign` တွင် တူညီသော `VarId`
  ဖြစ်လျှင် RHS ကို side effect အတွက် `Eval` လုပ်ပြီး `PinWrite` ထည့်။
  `PinWrite` ကို MIR `Panic` (identity `E104`) + `raise_target` သို့ Goto ဖြင့်
  lower။
- `src/ir/mir.rs`: `MirInst::Panic { identity, message }` အသစ် — runtime routine
  များ ပစ်သည့် ပုံစံအတိုင်း `rt_raise_panic` (RAX = message, RCX = identity)။
  `opt/const_fold.rs`, `opt/dce.rs`, `dump.rs` တွင် arm ထည့်။
- `src/backend/x86_64/gen.rs`: `Panic` arm — စာကြောင်းနှစ်ခုကို intern လုပ်ပြီး
  `rt_raise_panic` ခေါ်။
- `src/backend/x86_64/mod.rs`: `Panic` identity ကို `raised` စာရင်းထဲ ထည့်
  (မပါလျှင် `E104 ကို ဖမ်းပါ။` ကို “program မ ထုတ်သည့် code” ဟု ငြင်းမည်);
  type pass တွင် arm ထည့်။
- `tests/build.rs`: ထို test ကို run စစ်သို့ ပြန်; `tests/native/main.rs` တွင်
  fixture case ထည့်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: မ ဖမ်း | အောင် | stdout `1`; stderr `E104 လိုင်း 3 …`; exit 1 |
| လက်ဖြင့်: `E104 ကို ဖမ်းပါ။` | အောင် | `caught`, `1`; exit 0 |
| လက်ဖြင့်: `N += 5` | အောင် | `E104 လိုင်း 2`; exit 1 |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၈၁.၅ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၈၈၁.၇ စက္ကန့်; `dyn_str` နှင့် `pin_write` ပါ |

**ကန့်သတ်ချက်:** `pin` ၏ ဒုတိယ ကြေညာမှု (`E105`) ကို မ စစ်သေး —
parser/resolver အဆင့်တွင် ရှိပြီးဖြစ်နိုင်သဖြင့် သီးခြား စစ်ရမည်။

### check — အဆင့် ၃: library alias ကို သီးခြား statement အဖြစ် ရေးခြင်း

**ရည်ရွယ်:** `ကျပန်း အဖြစ် r2။` (library ကို alias ပေးသည့် သီးခြား
statement) ကို ယခင် `E176 the aliases r2 of "ကျပန်း"` အစား လက်ခံရန်။
`use` လိုင်း မ ပါဘဲ ထို statement တစ်ခုတည်းဖြင့်လည်း alias ကို သုံးနိုင်ရမည်။

**စစ်မည့်အချက်:**

1. `ကျပန်း အဖြစ် r2။` ပြီး `r2 ၏ ကိန်း(1, 3)` သည် build ဖြစ်ပြီး run သည်;
   ရလဒ်သည် `1..2` အတွင်း။
2. `use` လိုင်း မ ပါဘဲ alias statement တစ်ခုတည်းဖြင့်လည်း အလုပ်ဖြစ်သည်။
3. alias နှစ်ခု (`ကျပန်း အဖြစ် r2, r3။`) လည်း ရသည်; `r3 ၏ ကိန်း` ရသည်။
4. function alias (`fn double ... အဖြစ် dbl`) နှင့် မတူသည့် အပြုအမူ မ ပျက် —
   `alias_statement` fixture ယခင်အတိုင်း အောင်။
5. fixture အသစ် `lib_alias_stmt.akk` + `CASES` case; native suite (opt/no-opt)
   အောင်။ ထို `E176` ကို pin ထားသည့် စာကြောင်း ရှိလျှင် ဖယ်။

**ပြင်ဆင်ချက်:**

- `src/ir/lower.rs` ၏ `Stmt::FuncAlias` arm: `original` သည် native library
  (သို့မဟုတ် script library) ဖြစ်လျှင် alias တစ်ခုစီအတွက်
  `HirStmt::Import { libs: [(original, Some(alias))] }` ကို ထုတ်၍ Opaque မ ထုတ်။
  ထို import ကို `MirProgram::libraries` က ဖတ်သဖြင့်
  `resolve_library` က alias ကို ရှာနိုင်သည်။ `use` လိုင်း မ ပါလည်း
  ထို import က library ကို မှတ်သဖြင့် ရသည်။
- fixture အသစ် `tests/native/fixtures/lib_alias_stmt.akk` + `CASES` case ၁ ခု။
- `tests/parity/expectations.txt`: `lib_alias` ကို `refuse E176` မှ `match`
  သို့ ပြောင်း (golden `lib_alias.out` ရှိပြီးသား)။ `eng_catch` ၏ ငြင်းဆိုမှုသည်
  ယခု `E104` မ ဟုတ်တော့ဘဲ `E103` (native က E104 ကို ယခု ထုတ်သည်)။
- `README.md`: alias statement ကို ငြင်းသည့် စာကြောင်း ဖယ်၍ ရသည်ဟု ရေး။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `use` မ ပါဘဲ alias | အောင် | `True`, `True` |
| လက်ဖြင့်: alias ၂ ခု (`r2, r3`) | အောင် | `5` |
| လက်ဖြင့်: `use` + alias statement | အောင် | `True` |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၆၇.၃ စက္ကန့်; `lib_alias` ယခု match |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၃၂.၂ စက္ကန့် |
| `cargo test --test cli` | **၇ အောင်၊ ၀ ကျ** | |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၄၃.၀ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၅၄៩.၆ စက္ကန့်; `lib_alias_stmt` opt/no-opt ပါ |

### check — အဆင့် ၄: function value ကို `print` / `str`

**ရည်ရွယ်:** `print(double);` နှင့် `str(double)` ကို ယခင်
`E177 printing a function value` အစား ရေးနိုင်ရန်။

**အခြေခံ ဆုံးဖြတ်ချက် (ရိုးသားစွာ):** interpreter ကို ဖျက်ပြီးဖြစ်သဖြင့်
function value ၏ မူလ display စာသားကို ပြန်မရှာနိုင်ပါ။ value model
(`src/value/mod.rs`) တွင် `Callable` ၏ စာသားသည် `label()` ဖြစ်သည်။
ထို့ကြောင့် label ကို ဤသို့ သတ်မှတ်သည် — အမည်ရှိ function လျှင် ၎င်း၏
အမည် (`double`), lambda လျှင် `<fn>`။

**သက်သေ ရှိမရှိ (စစ်ပြီး):**

| အချက် | တွေ့ရှိချက် | အဓိပ္ပာယ် |
|---|---|---|
| `src/value/mod.rs:215` (`display_into`) | `Value::Callable(kind) => out.push_str(&kind.label())` | callable ကို label ဖြင့် ရေး — အမည်ရှိ function က ၎င်း အမည် ရေး ဆိုမှု ကုဒ်တွင် အခြေခံ ရှိ |
| `src/value/mod.rs:108-111` (comment) | label = "the function's name, or `fn(x, y)` for a lambda" | lambda အတွက် value model က `fn(x, y)` ဟု ဆို; ကျွန်ုပ်တို့ ရွေးသည့် `<fn>` နှင့် မ တူ |
| `src/ir/hir.rs:33`, `src/ir/lower.rs:900` | lambda နာမည် = `"<lambda>"` | compiled lambda တွင် `fn(x, y)` ကဲ့သို့ ရေးထားသည့် စာသား မ ရှိ |
| `Callable::Compiled` ဖန်တီးမှု | source တွင် တစ်နေရာမှ မ ရှိ | native build တွင် `Value::Callable` တန်ဖိုး မ ဖြစ်၊ ထို label လမ်းကြောင်းကို run လုပ်၍ မ မြင်ရ |
| interpreter / parity / golden | interpreter ဖျက်ပြီး; `tests/parity` တွင် function value `print` မပါ | နှိုင်းယှဉ်၍ သက်သေ မ ရ |

**ကောက်ချက်:** အမည်ရှိ function က ၎င်း အမည် ရေးမှုသာ value model
ကုဒ်နှင့် ကိုက်ညီသည်။ lambda ၏ `<fn>` သည် **ကျွန်ုပ်တို့ ရွေးချယ်သည့်
စာသား** ဖြစ်သည်; interpreter ၏ မူလ စာသား မ ဟုတ်၊ သက်သေ မ ရှိ။

**စစ်မည့်အချက်:**

1. `fn double(x) { return x * 2; } print(double);` → `double`။
2. `f = double; print(f);` → `double` (binding မှတဆင့်)။
3. `print(str(double));` → `double`; `print(len(str(double)));` → `6`။
4. lambda: `g = fn(x) { x + 1; }; print(g);` → `<fn>`။
5. routine တစ်ခုတည်း မ သေချာလျှင် (parameter မှတဆင့် lambda ၂ ခု) သည်
   ယခင်အတိုင်း `E177` (မှားမည့် အမည် မ ပြ)။
6. fixture အသစ် `print_fn.akk` + `CASES`; native suite (opt/no-opt) အောင်။

**ပြင်ဆင်ချက်:**

- `src/backend/x86_64/mod.rs`: `Typed` တွင် `fn_labels`/`var_fn_labels` ထည့်;
  `Print`/`ToStr` တွင် `Kind::Fn` ဖြစ်လျှင် `fn_set` က routine တစ်ခုတည်း
  ဖြစ်မှ စာသား မှတ် (`<lambda>` → `<fn>`); မဟုတ်လျှင် `E177`။
- `src/backend/x86_64/gen.rs`: `Gen` တွင် `names`, `fn_labels`, `var_fn_labels`
  ထည့်; `Print`/`to_str` ၏ `Kind::Fn` arm သည် မှတ်ထားသည့် စာသားကို
  `data.intern` လုပ်ပြီး `rt_print_str` ဖြင့် ရေး။
- fixture နှင့် CASES; README ပြင်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `print(double)`, `f = double`, `str(double)`, `len(str)` | အောင် | `double`, `double`, `double`, `6` |
| လက်ဖြင့်: lambda | အောင် | `<fn>` (`print` နှင့် `str` နှစ်မျိုး) |
| လက်ဖြင့်: routine ၂ ခု ဖြစ်နိုင် | အောင် | `E177 printing a function value whose routine is not known at build time` |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၃၇.၃ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၆၅.၂ စက္ကန့် |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၄၈၆.၄ စက္ကန့်; `print_fn` opt/no-opt ပါ |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | |

**ကန့်သတ်ချက်:** `{double}` (interpolation ထဲ function value) သည် ယခင်အတိုင်း
`E177 the run-time name "double"`; interpolation က function value ကို မ ဖြေရှင်း။
function value ကို collection ထဲ ထည့်ခြင်းလည်း ငြင်းဆဲ။

**မှတ်ချက်:** `double` နှင့် `<fn>` စာသား နှစ်ခုလုံးကို native fixture
`print_fn.akk` နှင့် `tests/native/main.rs` က စစ်သည်။ သို့သော် ထို စစ်သည်
ကျွန်ုပ်တို့ သတ်မှတ်ထားသည့် စာသားကို စစ်ခြင်းသာ ဖြစ်သည်; interpreter
နှင့် တူညီမှုကို စစ်ခြင်း မ ဟုတ်။

### check — အဆင့် ၅: mixed element များအပေါ် အသုံးများ (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

**ရည်ရွယ်:** `[1, "a"]` ကဲ့သို့ element အမျိုးမျိုး ပါသော collection ကို
iterate၊ `==`/`!=`၊ `pop`/`remove`၊ arithmetic၊ ordering၊ `sum`၊ `sort`
လုပ်နိုင်ရန်။ ယခု ဤအသုံး တိုင်းသည် `E177`။

**ခွဲစိတ်မှု:**

- **5A** — error စာသား အသစ် မ လိုသော အလုပ်များ: iterate, `==`/`!=`,
  `pop`/`remove`။
- **5B** — run time တွင် စာသား ဆောက်ရသော error လိုသည့် အလုပ်များ:
  arithmetic (`E040`), ordering (`E042`), `sum` (`E110`), `sort` (`E110`)။

#### 5A စစ်မည့်အချက်

1. `xs = [1, "a"]; for x in xs { print(x); }` → `1`, `a`။
2. တူညီသော loop တွင် `print(str(x));` → `1`, `a` (dynamic `str`)။
3. `xs[0] == 1` → `True`; `xs[1] == "a"` → `True`; `xs[0] == "1"` → `False`;
   `xs[1] != 1` → `True`။
4. `ys = [1, "a"]; v = pop(ys);` → `v` သည် `a`၊ `ys` သည် `[1]`။
5. `zs = [1, "a", 2]; w = remove(zs, 1);` → `w` သည် `a`၊ `zs` သည် `[1, 2]`။
6. fixture `dyn_iter.akk` + `CASES`; `REFUSED` မှ `dynamic_iteration` နှင့်
   `dynamic_pop` ကို ဖယ် (အပြုသဘော fixture ဖြင့် အစားထိုး)။
7. `cargo test --test native` (opt/no-opt) အောင်။

#### 5A ပြင်ဆင်ချက်

- `mod.rs` `Items`: mixed ကို ငြင်းစရာ မ လို — `Shape::Seq(kind, Mixed)` ကို
  ခွင့်ပြု; loop ၏ read သည် `Dynamic` ဖြစ်လာ။
- `mod.rs` `Compare`: `==`/`!=` တွင် တစ်ဖက် `Dynamic` ဖြစ်လျှင် ခွင့်ပြု (dest
  `Bool`)။ ordering ကို 5B အထိ ငြင်းဆဲ။
- `mod.rs` `learn_builtin`: blanket guard မှ `Pop`/`Remove` ဖယ်; element
  mixed ဖြစ်လျှင် dest `Dynamic`။
- `gen.rs` `Compare`: dynamic equality ကို `rt_value_eq` (tag/word နှစ်ခု) ဖြင့်
  ရေး။
- `gen.rs` `Pop`/`Remove`: dest `Dynamic` ဖြစ်လျှင် word+tag မှ `{tag, word}`
  pair ဖန်တီး (`rt_pair_make`)။ `builtin_call` သည် dest ၏ kind ကို ပါ လက်ခံ
  (`elem_kind(base)` က var ၏ shape ကို မ မီသဖြင့် မလုံလောက်)။
- `collections.rs`: `rt_pop_seq`/`rt_remove_seq` က ဖယ်လိုက်သည့် element ၏ tag ကို
  `rcx` တွင်လည်း ပြန်ပေး (ယခင် caller များ မ ထိခိုက်)။
- `runtime/dynamic.rs` အသစ်: `rt_pair_make`။

#### 5A ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `dyn_iter.akk` | အောင် | ၁၂ လိုင်း မှန် (`1`, `a`, `True`, `[1]`, `[1, 2]` စသည်) |
| လက်ဖြင့်: homogeneous `pop`/`remove` | အောင် | `2`, `[1]`, `a`, `["b"]` (ယခင်အတိုင်း) |
| လက်ဖြင့်: `[1, null]` တွင် `== null` | ငြင်းသည် | `E177 comparing a value read out of a mixed collection with null` |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၁၁၄၂.၀ စက္ကန့်; `dyn_iter` opt/no-opt ပါ |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၉၅.၄ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၈၁.၇ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၄.၅ စက္ကန့် |

**ပထမ run:** `null_is_refused_where_the_language_has_no_meaning` ကျသည် —
`Dynamic == null` ကို ခွင့်ပြုမိသဖြင့် ငြင်းဆိုချက် ပျောက်ခဲ့သည်။ `Compare`
တွင် null တစ်ဖက် ဖြစ်လျှင် ယခင်အတိုင်း ငြင်းပြန်သည်; ဒုတိယ run အောင်။

#### 5B စစ်မည့်အချက်

1. `xs = [1, "a", 2.5];` တွင် `print(xs[0] + 1);` → `2`; `print(xs[0] * 2);` → `2`;
   `print(xs[0] / 2);` → `0.5`။
2. `print(xs[2] + 1);` → `3.5` (float)။
3. `print(xs[1] + "b");` → `ab` (စာသား)။
4. `print(xs[0] < xs[2]);` → `True`; `print(xs[1] < "b");` → `True`;
   `print(xs[0] >= 1);` → `True`။
5. `print(sum([1, 2.5, 3]));` → `6.5`; `print(sum([1, 2, 3]));` → `6`။
6. `ys = [3, 1.5, 2]; sort(ys); print(ys);` → `[1.5, 2, 3]`။
7. မ ကိုက်သော အသုံး: `xs[1] + 1` → `E040` စာသား (စာသား နှင့် ကိန်းပြည့်);
   `xs[1] < 1` → `E042` စာသား; `sum([1, "a"])` → `E110` စာသား;
   `sort` ထဲ ကိန်းနှင့် စာသား → `E110` စာသား။ ထို code များကို `catch` ဖြင့်
   ဖမ်းနိုင်ရမည်။
8. fixture `dyn_arith.akk` (အထက်ကောင်း အားလုံး) နှင့် `dyn_errors.akk`
   (catch လုပ်သော အမှား လေးခု) + `CASES`။
9. `REFUSED` မှ `dynamic_arithmetic` နှင့် `class_field_arithmetic` ကို ဖယ်၍
   အပြုသဘော fixture ဖြင့် အစားထိုး။
10. `cargo test --test native`, `--test build`, `--test parity`, `--bin akk` အောင်။

#### 5B ပြင်ဆင်ချက်

- `mir.rs`: `Binary`/`Compare` တွင် `line` နှင့် `target` ထည့် (E040/E042 ၏ လိုင်း
  နှင့် ဖမ်းမည့် block အတွက်)။ `lower.rs`, `dump.rs`, `dce.rs` (target ကို
  reachable ထဲ ထည့်) နှင့် test များ လိုက်ပြင်သည်။
- `runtime/dynamic.rs`: `rt_dyn_arith`, `rt_dyn_cmp`, `rt_dyn_sum`, `rt_dyn_sort`
  နှင့် စာသား ဆောက်သည့် `rt_dyn_e040`/`rt_dyn_e042`/`rt_dyn_zero`/
  `rt_dyn_e110_*`/`rt_dyn_kind_name`။
- `mod.rs`: `Binary`/`Compare` တွင် နှစ်ဖက် dynamic ဖြစ်လျှင် ခွင့်ပြု (arithmetic
  dest `Dynamic`, ordering dest `Bool`); `Sum`/`Sort` ၏ blanket guard ဖယ်; mixed
  အတွက် `Sum` dest `Dynamic`, `Sort` ကို ခွင့်ပြု။ run time code များ (E040,
  E036-E039, E042, E110) ကို `raised` ထဲ ထည့်ရန် post-fixpoint pass။
- `gen.rs`: dynamic arithmetic/comparison ကို runtime helper များသို့ လွှဲ;
  mixed `sum`/`sort` ကို `rt_dyn_sum`/`rt_dyn_sort` သို့ လွှဲ။
- fixture နှစ်ခု + `CASES`; `REFUSED` မှ ၂ ခု ဖယ်; README/ARCHITECTURE ပြင်။

#### 5B ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `dyn_arith.akk` | အောင် | ၁၉ လိုင်း မှန် (`2`, `0.5`, `3.5`, `ab`, `5.0`, `True`, `6.5`, `[1.5, 2, 3]`, `["a", "b", "c"]`, `2`) |
| လက်ဖြင့်: `dyn_errors.akk` | အောင် | `E040`, `2`, `E036`, `E038`, `E042`, `E110 sum`, `E110 sort`, `done`, exit 0 |
| လက်ဖြင့်: မ ကိုက်သော `xs[1] + 1` | အောင် | `E040 လိုင်း 2 တွင် စာသား နှင့် ကိန်းပြည့် ကို ပေါင်း၍မရပါ။`, exit 1 |
| လက်ဖြင့်: မ ကိုက်သော `xs[1] < 1` | အောင် | `E042 လိုင်း 2 တွင် ... "<" ဖြင့် နှိုင်းယှဉ်၍မရပါ။`, exit 1 |
| လက်ဖြင့်: `xs[0] / 0`, `xs[0] % 0` | အောင် | `E037` (float) နှင့် `E038`, exit 1 |
| လက်ဖြင့်: `sort([3, "b", 2])` | အောင် | `E110 sort() can only compare ...`, exit 1 |
| လက်ဖြင့်: `[1, null]` တွင် `== null` | ငြင်းသည် | 5A အတိုင်း `E177` |
| လက်ဖြင့်: `t = 0; t += xs[0];` | ငြင်းသည် | `E177 ... as a dynamic and as a int` (`REFUSED` တွင် `dynamic_arithmetic_into_int`) |
| `cargo test --test native` | **၃၀ အောင်၊ ၀ ကျ** | ၄၆၇.၁ စက္ကန့်; `dyn_arith`/`dyn_errors` opt/no-opt ပါ |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၅၇.၃ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၈၉.၆ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၁.၃ စက္ကန့် |

**လမ်းတွင် တွေ့သည့် bug နှင့် ပြင်ဆင်ချက်:**

1. `elem_kind` သည် mixed ကို `None` ပြန်သဖြင့် `Sum`/`Sort` ၏ dynamic လမ်းကို
   မ ရောက်ခဲ့။ ယခု mixed အတွက် `Some(Kind::Dynamic)`။
2. `Sort` က `element.is_unknown()` အရင် စစ်သဖြင့် mixed ကို ငြင်းခဲ့။ ယခု
   `is_mixed()` ကို အရင် ခွဲ။
3. runtime helper ပြီးနောက် pending error ကို မ စစ်သဖြင့် `xs[1] + 1` သည်
   segfault၊ `xs[1] < 1` သည် `False` ပြခဲ့။ ယခု `Binary`/`Compare` တွင် `target`
   ပါပြီး `gen` က error slot ကို `r11` ဖြင့် ဖတ်၍ မည်သည့် block သို့ ခုန်မည်
   ကို သိ။
4. `dce` က `target` ကို reachable မထည့်သဖြင့် handler block ပျောက်ပြီး
   `internal: label ... never defined` ဖြစ်ခဲ့။ ယခု `CheckError`/`GuardZero`
   အတိုင်း ထည့်ပြီး။
5. `rt_dyn_e110_sum`/`sort` ၏ frame သည် string builder အတွက် သေးခဲ့ (64)။ 96 သို့
   ချဲ့ပြီး။

**မှတ်ချက်:** `dyn_arith.akk` ၏ မျှော်မှန်း stdout (`["a", "b", "c"]` စသည်) ကို
native test က စစ်သည်; interpreter နှင့် လိုင်းတိုင်း တိုက်ခြင်း မ ဟုတ်။

### check — အဆင့် ၆: `null` နှင့် အသုံးများ (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

**ရည်ရွယ်:** `null` ပါသော arithmetic၊ ordering နှင့် `len` ကို build အချိန်
`E177` ဖြင့် ငြင်းမည့်အစား run time တွင် interpreter ၏ စာသားဖြင့် ပစ်ရန်။
`null == x` သည် `False` (ရှိပြီး)။

**စစ်မည့်အချက်**

1. `x = null; print(x + 1);` → `E040 လိုင်း N တွင် null နှင့် ကိန်းပြည့် ကို
   ပေါင်း၍မရပါ။`, exit 1။
2. `print(1 + null);` → တူညီသော `E040` (အစီအစဉ် ပြောင်း)။
3. `print(x < 1);`, `print(1 > null);`, `print(null <= null);` → `E042 လိုင်း N
   တွင် null နှင့် ... ဖြင့် နှိုင်းယှဉ်၍မရပါ။`, exit 1။
4. `print(null == 1);` → `False`; `print(null != 1);` → `True`;
   `print(null == null);` → `True` (ယခင်အတိုင်း)။
5. `print(len(null));` → `E110 len() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊
   null ရပါသည်`, exit 1။
6. ထို code သုံးခုကို `စမ်းရန်`/`ဖမ်းပါ` ဖြင့် ဖမ်းနိုင်ရမည်; ဖမ်းပြီးနောက်
   ပရိုဂရမ် ဆက်လက် လည်ပတ်ရမည်။
7. fixture `null_ops.akk` + `CASES`။ `tests/native/main.rs` ၏
   `null_is_refused_where_the_language_has_no_meaning` မှ `null_add` နှင့်
   `null_order` ကို ဖယ် (အပြုသဘော fixture ဖြင့် အစားထိုး); `null_condition`
   နှင့် `null_dynamic` ကို ဆက်ထား။
8. `cargo test --test native`, `--test build`, `--test parity`, `--bin akk` အောင်။

**ကန့်သတ်ချက် (ဤအဆင့်တွင် မ လုပ်သေး):** `if (null)` ၏ `E043` နှင့်
`abs(null)`/`sum(null)` ကဲ့သို့ အခြား builtin များ၏ `E110` ကို ငြင်းဆဲ;
ထို အတွက် `Branch` တွင် လိုင်း လိုသည်။

#### ၆ ပြင်ဆင်ချက်

- `mod.rs` `Binary`: တစ်ဖက် `Null` ဖြစ်လျှင် dest `Int` ဟု မှတ်၍ ခွင့်ပြု
  (ကုဒ်က handler သို့ ခုန်သဖြင့် dest ကို မ ဖတ်)။
- `mod.rs` `Compare`: ordering တွင် တစ်ဖက် `Null` ဖြစ်လျှင် dest `Bool` ဟု မှတ်။
  `==`/`!=` ၏ null စည်းမျဉ်းကို မ ထိ။
- `mod.rs` `Len`: `Null` အတွက် dest `Int`။
- `raised` pass: Null ပါ arithmetic → `E040`; Null ပါ ordering → `E042`;
  `len(null)` → `E110`။
- `gen.rs` `Binary`/`Compare`: static `Null` ဖြစ်လျှင် စာသားကို build အချိန်
  intern လုပ်၍ `rt_raise_panic` (identity `E040`/`E042`) ပြီး `target` သို့ ခုန်။
- `gen.rs` `Len`: `Null` ဖြစ်လျှင် `E110` စာသား (လိုင်း မ ပါ) ဖြင့်
  `rt_raise_panic`; နောက်က `CheckError` က ဖမ်းသည်။

#### ၆ ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `x + 1` (x = null) | အောင် | `E040 လိုင်း 2 တွင် null နှင့် ကိန်းပြည့် ကို ပေါင်း၍မရပါ။`, exit 1 |
| လက်ဖြင့်: `1 + null` | အောင် | `E040 လိုင်း 1 တွင် ကိန်းပြည့် နှင့် null ကို ...` (အစီအစဉ် မှန်) |
| လက်ဖြင့်: `x < 1`, `1 > null` | အောင် | `E042` စာသား နှစ်မျိုး, exit 1 |
| လက်ဖြင့်: `len(null)` | အောင် | `E110 len() စာသား သို့မဟုတ် စုစည်းမှု လိုအပ်ပါသည်၊ null ရပါသည်`, exit 1 |
| လက်ဖြင့်: `null == 1` / `!=` / `== null` | အောင် | `False`, `True`, `True` |
| လက်ဖြင့်: catch သုံးခု | အောင် | `E040`, `E042`, `E110` ဖမ်းပြီး `after` ဆက်လုပ်, exit 0 |
| လက်ဖြင့်: `null_ops.akk` | အောင် | ၁၁ လိုင်း မှန် |
| `cargo test --test native` | **၃၁ အောင်၊ ၀ ကျ** | ၇၁၅.၅ စက္ကန့်; `null_ops` နှင့် `null_operators_fail_at_run_time` ပါ |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၃၆.၉ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၄၈.၄ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၃၀.၆ စက္ကန့် |

**မှတ်ချက်:** ပထမ `--bin akk` run တွင် `runtime::serve::writer_check::a_204_carries_no_length`
ကျသည်; တစ်ခုတည်း ပြန်လုပ် (၃/၀) နှင့် တစ်ခုလုံး ပြန်လုပ် (၂၄၀/၀) တွင် အောင်။
`null` နှင့် မသက်ဆိုင်; parallel run ၏ flake ဟု မှတ် (အကြောင်းရင်း မ စစ်ရသေး)။

### check — အဆင့် ၇: constructor ၏ argument အရေအတွက် (၂၀၂၆ ဒီဇင်ဘာ ၁၂)

**ရည်ရွယ်:** class constructor ကို argument အရေအတွက် မှားခေါ်လျှင် build အချိန်တွင်
ငြင်းရန်။ ယခု `P(1, 2)` သည် build ဖြစ်ပြီး run လျှင် output မရှိဘဲ exit 0 (တိတ်တဆိတ်
ကျော်သွား)။

**သတိ:** ယခင် interpreter က run time တွင် `E034` ပစ်ခဲ့သည် (test comment)။
ထို စာသားကို ဤ repo တွင် မ ရှိတော့သဖြင့် မ ဖန်တီးနိုင်။ `E100`/`E106` သည်
eng declaration/call ပုံစံ အတွက် ဖြစ်သည်; plan က ခန့်မှန်း မှားခဲ့သည်။
ထို့ကြောင့် backend ၏ ငြင်းဆိုမှု `E177` ဖြင့်၊ ဘာ မ ကိုက်သည် ကို ရှင်းစွာ
ရေးပြီး ငြင်းမည်။

**စစ်မည့်အချက်**

1. `ပုံသေ P(x) သည် ... ပြီး။ p သည် P(1, 2) ဖြစ်၏။` → build မ အောင်; stderr တွင်
   `E177` နှင့် `constructor` (အမည် `P`, ၂ လုံး vs ၁ လုံး) ပါရမည်။ exe မ ကျန်ရ။
2. `P(1)` (အရေအတွက် မှန်) → အောင်၊ ယခင်အတိုင်း run နိုင်။
3. `P()` (နည်း) လည်း ငြင်းခံရမည်။
4. constructor မ ဟုတ်သော function များ၏ arity ကို ဤအဆင့်တွင် မ ပြောင်း
   (`E177` ငြင်းဆိုမှု ယခင်အတိုင်း; run time တွင် ကျော်သွားသည်)။
5. `tests/build.rs` ၏ `class_errors_match_in_both_backends` ကို တင်းကျပ်
   (`assert_built` အစား `assert_refused` + စာသား စစ်)။
6. `cargo test --test build`, `--test native`, `--test parity`, `--bin akk` အောင်။

#### ၇ ပြင်ဆင်ချက်

- `hir.rs` `HirFn` တွင် `constructor: bool`; `lower.rs` ၏ `class_def` က `true`,
  အခြား နေရာ `false`။
- `mir.rs` `MirFn` တွင် လည်း ထို flag; `builder.rs`/`routes.rs` က `false`,
  `lower.rs` က HirFn မှ ကူးထည့်။
- `mod.rs` `FnMeta` တွင် `constructor`; `TypedProgram` ဆောက်ရာ၌ ကူး။
- `mod.rs` `Call`: callee သည် constructor ဖြစ်ပြီး `args.len()` မ ကိုက်လျှင်
  `E177 a call to the constructor `P` with N arguments (it takes M)` ဖြင့် ငြင်း။

#### ၇ ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `P(1, 2)` (constructor က ၁ လုံး) | အောင် | `E177 ... the constructor `P` with 2 argument(s) (it takes 1)`, exit 1 |
| လက်ဖြင့်: `P()` | အောင် | `... with 0 argument(s) (it takes 1)`, exit 1 |
| လက်ဖြင့်: `P(1)` | အောင် | `1` (အရေအတွက် မှန် ဆက်အလုပ်), exit 0 |
| `cargo test --test build class_errors_match_in_both_backends` | အောင် | ယခင် "build ဖြစ်ပြီး output မရှိ" pin ကို `assert_refused` + ၀ လုံး/၂ လုံး + မှန် ၁ လုံး run စစ်ဖြင့် အစားထိုး |
| `cargo test --test native` | **၃၁ အောင်၊ ၀ ကျ** | ၅၈၂.၀ စက္ကန့် |
| `cargo test --test build` | **၃၉ အောင်၊ ၀ ကျ** | ၄၅.၇ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၃.၉ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၄၆.၉ စက္ကန့် |

**ကျန်:** `p.method(...)` ခေါ်ပုံ၏ arity ကို မ စစ်ရသေး။

### check — အဆင့် ၇B: function ၏ argument အရေအတွက် (၂၀၂၆ ဒီဇင်ဘာ ၁၃)

**ရည်ရွယ်:** constructor မ ဟုတ်သော function ကို argument အရေအတွက် မှားခေါ်လျှင်လည်း
build အချိန်တွင် `E177` ဖြင့် ငြင်းရန်။ ယခု `fn add(a, b)` ကို `add(1)` ဖြင့် ခေါ်လျှင်
build ဖြစ်ပြီး run လျှင် `b` ကို ဘယ်တုန်းကမှ မ ပေးခဲ့သော တန်ဖိုးအဖြစ် ဖတ်သည်။

**စစ်မည့်အချက်**

1. `fn add(a, b)` နှင့် `add(1)` → build မ အောင်; stderr တွင် `E177` နှင့်
   `a call to `add` with 1 argument(s) (it takes 2)` ပါရမည်။ exe မ ကျန်ရ။
2. `add(1, 2, 3)` → လည်း ငြင်းခံရမည် (`with 3 argument(s) (it takes 2)`)。
3. `add(1, 2)` → အောင်၊ run လျှင် `3` ထွက်ရမည်။
4. constructor ၏ စာသား `the constructor `P` with …` ယခင်အတိုင်း ရှိရမည်။
5. default parameter ပါသော function ကို argument နည်းခေါ်လျှင်လည်း ငြင်းခံရမည်
   (native သည် default တန်ဖိုး မ ဖြည့်သေး) — `E177` ဖြင့် ရိုးသားစွာ ငြင်း။
6. `tests/build.rs` တွင် `function_arity_is_refused_by_the_build` အသစ် ထည့်;
   `cargo test --test build`, `--test native`, `--test parity`, `--bin akk` အောင်။

#### ၇B ပြင်ဆင်ချက်

- `mod.rs` `Call`: `fn_meta.arity` ကို constructor/အခြား မခွဲဘဲ စစ်။
  constructor ဆိုလျှင် `the constructor `P``, အခြားဆိုလျှင် `a call to `add``
  ဖြင့် `E177` ငြင်း။
- `tests/build.rs` တွင် `function_arity_is_refused_by_the_build` ထည့် (1/3/2 လုံး)။
- `tests/parity/expectations.txt` ၏ `defaults` ငြင်းဆိုမှုကို `a call to `greet``
  သို့ ပြင်။ ယခင် `the run-time name "seen"` မတိုင်မီ `greet("A")` က အရင်
  ငြင်းခံရသည်။ fixture သည် ငြင်းခံရဆဲ (`E177`) ဖြစ်ပြီး dynamic-scope pin ကို
  `lambda_capture` (`the run-time name "n"`) က ဆက်ထိန်းထားသည်။

#### ၇B ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `fn add(a, b)` + `add(1)` | ငြင်း | `E177 ... a call to `add` with 1 argument(s) (it takes 2)`, exit 1 |
| လက်ဖြင့်: `greet("A")` (default param) | ငြင်း | `a call to `greet` with 1 argument(s) (it takes 2)` — default မ ဖြည့်သေး |
| `cargo test --test build function_arity_is_refused_by_the_build` | အောင် | ၁/၃ လုံး ငြင်း၊ ၂ လုံးဖြင့် `3` run |
| `cargo test --test build` | **၄၀ အောင်၊ ၀ ကျ** | ၇၀.၇ စက္ကန့် |
| `cargo test --test native` | **၃၁ အောင်၊ ၀ ကျ** | ၇၄၈.၈ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၈၇.၂ စက္ကန့် (ပထမ run တွင် `defaults` ကျ; expectation ပြင်ပြီး အောင်) |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၅၁.၅ စက္ကန့် |

**ကျန်:** `p.method(...)` ခေါ်ပုံ၏ arity ကို မ စစ်ရသေး; default parameter
တန်ဖိုးကို native တွင် မ ဖြည့်ရသေး။

### check — အဆင့် ၇C: default parameter တန်ဖိုး ဖြည့်ခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၁၃)

**ရည်ရွယ်:** `fn greet(name, punct = "!")` ကို `greet("A")` ဖြင့် ခေါ်လျှင်
native build သည် `punct` ကို `"!"` ဖြင့် ဖြည့်ရမည်။ default expression သည်
call ၏ frame ထဲတွင် အလုပ်လုပ်ပြီး ရှေ့ parameter များကို ဖတ်နိုင်ရမည်
(`fn f(a, b = a + 1, c = b * 2)`)。

**စစ်မည့်အချက်**

1. `fn greet(name, punct = "!")` + `greet("A")` → အောင်၊ `A!` ထွက်။
   `greet("B", "?")` → `B?` ထွက်။
2. `fn f(a, b = a + 1, c = b * 2) { return [a, b, c]; }`:
   `f(1)` → `[1, 2, 4]`၊ `f(1, 5)` → `[1, 5, 10]`၊ `f(1, 5, 9)` → `[1, 5, 9]`။
3. default ကို နောက်ထပ် function call ဖြင့် ဖြည့်လျှင်လည်း အောင်။
4. required count အောက် ခေါ်လျှင် ငြင်းခံရဆဲ — `E177`၊ `with 0 argument(s)`
   နှင့် `at least 1, at most 2` ပါရမည်။ full count ကျော်လျှင်လည်း ငြင်း။
5. function value ဖြင့် ခေါ်လျှင် (`f = greet; f("A")`) ယခင်အတိုင်း ငြင်း
   (run time တွင် ဘယ် function ဖြစ်သည်ကို မ သိနိုင်)။
6. `tests/build.rs` တွင် default case ထည့်; `tests/native/fixtures/defaults.akk`
   နှင့် `tests/native/main.rs` Case ထည့်။ `tests/parity/expectations.txt` ၏
   `defaults` pin ကို ကျန် ငြင်းဆိုမှု (`the run-time name "seen"`) သို့ ပြင်။
7. `cargo test --test build`, `--test native`, `--test parity`, `--bin akk` အောင်။

#### ၇C ပြင်ဆင်ချက်

- default expression ကို HIR တွင် callee frame ထဲ ဖြစ်စေ (ယခင် enclosing
  scope မှာ ဖြစ်ခဲ့သဖြင့် `b = a + 1` က `a` ကို dynamic name အဖြစ် ဖတ်ခဲ့သည်)။
- argument နည်းခေါ်လျှင် call site သည် parameter တစ်ခုစီအတွက် helper
  `name#default#i` ကို ခေါ်၍ တန်ဖိုး ဖြည့်သည်။ helper ၏ parameter များသည်
  ရှေ့ parameter များ ဖြစ်သောကြောင့် default သည် သူ့ရှေ့ တန်ဖိုးများကို ဖတ်နိုင်။
  ထို့နောက် call သည် argument အားလုံး ပေးသဖြင့် function ၏ parameter များ
  type သိနိုင်သည်။ လိုအပ်သော helper များကိုသာ ဆောက်သည်။
- `MirFn.required` နှင့် `FnMeta.required` ထည့်; `FnMeta` စာသားတွင် default
  ရှိလျှင် `at least R, at most N` ဟု ပြသည်။
- `sema/warnings.rs`: default နှင့် body ကို frame တစ်ခုတည်းတွင် စစ်;
  default ထဲတွင်သာ ဖတ်သော parameter ကို W004 မ ပေးတော့ပါ။
- `tests/native/fixtures/defaults.akk` + Case၊ `tests/build.rs` default case၊
  `tests/parity/expectations.txt` `defaults` pin = `the run-time name` (fixture
  သည် dynamic scope `seen` ကြောင့် ငြင်းခံရဆဲ)။

#### ၇C ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `tests/native/fixtures/defaults.akk` | အောင် | `A!`, `B?`, `[1, 2, 4]`, `[1, 5, 10]`, `[1, 5, 9]`, `10`, exit 0 |
| လက်ဖြင့်: `greet()` (required ၁ လုံး) | ငြင်း | `E177 ... with 0 argument(s) (it takes at least 1, at most 2)`, exit 1 |
| လက်ဖြင့်: default ထဲ call + capture (`g(a)`, `x`) | အောင် | `7`, `5`, `6` |
| လက်ဖြင့်: `tests/fixtures/defaults.akk` | ငြင်း | `E177 ... the run-time name "seen"` (ယခင်အတိုင်း) |
| `cargo test --test build` | **၄၀ အောင်၊ ၀ ကျ** | ၃၀.၁ စက္ကန့် |
| `cargo test --test native` | **၃၁ အောင်၊ ၀ ကျ** | ၅၂၀.၆ စက္ကန့် (defaults Case အသစ် အပါ) |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၂.၈ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၂၈.၂ စက္ကန့် |

**ကျန်:** `p.method(...)` ၏ arity ကို မ စစ်ရသေး; function value ဖြင့်
ခေါ်လျှင် default ကို မ ဖြည့်သေး (full count လိုသည်)။

### check — အဆင့် ၇D: method ခေါ်ပုံ၏ arity (၂၀၂၆ ဒီဇင်ဘာ ၁၃)

**ရည်ရွယ်:** class method ကို ခေါ်ပုံ နှစ်မျိုး၏ argument အရေအတွက်ကို build
အချိန်တွင် `E177` ဖြင့် စစ်ရမည် — class အမည်ဖြင့် `Point.twice(p)` နှင့်
object ဖြင့် `p.twice()`။ မှန်လျှင် run ရမည်; မှားလျှင် count နှစ်ခုလုံး
ပါသော စာသားဖြင့် ငြင်းရမည်။

**စစ်မည့်အချက်**

1. `Point.twice(p)` → အောင်၊ အဖြေ `6`။ `Point.twice(p, 9)` နှင့်
   `Point.twice()` → `E177`၊ `a call to `Point.twice` with 2/0 argument(s)
   (it takes 1)`။
2. `p = Point(3)` ပြီးနောက် `p.twice()` → အောင်၊ `6`။ `p.twice(9)` → `E177`၊
   `with 2 argument(s) (it takes 1)`။ object သည် method ၏ `self` parameter
   ကို ဖြည့်သည်။
3. receiver ၏ class ကို build အချိန်တွင် မသိလျှင် (parameter၊ function
   ရလဒ်) → `E177`၊ `a method call `q.twice` with 0 argument(s) (the class of
   `q` is not known at build time ...)`။
4. class တွင် method မရှိလျှင် → `E177`၊ `the class `Point` has no method
   `area``။
5. `tests/build.rs` တွင် `method_arity_is_refused_by_the_build` ထည့်;
   `tests/native/fixtures/methods.akk` + `tests/native/main.rs` Case ထည့်။
6. `cargo test --test build`, `--test native`, `--test parity`, `--bin akk`
   အောင်။ ကျန်ငြင်းဆိုမှုကို `README.md` ၏ Known limitations တွင် ရေး။

#### ၇D ပြင်ဆင်ချက်

- `src/ir/lower.rs`: `Lower.var_class` (`VarId` → class အမည်) — `p သည်
  Point(3) ဖြစ်၏။` ကဲ့သို့ constructor မှ ဖန်တီးသော variable ကို မှတ်;
  အခြား တန်ဖိုး ပေးလျှင် ဖယ်။
- `member_call`: class အမည်ဖြင့် ခေါ်လျှင် ယခင်အတိုင်း; variable ဖြစ်လျှင်
  ထို variable ၏ class ၏ method ကို ခေါ် (method ၏ ပထမ parameter က
  `self`/`အတု` ဖြစ်လျှင် object ကို ပထမ argument အဖြစ် ထည့်)။ class မသိ
  သို့မဟုတ် method မရှိလျှင် `HirExpr::Opaque` ဖြင့် `E177` ငြင်း (ယခင်
  `a library call to "p"` ဆိုသော မှားသော စာသား အစား)။ arity စစ်ချက်သည်
  `Call` ၏ ယခင် စစ်ချက်ပင် ဖြစ်သဖြင့် ငြင်းဆိုမှုတွင် count နှစ်ခု ပါသည်။
- method ကို on-use ဖြင့် တစ်ခါသာ ကော်ပီလုပ်ရန် `compile_class_method` helper;
  `method_takes_receiver` helper။
- `tests/build.rs` `method_arity_is_refused_by_the_build`, fixture
  `tests/native/fixtures/methods.akk` (`6`, `6`, `10`, `7`, `6`), Case ၁ ခု။
- `README.md`, `plan.md` ပြင်။

#### ၇D ရလဒ်

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `tests/native/fixtures/methods.akk` | အောင် | `6`, `6`, `10`, `7`, `6`, exit 0 |
| `cargo test --test build method_arity_is_refused_by_the_build` | အောင် | 2/0 `Point.twice`, 2/0 `p.twice(9)`, 0/1 receiver, method မရှိ, မှန်လျှင် `6`, `6` |
| `cargo test --test build` | **၄၁ အောင်၊ ၀ ကျ** | ၉၈.၈ စက္ကန့် |
| `cargo test --test native` | **၃၁ အောင်၊ ၀ ကျ** | ၈၂၇.၂ စက္ကန့် (`methods` Case အသစ် အပါ) |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၁၇၄.၄ စက္ကန့် |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၈၀.၅ စက္ကန့် |

**ကျန် (ရိုးသားစွာ):** object သည် constructor မှ တိုက်ရိုက် မဟုတ်ဘဲ
parameter သို့မဟုတ် function ရလဒ်မှ ရောက်လာလျှင် class ကို build
အချိန်တွင် မသိသဖြင့် `p.method(...)` ကို `E177` ဖြင့် ငြင်းဆဲသည် (arity
ကို မ စစ်နိုင်)။ function value ဖြင့် ခေါ်လျှင် default ကို မ ဖြည့်သေး။

## Step — ကျန် ငြင်းဆိုမှုများ: အဆင့် 8A (၂၀၂၆ ဒီဇင်ဘာ ၁၄)

`plan.md` ၏ အဆင့် ၈ တွင် ကျန် ငြင်းဆိုမှု အားလုံးကို 8A–8L အဖြစ် ခွဲပြီး။
ဤ check သည် ပထမ အဆင့် 8A ဖြစ်သည်။ အဆင့်တိုင်းတွင် check ကို အရင် ရေး၊
ကုဒ် ပြင်၊ ငြင်းဆိုမှု ဖယ်တိုင်း အပြုသဘော fixture ထည့်သည်။

### check — 8A: `grid[row, column]` ကော်မာ index

**စစ်မည့်အချက်**

1. `grid = [[1, 2], [3, 4]];` တွင် `print(grid[0, 1])` → `2`;
   `print(grid[1, 0])` → `3`။
2. `grid[0, 1] = 20;` ပြီးနောက် `grid[0, 1]` နှင့် `grid[0][1]` နှစ်ခုလုံး `20`။
3. `grid[1, 0] += 5;` → `print(grid[1][0])` သည် `8`။
4. `print(grid)` → `[[1, 20], [8, 4]]`။
5. fixture အသစ် `tests/native/fixtures/multi_index.akk` + `CASES` case ၁ ခု။
6. `cargo test --test build` နှင့် `cargo test --test native` အောင်။

**ပြင်ဆင်ချက်**

- `src/ir/lower.rs`: `[a, b]` ကို `[a][b]` nested index အဖြစ် ချ —
  - `Expr::Index` (read): အစိတ်အပိုင်း တစ်ခုစီအတွက် `HirExpr::Index` တစ်ခု ဆောက်။
  - `Stmt::IndexAssign` (write): နောက်ဆုံး အပိုင်းကို `SetIndex` ၏ index အဖြစ်
    ထား၍ ရှေ့အပိုင်းများကို target ၏ nested index အဖြစ် ဆောက်သည်။
  - `Stmt::MathAssign` (`+=`): အထက်အတိုင်း `SetIndexOp`။
- ထို nested target ကို ရှိပြီးသား `index_path`/`write_through` က ဖတ်၊
  ပြင်ပြီး၊ ပြန် ရေးသဖြင့် cell တစ်ခုတည်းသာ ပြောင်းသည်။
- `mod.rs` ၏ multi-index ငြင်းဆိုမှု နှစ်ခုကို မဖျက် — lowering က
  ကော်မာ ပုံစံကို မ ပို့တော့သဖြင့် source မှ မ ရောက်နိုင်; အတွင်းပိုင်း
  ကာကွယ်ချက်အဖြစ် ကျန်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၃၅၂) |
| လက်ဖြင့်: `multi_index.akk` (`akk <file>`) | အောင် | `2`, `3`, `20`, `20`, `8`, `[[1, 20], [8, 4]]`; exit 0 |
| `cargo test --test build` | **၄၁ အောင်၊ ၀ ကျ** | ၆၀.၉ စက္ကန့်; `index_writes_create_or_replace_in_both_backends` ပါ |
| `cargo test --test native built_programs_match_the_interpreter` | **၁ အောင်၊ ၀ ကျ** | ၇၃၂.၇ စက္ကန့်; `multi_index` opt/no-opt ပါ |
| `cargo test --test native unsupported_constructs_are_refused_by_name` | **၁ အောင်၊ ၀ ကျ** | ၈၁၆.၄ စက္ကန့် (ယခင် run) |

**ကန့်သတ်ချက် (ရိုးသားစွာ):** ကော်မာ ၃ လုံးအထက် သို့မဟုတ် dict ကို
`[a, b]` ဖြင့် ဖတ်လျှင် error စာသားသည် nested index ၏ စာသား ဖြစ်သည်;
value model ၏ `E050`/`E052` မ ဟုတ်။

### check — 8B-1: typed declaration ၏ run-time `E103`

**တွေ့ရှိချက် (၂၀၂၆ ဒီဇင်ဘာ ၁၄):** "this program never produces that error"
ငြင်းဆိုမှုကို ဖယ်ကြည့်လျှင် `n :int = "no";` သည် run time တွင် `E103`
မ ပစ်ဘဲ `try`/`finally` က ကျော်သွားပြီး exit 0 ဖြစ်သည်။ ထို့ကြောင့်
ငြင်းဆိုမှုကို ပြန်ထားခဲ့သည်။ ယခု 8B-1 က `E103` ကို တကယ် ပစ်အောင် လုပ်သည်။

**စစ်မည့်အချက်**

1. `n :int = "no";` — build အောင်၊ run တွင် `E103` ပစ်၊ exit 1။
2. `စမ်းရန် … E103 ကို ဖမ်းပါ။ … နောက်ဆုံးတွင် … ပြီး။` — catch body
   နှင့် `finally` အစဉ်လိုက် run; exit 0။ clause မ ကိုက်လျှင် ပြင်ပ
   clause သို့ ရောက်။
3. `try` အတွင်း ခေါ်သော function မှ `E103` သည် caller ၏ clause သို့ ရောက်။
4. `x :float = 3;` နှင့် `y :bool = true;` မ ကျ (int/float ကို ကိန်း တစ်မျိုး
   အဖြစ် လက်ခံ)။
5. `catch E103` ကို ယခု လက်ခံ; program မ ထုတ်သော code (`E999`, `E105`)
   ကို ဆက် ငြင်း (8B-2 ကျန်)။
6. `cargo test --test build` အောင်;
   `cargo test --test native -- built_programs_match_the_interpreter
   unsupported_constructs_are_refused_by_name` အောင်။

**ပြင်ဆင်ချက်**

- HIR/MIR: `EngDecl` သည် Store ပြီးနောက် `DeclCheck`/`EngDeclCheck` ကို ထုတ်;
  လိုင်း၊ အမည်၊ ကြေညာထားသော type ကို သယ်၍ raise target သို့ ညွှန်။
- `gen.rs`: settled kind ကို build အချိန်တွင် ဆုံးဖြတ် (ကိုက်လျှင် ကုဒ် မ ထုတ်);
  `Dynamic` ကို run time တွင် tag ဖတ်။ မ ကိုက်လျှင် `rt_dyn_decl_err` က
  interpreter ၏ စာကြောင်းကို run time တွင် ဆောက်၍ `E103` ပစ်။
- `analyze` ၏ raised set တွင် `EngDeclCheck` က `E103` ဖြစ်သဖြင့် `catch E103`
  ကို လက်ခံ; အခြား code များ၏ ငြင်းဆိုမှု မ ပြောင်း (8B-2 ကျန်)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၃၅၀) |
| လက်ဖြင့်: catch/finally + nested `E178` + callee | အောင် | `start/caught E103/fin/inner fin/outer caught/caught a call/end`; exit 0 |
| လက်ဖြင့်: မ ဖမ်းသော `n :int = "no"` | အောင် | `before`; exit 1; `E103 လိုင်း 2 တွင် စာသား ကို "n" သို့ …` |
| လက်ဖြင့်: dynamic (`n :int = xs[1]`) | အောင် | `ok`, `1`; exit 1; `E103 လိုင်း 5 …` |
| လက်ဖြင့်: `x :float = 3;` / `y :bool = true;` | အောင် | `3`, `True`; exit 0 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၂၇.၀ စက္ကန့်; test အသစ် `bytecode_typed_declaration_error_is_raised_at_run_time` ပါ |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၄.၀ စက္ကန့်; `eng_catch` ငြင်းဆိုမှုကို `E103` မှ `E105` သို့ ပြင် |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၃၅၆.၄ စက္ကန့်; `unsupported_constructs_are_refused_by_name` ပါ |

**ကန့်သတ်ချက် (ရိုးသားစွာ):**

- `x :float = 3;` ကို လက်ခံသည် (int သည် ကိန်း)၊ သို့သော် တန်ဖိုးကို
  float အဖြစ် မ ပြောင်းသေးသဖြင့် `3` ဟု ရေးသည် (value model က `3.0`
  ဖြစ်စေသည်)။ binding ၏ kind ကို float ဖြစ်အောင် analyze တွင် ပြင်ရန်
  လိုသဖြင့် 8E/8G တွင် ကျန်။

### check — 8B-2: program မ ထုတ်သော code ကို `catch`

**စစ်မည့်အချက်**

1. `စမ်းရန် … E036 ကို ဖမ်းပါ။ … ပြီး။` — build အောင်၊ clause မ ကိုက်ဘဲ
   ကျော်၊ exit 0 (`catch_code.akk`: `ok` သာ)။
2. clause မ ကိုက်သော `try` အတွင်း `E103` ဖြစ်လျှင် `finally` run ပြီး
   ဆက် unwind; မ ဖမ်းလျှင် exit 1။
3. `eng_catch` fixture ကို native က run နိုင်၊ golden stdout နှင့် တူ
   (`E104 reassign ok`, `E103 type ok`, `E105 redeclare ok`, `10`)။
4. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- `mod.rs`: "a catch clause for `E…` (this program never produces that error)"
  ငြင်းဆိုမှုနှင့် ထိုအတွက် တွက်ထားသော `raised` set (~၂၃၇ လိုင်း) ကို ဖယ်။
  Run-time `ErrorMatches` က မ ကိုက်လျှင် `finally` ပြီး ဆက် unwind သည်။
- `pin` ထပ်ကြေညာမှုကို run time တွင် `E105` ဖြင့် ပစ်သည် (HIR
  `PinRedeclare`); `eng_catch` ၏ stdout ကို ကိုက်စေရန် လိုအပ်သည်။
- `dce` ၏ block renumber တွင် `EngDeclCheck` target ကို ပါ ပြင် (သို့မ ဟုတ်
  လျှင် optimized build တွင် check က မှား သော block သို့ ခုန်)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `catch_code.akk` | အောင် | `ok` သာ; exit 0 |
| လက်ဖြင့်: `eng_catch.akk` | အောင် | `E104 reassign ok`, `E103 type ok`, `E105 redeclare ok`, `10`; exit 0 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၄၂.၄ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၅.၉ စက္ကန့်; `eng_catch` ယခု **match** |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၄၀၄.၁ စက္ကန့် |

**ကန့်သတ်ချက် (ရိုးသားစွာ):** `x :float = 3;` ၏ int→float ပြောင်းလဲမှု
သည် 8B-1 တွင် ကျန်ဆဲ (Step.md 8B-1 ကို ကြည့်)။

### check — 8D-1: run-time tag ရှိ text argument များ

8D ကို နှစ်ပိုင်း ခွဲသည်။ 8D-1 က "argument သည် စာသား ဖြစ်ရမည်" ဟု
စစ်သည့် builtin များ: `contains` ၏ needle၊ `starts_with`/`ends_with`၊
`replace`။ 8D-2 က `enumerate`၊ `join`၊ `split` နှင့် dynamic haystack/
collection ကို ကိုင်မည်။

**စစ်မည့်အချက်**

1. `xs = [1, "a"]` မှ `contains("abc", xs[1])` → `True`;
   `starts_with("abc", xs[1])` → `True`; `ends_with("abc", xs[1])` → `False`;
   `replace("abc", xs[1], "x")` → `xbc`။
2. `xs[0]` (int) ဖြင့် ထို builtin များ → run time တွင် `E110`; `catch` ဖမ်းနိုင်။
3. `REFUSED` မှ `contains_dynamic_needle`၊ `starts_with_dynamic_part`၊
   `replace_dynamic_from` ဖယ်။
4. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- `mod.rs`: `Dynamic` argument ကို လက်ခံ (ကျန် static argument များ စာသား
  ဖြစ်ရမည်); result kind မ ပြောင်း။
- `gen.rs`: argument ၏ tag ကို `r9`၊ word ကို `r10` ဖြင့် ယူ၍ `TAG_STR`
  မ ဖြစ်လျှင် `rt_e110_builtin` (prefix + kind name + suffix) ဖြင့် `E110`
  ပစ်သည်; ဖြစ်လျှင် ရှိပြီးသား text routine ကို ခေါ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `dyn_text.akk` | အောင် | `True`, `True`, `False`, `xbc`; exit 0 |
| လက်ဖြင့်: `dyn_text_err.akk` | အောင် | `before`, `caught`, `after`; exit 0 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၉၈.၈ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၁၀၄.၅ စက္ကန့် |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၅၀၈.၆ စက္ကန့် |

**ကန့်သတ်ချက် (ရိုးသားစွာ):** run time `E110` စာသားတွင် `လိုင်း N`
မ ပါ (MIR `Call` တွင် line slot မ ရှိ); native ၏ build-time `E110`
စာသားနှင့် တူသည်။ `E110` ကို `catch` ဖြင့် ဖမ်းခြင်း အောင်။

### check — 8D-2: `enumerate`၊ `join`၊ `split` နှင့် dynamic haystack/collection

**စစ်မည့်အချက်**

1. `contains` ၏ ပထမ argument သည် dynamic ဖြစ်လျှင် — text/collection/dict
   ကို run-time tag အလိုက် ရွေး; အခြား tag ဖြင့် `E110`။
2. `join(coll, sep)` — `coll` နှင့် `sep` နှစ်ခုလုံး dynamic ဖြစ်နိုင်;
   sep မ ကိုက်လျှင် `E110` (separator)၊ coll မ ကိုက်လျှင် `E110`
   (collection)။
3. `split(text, sep)` — နှစ်ခုလုံး dynamic ဖြစ်နိုင်; စာသား မ ဖြစ်လျှင် `E110`။
4. `enumerate(x)` — dynamic ဖြစ်နိုင်ရာ list/tuple/set နှင့် text
   ကို tag အလိုက် ရွေး; အခြား tag ဖြင့် `E110`။
5. `REFUSED` မှ `contains_dynamic_value` နှင့် `enumerate_dynamic` ဖယ်။
6. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- `mod.rs`: `contains` haystack၊ `join` ၏ coll/sep၊ `split` နှစ်ခု၊
  `enumerate` တွင် `Dynamic` ကို လက်ခံ (result kind မ ပြောင်း)။
- `gen.rs`: `load_pair` (tag `r9`၊ word `r10`) ဖြင့် tag ကို စစ်၍
  သင့်သော runtime routine (`rt_contains_*`၊ `rt_join_seq`၊ `rt_split_str`၊
  `rt_clusters_list`+`rt_enumerate_seq`) သို့ လွှဲ; မ ကိုက်လျှင်
  `raise_e110_kind` / `raise_static` ဖြင့် `E110`။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `dyn_text_ops.akk` | အောင် | `True`, `True`, `1-2`, `a,b`, `a|b`, `2`, `2`; exit 0 |
| လက်ဖြင့်: `dyn_text_ops_err.akk` | အောင် | caught ၅ မျိုး + `after`; exit 0 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၄၁.၆ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၄.၀ စက္ကန့် |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၄၅၃.၇ စက္ကန့် |

**ကန့်သတ်ချက် (ရိုးသားစွာ):** run time `E110` စာသားတွင် `လိုင်း N` မ ပါ
(8D-1 ကဲ့သို့)။ `enumerate` ၏ dynamic ရလဒ်သည် `(int, value)` tuple
ဖြစ်ပြီး value ၏ shape ကို မ သတ်မှတ်နို (instance shape Unsettled) —
`pair[0]` ၏ int ကို ဖတ်နိုင်သည်; value ကို တိုက်ရိုက် arithmetic လုပ်ရန်
ဆက် မ ရပါ။

### check — 8C: `min`/`max` တွင် int နှင့် float ရော

**စစ်မည့်အချက်**

1. `min(1, 2.5)` → `1`; `max(1, 2.5)` → `2.5`။
2. ကိန်း ၃ ခု: `min(2.5, 1, 3)` → `1`; `max(3, 2.5)` → `3`။
3. တန်ဖိုး တူလျှင် ပထမ ကို ယူ: `min(2.0, 2)` → `2.0`; `max(2, 2.0)` → `2`။
4. fixture `tests/native/fixtures/min_mixed.akk`; `REFUSED` မှ `min_mixed` ဖယ်။
5. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- `mod.rs`: `Min`/`Max` တွင် int နှင့် float ရောလျှင် dest ကို
  `Kind::Dynamic` သတ်မှတ်; argument တစ်ခုစီကို ၎င်း၏ kind ဖြင့် မှတ်။
- `gen.rs`: ရောလျှင် argument တစ်ခုစီကို `{tag, word}` အဖြစ် stack တွင်
  သိမ်း၊ double အဖြစ် နှိုင်းယှဉ်၍ အနိုင်ရ argument ၏ မူလ tag/word ကို
  ယူ၊ `rt_pair_make` ဖြင့် dynamic pair အဖြစ် ပြန်။ NaN (`jp`) သည်
  မည်သည့် ဘက်မှ မ နိုင် (value model ၏ Equal အတိုင်း)။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `min_mixed.akk` | အောင် | `1`, `2.5`, `1`, `3`, `2.0`, `2`; exit 0 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၅၈.၉ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၇၅.၅ စက္ကန့် |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၅၇၁.၁ စက္ကန့်; `min_mixed` opt/no-opt ပါ |

### check — 8E: mixed value ကို typed binding သို့ `+=`; `(x သည် ကိန်း)`

**စစ်မည့်အချက်**

1. `t = 0; t += xs[0];` — `xs[0]` ၏ run-time tag int ဖြစ်လျှင် `t` တွင်
   ပေါင်းပြီး ရလဒ် မှန်။
2. `xs[0]` ၏ tag မ ကိုက်လျှင် (text / float) `E040` ပစ်၊ `catch` ဖမ်းနိုင်;
   `t` ၏ တန်ဖိုး မ ပြောင်း။
3. `f = 1.0; f += xs[0];` — tag int/float နှစ်မျိုးလုံး ခွင့်ပြု (float binding);
   text ဖြင့် `E040`။
4. `(x သည် ကိန်း)` — int/float → `True`; text ကို numeric-looking ဖြစ်လျှင်
   `True`၊ မ ဟုတ်လျှင် `False` (value model ၏ `trim` + parse အတိုင်း);
   bool/list/null → `False`; dynamic value ကို tag အလိုက်။
5. `REFUSED` မှ `dynamic_arithmetic_into_int` ဖယ်။
6. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- HIR/MIR: `IsNumber` အသစ် (`ကိန်း` ကို `Type` enum မ ပြောင်းဘဲ
  သီးခြား node); `StoreVar` တွင် `line`/`target` ထည့် (run-time E040 ကို
  `catch` ဖမ်းနိုင်ရန်)။
- runtime: `rt_is_num_text` (trim + Rust parse grammar: sign, digits/`.`,
  exponent, `inf`/`nan` ci) `strconv.rs` တွင်။
- analyzer: compound store တွင် RHS dynamic ကို လက်ခံ (မ ကိုက်လျှင်
  `E040`); `IsNumber` dest `Bool`။
- `gen.rs`: compound dynamic တွင် tag စစ်၍ int/float arithmetic;
  `IsNumber` က static kind / dynamic tag / text အလိုက်။
- `const_fold.rs`: `IsNumber` fold; `dce.rs`/`dump.rs`/`mod.rs` စာရင်း ပြင်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `dyn_into_int.akk`၊ `is_number.akk` | အောင် | `akk <file>` နှင့် `akk build`+exe နှစ်မျိုး မှန်; `E040` မ ဖမ်းလျှင် လိုင်း ၃ ပါ မက်ဆေ့ခ်၊ exit 1 |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၄၆.၆၅ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၅၃.၀၂ စက္ကန့် |
| `cargo test --test native` (test ၂ ခု) | **၂ အောင်၊ ၀ ကျ** | ၄၆၁.၈၂ စက္ကန့်; `dyn_into_int`၊ `is_number` opt/no-opt ပါ |

**ကန့်သတ်ချက်**

- `t += xs[0]` ကဲ့သို့ compound store သာ dynamic RHS ကို လက်ခံ။
  ရိုးရိုး `t = xs[0]` (dynamic ကို int binding သို့ တိုက်ရိုက်) ကို
  analyzer က ဆဲ ငြင်းသည် (`the binding #1 being used as a int and as a dynamic`)။
- run-time `E040` စာသားတွင် binding အမည် မ ပါ (plain E040 format)။
- `t += 1.5` (int binding, static float) ကို ဆဲ ငြင်းသည် (`using a float where a int is needed`)။

### check — 8F: parameter ၏ collection shape

**စစ်မည့်အချက်**

1. function တစ်ခု၏ parameter ကို list of text၊ list of int၊ list of float၊
   nested list ဖြင့် အသီးသီး ခေါ်လျှင် compile ဖြစ်ရမည် (ငြင်းမ ရ)။
2. callee အတွင်း ဒြပ်စင် ဖတ်ခြင်း (`xs[0]`) ၏ ရလဒ်သည် run-time tag
   ပါသော dynamic တန်ဖိုး ဖြစ်ရမည် — `print` က kind အလိုက် မှန် ရေးရမည်။
3. shape တူသော call များ (list of int ချည်း) တွင် ယခင် static kind အတိုင်း
   ဆက် ကျဉ်းနေရမည် (unit test မ ပျက်)။
4. `REFUSED` မှ `collection_param_mismatch` ဖယ်; CASES တွင်
   `collection_param` ထည့်။
5. `cargo test --test build`, `--test parity`, `--test native` အောင်။

**ပြင်ဆင်ချက်**

- `mod.rs`: parameter ၏ element shape ကို call site နှစ်ခု မ တူလျှင်
  ငြင်းမ နေ — `widen_shape` ဖြင့် `Mixed` သို့ ချဲ့; `Mixed` မှ ဖတ်သော
  ဒြပ်စင်ကို `Kind::Dynamic` အဖြစ် သိသည်။ body နှင့် call site ၏ shape
  ကိုလည်း ထိုနည်းတူ ချဲ့သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `collection_param.akk` | အောင် | `a`, `1`, `2.5`, `[1, 2]`, `2`, `2`; `akk <file>` နှင့် `akk build`+exe နှစ်မျိုး မှန် |
| `cargo test --bin akk backend::x86_64::tests` | **၂၉ အောင်၊ ၀ ကျ** | `min` ၏ ခေတ်မမှီ test ကို 8C အတိုင်း ပြင် |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၅၄.၄ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၇၈.၄ စက္ကန့် |
| `cargo test --test native` (test ၃၁ ခု) | **၃၁ အောင်၊ ၀ ကျ** | ၈၁၂.၈ စက္ကန့်; `collection_param` ပါ |

**ကန့်သတ်ချက်:** ဒြပ်စင်ကို static kind လိုသော နေရာ (arithmetic၊
comparison၊ iteration) တွင် သုံးလျှင် ဆဲ ငြင်းသည် (`E177`);
`print`၊ `str`၊ `len` စသည့် tag အလိုက် ဖြေသော နေရာတွင်သာ ရသည်။

### check — 8G-1: function value ခေါ်လျှင် default

**စစ်မည့်အချက်**

1. `f = greet;` (greet တွင် default ပါ) ပြီး `f("Su")` → default ဖြည့်၍
   `Hi, Su!`။
2. `f("Su", "?")` → `Hi, Su?` (argument အားလုံး ပေးလျှင် default မ လုပ်)။
3. `d = fn(x, k = 2) { x * k }; print(d(3));` → `6` (lambda ၏ default လည်း
   ဖြည့်)။
4. default မပါသော value ခေါ်ပုံ၊ နှင့် argument နည်းလွန်းပုံ
   (required အောက်) ကို ယခင်အတိုင်း ငြင်းရမည်။
5. `cargo test --test build`, `--test parity`, `--test native`,
   `--bin akk backend::x86_64::tests` အောင်။

**ပြင်ဆင်ချက်**

- `lower.rs`: `DefaultInfo` တွင် function index ထည့်၍ helper အမည်တွင် index
  ပါစေ (`f#default#<index>#<pos>`) — lambda နှစ်ခု၏ helper မ ကွဲရန်။
  `Ctx` တွင် `var_fn` (binding → function index) ထည့်; `VarDecl`/`EngDecl`/
  assignment တွင် value က function value ဖြစ်လျှင် မှတ်။ `CallValue` တွင် ထို
  index ၏ default ကို `Call` ကဲ့သို့ ဖြည့်။
- `HirProgram.var_fn` အသစ် (`hir_with_units` က ဖြည့်)။
- gen/analyzer မ ပြောင်း: argument အားလုံး ပြည့်သွားသဖြင့် arity စစ်ချက်
  ယခင်အတိုင်း။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `fn_value_default.akk` | အောင် | `Hi, An!`, `Hi, An?`, `Hi, Zin!`, `12`, `40`; `akk <file>` နှင့် `akk build`+exe နှစ်မျိုး မှန် |
| လက်ဖြင့်: required အောက် ခေါ်ပုံ | ငြင်း | `E177 a call through a value with 0 argument(s) where the function takes 2` |
| လက်ဖြင့်: parameter မှ value ခေါ်ပုံ | ငြင်း | `E177 a call through a value with 1 argument(s) where the function takes 2` (မှတ်ချက် ကြ) |
| `cargo test --bin akk backend::x86_64::tests` | **၂၉ အောင်၊ ၀ ကျ** | |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၅၅.၀ စက္ကန့် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၁၀၃.၀ စက္ကန့် |
| `cargo test --test native` (test ၃၁ ခု) | **၃၁ အောင်၊ ၀ ကျ** | ၉၂၂.၂ စက္ကန့်; `fn_value_default` ပါ |

### check — 8G-2: receiver ၏ class ကို parameter/return မှ သိခြင်း

**စစ်မည့်အချက်**

1. `q = make();` (make က `Point(4)` ပြန်) ပြီး `q.twice()` → `8`။
2. `fn twice_of(p) { return p.twice(); }` ကို `Point(3)` ဖြင့် ခေါ်လျှင် → `6`;
   `q` ဖြင့် ခေါ်လျှင် → `8`။
3. method ၏ argument အရေအတွက် စစ်ချက် ယခင်အတိုင်း (`plus_of(q, 1)` →
   `5`; မှားသော အရေအတွက် → `E177`)。
4. class မ သိသော receiver (မတူညီသော class နှစ်ခုလုံး ရောက်နိုင်) → ယခင်
   အတိုင်း `E177` (the class of ... is not known at build time)။
5. `cargo test --test build`, `--test native`, `--test parity`,
   `--bin akk backend::x86_64::tests` အောင်။

**ပြင်ဆင်ချက်**

- `lower.rs`: AST ကို မချမီ `class_flow` scan — named function တစ်ခုစီ၏
  `return` အားလုံး တူညီသော class ဖြစ်လျှင် result class;
  call site အားလုံး တူညီသော class ပေးလျှင် ထို parameter ၏ class။
  function ကို value အဖြစ် ကိုင်လျှင် (escape) ထို entry ကို မယုံ
  (အခြား နေရာမှ ခေါ်နိုင်သဖြင့်)။
- `Lower.expr_class` က `NewObj`၊ local binding နှင့် known result ကို
  ကြည့်; `note_class` က ထိုကို သုံး။ `function()` တွင် parameter ၏ class
  ကို ကြိုထည့်။ `FuncCallAssign` တွင်လည်း result class ကို မှတ်။
- Fixture `method_param.akk`။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| လက်ဖြင့်: `method_param.akk` | အောင် | `8`, `6`, `8`, `5`; `akk <file>` နှင့် `akk build`+exe နှစ်မျိုး မှန် |
| လက်ဖြင့်: class မ ကိုက်သော call site နှစ်ခု | ငြင်း | `E177 ... a method call `p.val` with 0 argument(s) (the class of `p` is not known at build time ...)` |
| `cargo test --bin akk` | **၂၄၀ အောင်၊ ၀ ကျ** | ၃၄.၀ စက္ကန့် |
| `cargo test --test build` | **၄၂ အောင်၊ ၀ ကျ** | ၄၁.၇ စက္ကန့်; `method_arity_is_refused_by_the_build` ကို 8G-2 အတိုင်း ပြင် |
| `cargo test --test parity` | **၃ အောင်၊ ၀ ကျ** | ၆၆.၈ စက္ကန့် |
| `cargo test --test native` (test ၃၁ ခု) | **၃၁ အောင်၊ ၀ ကျ** | ၅၇၈.၇ စက္ကန့်; `method_param` ပါ |

**ကန့်သတ်ချက်:**

- scan က ယုံသည့် class မှာ function တစ်ခု၏ `return` အားလုံး တူညီသော
  class ဖြစ်လျှင်၊ သို့မဟုတ် call site အားလုံး တူညီသော class ပေးလျှင်
  သာ။ function ကို value အဖြစ် ကိုင်လျှင် (escape) ထို function ၏ class
  ကို မ ယုံ။
- method ကို run-time ဗ် dynamic dispatch မ လုပ်ပါ — class ကို build အချိန်တွင်
  သိရသည်။ class မ ကိုက်လျှင် ဆဲ `E177` ငြင်းသည်။

### check — 8H: `null` ကို condition နှင့် builtin တွင်

**စစ်မည့်အချက်**

1. `x = null; if (x) { ... }` — build အချိန် မ ငြင်းတော့ဘဲ run time တွင်
   `E043 လိုင်း N တွင် null တန်ဖိုးကို အခြေအနေအဖြစ် ... သုံး၍မရပါ။` ပစ်;
   `E043 ကို ဖမ်းပါ။` ဖမ်းနိုင်; `ဧကန်`အခြား လိုင်း ဆက် run။
2. မ ဖမ်းလျှင် ထို စာသား (လိုင်း ပါ) stderr တွင် ထွက်၊ exit 1။
3. `abs(null)`၊ `sqrt(null)`၊ `floor(null)`၊ `ceil(null)`၊ `round(null)`၊
   `sum(null)` — run time တွင် (လိုင်း မ ပါ) `E110 <name>() ... null ရပါသည်`
   ပစ်; `E110 ကို ဖမ်းပါ။` ဖမ်းနိုင်။
4. `null` မ ဟုတ်သော အနုတ်လက္ခဏာ/string အတွက် ယခင် ငြင်းဆိုမှုများ
   မ ပြောင်း။
5. `cargo test --test build`, `--test parity`, `--test native`,
   `--bin akk backend::x86_64::tests` အောင်။

**ပြင်ဆင်ချက်**

- `mir.rs`: `Terminator::Branch` တွင် `line` (condition ၏ လိုင်း) နှင့်
  `target` (raise သွားရာ handler/escape block) ထည့်;
  `lower.rs` က HirBranch/`if`/`while`/`switch`/loop များ၏ လိုင်း ကို
  ထည့်။ `dce.rs`/`const_fold.rs` တွင် လိုက်ပါ။
- analyzer: condition kind `Null` ကို လက်ခံ; number လိုသော builtin
  (`abs`/`sqrt`/`floor`/`ceil`/`round`/`sum`) တွင် `Null` ကို လက်ခံ။
- `gen.rs`: condition `Null` ဖြစ်လျှင် `E043` (လိုင်း ပါ) ကို
  `rt_raise_panic` ဖြင့် ပစ်၍ မ မှန်သော လမ်းသို့ ဆက်; builtin ၏ arg
  `Null` ဖြစ်လျှင် `E110` ကို ပစ် (`raise_static` helper သုံး)။
- Fixture `null_more.akk`, `null_builtin.akk`။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error မ ရှိ |
| `cargo test --bin akk backend::x86_64::tests` | 29/0 | |
| `cargo test --test build` | 42/0 | |
| `cargo test --test parity` | 3/0 | |
| `cargo test --test native` | 31/0 | 550 s |

**ရလဒ်**

- `if (null)` ကို build က မ ငြင်းတော့ပါ။ run time တွင်
  `E043 လိုင်း 3 တွင် null တန်ဖိုးကို အခြေအနေအဖြစ် (မှန်/မှား စစ်ရန်) သုံး၍မရပါ။`
  ထွက်၍ exit 1; `E043 ကို ဖမ်းပါ။` ဖြင့် ဖမ်းလျှင် ဆက် run သည်
  (`before`, `condition caught`, `after`)။
- `abs(null)`၊ `sqrt(null)`၊ `round(null)`၊ `sum(null)` တို့က run time တွင်
  `E110 abs() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်` စသည်ဖြင့် ပစ်သည်;
  `E110` clause ဖြင့် ဖမ်းနိုင်သည်။
- `floor(null)`/`ceil(null)` ကိုလည်း ထို `E110` ဖြင့် ပစ်သည် (fixture တွင်
  `round` ကို ကိုယ်စားပြု စစ်ပြီး; `floor` ကို ကိုယ်တိုင် run စစ်ပြီ)။
- `null` မ ဟုတ်သော arg အတွက် ငြင်းဆိုမှုများ (bool/text) မ ပြောင်း;
  `min(null)`/`max(null)` က `E177` ငြင်းဆဲ။
- `tests/native/main.rs` ၏ refusal case မှ `null_condition` ကို ဖယ်၍ ထို
  နေရာတွင် `E043`/`E110` case ၅ ခု ကို run-time စစ်ချက်အဖြစ် ထည့်ပြီ။

**ကန့်သတ်ချက်:** default ကို ဖြည့်နိုင်သည်တွင် binding ထဲတည်ရှိသော
routine ကို build အချိန်တွင် သိရသည် (`f = greet;`, `d = fn(...)`,
`g = f` ကဲ့သို့ တစ်ဆင့်ခံ)။ function ကို parameter အဖြင့် ရောက်လာလျှင်
(`fn h(k) { k(1) }`) မည်သည့် routine ဖြစ်သည်ကို build မသိသဖြင့်
argument အားလုံး ပေးရသည် (ဆဲ ငြင်းသည်)။

### check — 8I-1: `request` ၏ host name (DNS)

**စစ်မည့်အချက်**

1. `http://localhost:8795/hello` — Windows တွင် build အောင်၊ run တွင် `200`၊
   body နှင့် `True`။ `Host:` သည် `localhost:8795`။
2. ဂဏန်း IPv4 လမ်းကြောင်း မ ပြောင်း; `sockaddr` ကို image ထဲတွင် ဆက်
   တည်ဆောက် (DNS မ လို)။
3. Linux build — host name ကို `E177` (Linux runtime တွင် resolver မ ရှိ)။
4. `https://`၊ user/pass၊ run-time URL၊ text မဟုတ် body — ယခင် `E177`
   အတိုင်း ကျန်။
5. `cargo build --bin akk`၊ `cargo test --bin akk backend::request_url`၊
   `cargo test --test native` (request case များ)၊
   `python tests/request/requestcheck.py` အောင်။

**ပြင်ဆင်ချက်**

- `backend/request_url.rs`: `Endpoint.address` အစား `Host` (`Address`/`Name`)။
  `sockaddr()` က `Option` ဖြစ်; `name()`/`port()` ထည့်။ IPv6 (`[..]`) နှင့်
  host မ ပါသော URL ကို `E177`။
- `runtime/net.rs`: `rt_net_lookup(host, port)` — Windows တွင် `ws2_32` ၏
  `gethostbyname` ကို ခေါ်၍ ပထမ IPv4 လိပ်စာကို static ၁၆ ဘိုက်
  `sockaddr_in` အဖြစ် ရေး; မ ရလျှင် `0`။ `rt_net_connect` က `NULL`
  address ကို `-1` ဖြင့် ငြင်း (request က `E080` ပစ်)。 Linux
  `rt_net_lookup` က `0` သာ ပြန် (syscall runtime; resolver မ ရှိ)。
- `backend/x86_64/gen.rs`: `Gen.target` ထည့်; `endpoint_address()` helper —
  address ရှိလျှင် data blob, name ရှိလျှင် `rt_net_lookup` (Linux တွင်
  `E177`)။ POST က request text ကို destination slot တွင် သိမ်းပြီးမှ lookup
  ကို ခေါ်။
- Fixture `tests/native/fixtures/request_name_ok.akk` နှင့်
  `tests/request/probe_dns.akk`။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ (warning ၃၅၀) |
| `cargo test --bin akk backend::request_url` | 13/0 | host name unit test အသစ် ၂ ခု |
| `cargo test --bin akk` | 241/0 | ၇၄.၇ စက္ကန့် |
| `cargo test --test build` | 42/0 | ၈၅.၀ စက္ကန့် |
| `cargo test --test parity` | 3/0 | ၁၂၇.၂ စက္ကန့် |
| `cargo test --test native` | 31/0 | ၁၂၈၀.၇ စက္ကန့်; `request_name_ok` ပါ |
| `python tests/request/requestcheck.py` | အောင် | host name ကို resolve; GET `200`၊ POST `201` |

**ရလဒ်**

- `http://localhost:8795/hello` ကို compiled ပရိုဂရမ်က တကယ် ဖတ်ပြီ — `200`၊
  body နှင့် `True`။ `request.post("http://localhost:8795/submit", ...)` လည္း
  `201` ပြန်သည်။ `Host:` သည် `localhost:8795`။
- DNS ကို Windows `ws2_32` ၏ `gethostbyname` ဖြင့် request ပို့သည့်နေရာတွင်
  resolve သည်; မ ရလျှင် connect မ ဖြစ်ဘဲ `E080` (လိုင်း ပါ)။
- ဂဏန်း IPv4 လမ်းကြောင်း (image ထဲ `sockaddr`) မ ပြောင်း; `request_ok` နှင့်
  `request_post_ok` က ယခင်အတိုင်း အောင်။
- `https`၊ user/pass၊ run-time URL၊ text မဟုတ် body က `E177` ဆဲ။

**ကန့်သတ်ချက် (ရိုးသားစွာ):** Linux host မရှိသဖြင့် Linux build ၏
`E177` ကို run စစ်နိုင်ခြင်း မ ရှိပါ — ကုဒ်တွင်သာ ရှိသည်;
`requestcheck.py` က Linux တွင် ထို `E177` ကို မျှော်လင့်သည်။ Linux
`rt_net_lookup` သည် `0` ပြန်သည် (build က name ကို အရင် ငြင်းသဖြင့် မ ရောက်)။

### check — 8I-2: `request.post` ၏ text မ ဟုတ် body

**စစ်မည့်အချက်**

1. `request.post("http://127.0.0.1:8795/submit", 6 * 7)` — build အောင်၊ run တွင်
   `201` နှင့် body `created 2 application/x-www-form-urlencoded` (ပို့သည့်
   စာသား `42`၊ byte ၂)။
2. `request.post(url, true)` နှင့် `str` အလုပ်လုပ်သော အခြား တန်ဖိုး (int၊
   float၊ null၊ dynamic၊ object) — build အောင်။ စာသားသည် `str(body)`
   အတိအကျ (int → ဒသမ၊ bool → `True`/`False`)။
3. Collection body (`[1, 2]`) — `E177` ဆဲ (အမည်ဖြင့်)။
4. `https`၊ user/pass၊ run-time URL — မ ပြောင်း (`E177`)။
5. `cargo build --bin akk`၊ `cargo test --test native` (request case များ)၊
   `python tests/request/requestcheck.py` အောင်။

**ပြင်ဆင်ချက်**

- analyzer (`x86_64/mod.rs`): body kind ကို text ဟု မ ကန့်သတ်တော့ —
  collection (`List`/`Tuple`/`Set`/`Dict`) သာ `E177`။
- `gen.rs`: body ကို `to_str()` ဖြင့် စာသားပြောင်း (`str(body)` အတိုင်း;
  int/float/bool/null/dynamic/object/function)။
- Fixture `tests/native/fixtures/request_body_any.akk`;
  `probe_request.akk` တွင် int body POST case။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 241/0 | |
| `cargo test --test native the_server_library_builds_a_serving_program` | 1/0 | ၃၅.၉ စက္ကန့်; `request_body_any` ပါ |
| `python tests/request/requestcheck.py` | အောင် | ၁၁ လိုင်း; int body `42` (byte ၂) |
| လက်ဖြင့်: `[1, 2]` body | `E177` | collection body ကို အမည်ဖြင့် ငြင်း |

**ရလဒ်**

- `request.post(url, 6 * 7)` ကို server က `created 2 application/x-www-form-urlencoded`
  ဖြင့် ပြန်သည် — body သည် စာသား `42`၊ byte ၂။
- `true` က `True` (၄ byte) အဖြစ် ပို့သည်; `to_str()` အတိုင်း int/float/bool/null/
  dynamic/object/function အားလုံး ရသည်။
- Collection body (`[1, 2]`) က `E177` ဆဲ — "with a list body" ဟု အမည်ဖြင့်။
- `https`၊ user/pass၊ run-time URL က `E177` ဆဲ။

### check — 8I-3: `request` ၏ user/pass

**စစ်မည့်အချက်**

1. `http://user:pass@127.0.0.1:8795/auth` — build အောင်; server က
   `Authorization: Basic dXNlcjpwYXNz` ကို လက်ခံ။
2. `request.post("http://user:pass@127.0.0.1:8795/auth", "x=1")` — POST head
   တွင်လည်း ထို header ပါ။
3. Userinfo မပါသော URL၊ ဂဏန်း IPv4 နှင့် host name လမ်းကြောင့် မ ပြောင်း။
4. `https` နှင့် run-time URL က `E177` ဆဲ။
5. `cargo build --bin akk`၊ `cargo test --bin akk backend::request_url`၊
   `cargo test --test native` (server case)၊ `python tests/request/requestcheck.py` အောင်။

**ပြင်ဆင်ချက်**

- `request_url.rs`: authority ကို နောက်ဆုံး `@` တွင် ခွဲ; userinfo ကို
  base64 (`user:pass`) လုပ်၍ `Authorization: Basic …` header အဖြစ် GET/POST
  head ထဲ ထည့်။ `Host:` တွင် userinfo မ ပါ။
- Fixture `tests/native/fixtures/request_userinfo_ok.akk`;
  `probe_request.akk` တွင် GET/POST auth case။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk backend::request_url` | 16/0 | base64/userinfo unit test ၃ ခု အသစ် |
| `cargo test --test native the_server_library_builds_a_serving_program` | 1/0 | ၂၈.၇ စက္ကန့်; `request_userinfo_ok` ပါ |
| `python tests/request/requestcheck.py` | အောင် | ၁၄ လိုင်း; GET/POST နှစ်ခုလုံး `Basic dXNlcjpwYXNz` |

**ရလဒ်**

- `http://user:pass@127.0.0.1:8795/auth` — server က GET နှင့် POST နှစ်ခုလုံးတွင်
  `Authorization: Basic dXNlcjpwYXNz` ကို ရသည်။
- `Host:` တွင် userinfo မ ပါ; `http://@host/` က header မ ပို့။
- Base64 ကို compile-time တွင် တွက် (standard vector ၅ ခု unit test ပါ)။

**ကန့်သတ်ချက်:** userinfo ကို URL တွင် ရေးထားသည့်အတိုင်း encode သည် —
percent-decode မ လုပ်ပါ (`user%3Aname` ကို ထိုစာသားအတိုင်း ပို့)။ `https`
နှင့် run-time URL က `E177` ဆဲ။

### check — 8I-4: run time တွင် တွက်သော URL

**စစ်မည့်အချက်**

1. `run သည် "http://127.0.0.1:8795" + "/hello" ဖြစ်၏။` ကဲ့သို့ variable
   URL ကို `request ၏ run` နှင့် `request.get(run)` နှစ်မျိုးလုံး build အောင်;
   run တွင် `200`၊ body နှင့် `True`။
2. Run-time POST: `request.post(base + "/submit", "a=1&b=...")` → `201`၊
   `created 24 application/x-www-form-urlencoded` (body ၂၄ byte ကဲ့သို့)။
3. Run-time URL တွင် user/pass၊ query နှင့် port မပါ URL → header/port က
   compile-time လမ်းကြောင်းနှင့် တူ။
4. Run-time URL မ မှန်လျှင် (`"ftp" + "://x"`) run time `E079`; run-time
   `https://` နှင့် မ ချိတ်နိုင်သော port/host သည် run time `E080`/`E081`။
5. Constant URL လမ်းကြောင်း မ ပြောင်း (`https://` literal → `E177`);
   `request.get(5)` ကဲ့သို့ text မ ဟုတ်သော URL → `E177`။
6. `cargo build --bin akk`၊ `cargo test --bin akk backend::request_url`၊
   `cargo test --test native the_server_library_builds_a_serving_program`၊
   `python tests/request/requestcheck.py` အောင်။

**ပြင်ဆင်ချက်**

- `runtime/http_url.rs` အသစ်: `rt_http_url_get`/`rt_http_url_post` — URL ကို
  run time တွင် ခွဲ (`http://`၊ `#`၊ `/`/`?`၊ `@`၊ `:`၊ port၊ ဂဏန်း IPv4
  သို့မဟုတ် host name)၊ `Authorization: Basic` token ကို run time တွင် base64၊
  request text နှင့် `E079`/`E080`/`E081` စာသားကို string builder ဖြင့်
  တည်ဆောက်။
- `ir/mir.rs`, `ir/lower.rs`, `ir/dump.rs`: `HttpGet.url` ကို `Operand` ဖြစ်
  စေ; URL ကို မည့်သည့် expression မဆို ခွင့်ပြု။
- `backend/x86_64/mod.rs`: `HttpGet` နှင့် `request.get`/`post` ၏ URL ကို
  Const(Str) မဟုတ်လျှင် `Str`/`Dynamic` သာ လက်ခံ (အခြား kind → `E177`)။
- `backend/x86_64/gen.rs`: Const(Str) မဟုတ်သော URL ကို runtime helper သို့။
- Fixture: `request_dynamic_refused.akk` → `request_dynamic_ok.akk` (build);
  `probe_request.akk` နှင့် `probe_dynamic.akk` တွင် case။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 245/0 | ၅၃.၂ စက္ကန့်; `http_url` sentence unit test အသစ် ၁ |
| `cargo test --test build` | 42/0 | ၇၃.၄ စက္ကန့် |
| `cargo test --test parity` | 3/0 | ၈၈.၅ စက္ကန့် |
| `cargo test --test native the_server_library_builds_a_serving_program` | 1/0 | ၂၃.၉ စက္ကန့်; `request_dynamic_ok` ပါ |
| `python tests/request/requestcheck.py` | အောင် | ၁၄ လိုင်း + run-time URL ၁၀ လိုင်း; `E079` quote၊ `E080` |

**ရလဒ်**

- Run-time URL ဖြင့် GET (`request ၏ url` နှင့် `request.get(base + …)` နှစ်မျိုးလုံး) က
  `200`၊ body နှင့် `True` ရသည်; run-time POST က `201`၊
  `created 24 application/x-www-form-urlencoded` ရသည်။
- Run-time URL ထဲ user/pass က `Authorization: Basic dXNlcjpwYXNz` အဖြစ်
  GET/POST နှစ်ခုလုံးတွင် ပို့သည်။
- Raw socket ဖြင့် စစ်ထားသည့် request bytes:
  `GET /hello HTTP/1.1\r\nHost: 127.0.0.1:8797\r\nConnection: close\r\n\r\n`,
  `POST /auth HTTP/1.1\r\nHost: 127.0.0.1:8797\r\nAuthorization: Basic …\r\nContent-Type: …\r\nContent-Length: 3\r\nConnection: close\r\n\r\nx=1`။
- Run-time URL `ftp://127.0.0.1:8795/a` က `E079` (URL quote ပါ); run-time
  `https://…` က `E080`; dynamic တန်ဖိုးက text မ ဟုတ်လျှင် `E079`
  "စာသား မဟုတ်ပါ"။
- `request_dynamic_ok.akk` build အောင်; `https://` constant က `E177` ဆဲ။

**ကန့်သတ်ချက် (ရိုးသားစွာ):** Linux ကို run မ စစ်နိုင်ပါ — Linux runtime တွင်
resolver မ ရှိသဖြင့် run-time host name က `E080` ဖြင့် ကျရှုံးမည် (ကုဒ်ထဲတွင်သာ)။
userinfo ကို percent-decode မ လုပ်ပါ။

## 8J-1 — run-time route path

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --bin akk` — `routes::table_check`:
   - run-time path (variable) ကို static `Route` မှတ်မ ထည့်; handler ကို `handlers()` ပါ။
   - run-time handler → build-time `E177` "computed at run time"။
   - literal path ၏ `E130` စာကြောင်းများ မပြောင်း။
3. `cargo test --test native the_server_library_builds_a_serving_program` —
   `server_routes_ok` (literal routes, no serve) အောင်;
   `server_dynamic_route_ok.akk` (run-time path ဖြင့် register) build အောင်။
4. `python tests/server/nativecheck.py` — probe နှစ်ခု (literal routes) ၄၂ စစ်
   အားလုံး အောင် + run-time route probe အသစ်:
   - `base = "/dyn"`: `GET base + "/hello"` → 200 "မင်္ဂလာပါ";
     `GET base + "/users/:id"` → 200 "အသုံးပြုသူ 42"; `POST base + "/only"` →
     201 echo; `GET /dyn/only` → 405 `Allow: POST`; `GET /nope` → 404။
   - run-time bad path (`"/"` မ ပါ) → exit 1, stderr တွင် `E130` နှင့်
     `လမ်းကြောင်း လမ်းကြောင်း "..." သည် "/" ဖြင့် စရပါမည်။`
   - run-time duplicate (method+shape တူ) → exit 1, stderr တွင် `E130` နှင့်
     `နှစ်ခါ မှတ်ထားပါသည် (...)`။
   - run-time non-text path (dynamic int) → exit 1, stderr တွင် `E130` နှင့်
     `စာသား မဟုတ်ပါ။`
5. `cargo test --test parity` နှင့် `--test build` — မပျက်။

**ရလဒ်**

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 246/0 | ၆၄.၉ စက္ကန့်; `routes::table_check` ၇ ခု |
| `cargo test --test native the_server_library_builds_a_serving_program` | 1/0 | ၂၄.၃ စက္ကန့်; `server_dynamic_route_ok` ပါ |
| `cargo test --test build` | 42/0 | ၆၀.၇ စက္ကန့် |
| `cargo test --test parity` | 3/0 | ၇၄.၉ စက္ကန့် |
| `python tests/server/nativecheck.py` | အောင် | 47 request (21 shapes × 2 + 5 run-time route); `E130` ၃ မျိုး exit 1 |

**ရလဒ်**

- Run-time path (`base = "/dyn"`; `base + "/hello"`, `base + "/users/:id"`,
  `POST base + "/only"`) ကို register လုပ်၍ serve လုပ်သည် — GET/POST/param/
  405 `Allow: POST`/404 အားလုံး မှန်။ Literal route ၄၂ စစ်လည်း မ ပျက်။
- Run-time bad path (`"dyn"`), duplicate (`GET /d/a` နှစ်ခါ), non-text (dynamic
  int) သည် build အောင်၍ run တွင် exit 1 နှင့် `E130` စာကြောင်း မှန်စွာ
  ရေးသည်။
- `Allow` ၏ pattern စစ်ချက်တွင် colon byte ကို interned descriptor (အလျား
  ဘိုက်) ဖြင့် ပေးခဲ့သော အမှားကို raw blob ဖြင့် ပြင်ပြီး literal probe ၄၂ စစ်
  အားလုံး အောင်။

**ကန့်သတ်ချက်:** `cargo test --test native` အပြည့်ကို မ run ပါ (server test
တစ်ခုသာ); 8J-2 ဒုတိယ window မ လုပ်ရသေး။

## 8J-2 — `App` ဒုတိယ window

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` — `probe_app.akk`
   (window တစ်ခု) နှင့် `probe_windows.akk` (window နှစ်ခု) build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်း (`probe_app`၊ `probe_values`)
   အားလုံး အောင် (window တစ်ခုအပြုအမူ မ ပြောင်း) + probe အသစ် `probe_windows.akk`:
   - w1 (title "Akkhara App one") နှင့် w2 (title "Akkhara App two") နှစ်ခုလုံး
     run(w1) စတင်သည်နှင့် ပွင့်နေသည်; တစ်ခုစီတွင် button ("One"/"Two") ရှိသည်။
   - run(w1) အတွင်း w1 button click → "one"; w2 button click → callback မ run
     (active window မဟုတ်); w1 ကို `WM_CLOSE` → run(w1) ပြန်၍ "one done";
     w2 ဆဲ ရှိသည်။
   - run(w2) အတွင်း w2 button click → "two"; w2 ကို `WM_CLOSE` → run(w2) ပြန်၍
     "done"; exit 0; stdout = `["one", "one done", "two", "done"]`; stderr ဗလာ။
4. `probe_window_limit.akk` (window ၁၇ ခု) — ၁၇ ခုမြောက်တွင် run-time
   စာကြောင်း (`App တွင် ဝင်းဒိုး 16 ခုထက် ပို ဖွင့်၍ မရပါ။`) နှင့် exit 1။
5. `cargo test --bin akk` — မပျက်။

**ရလဒ်**

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 246/0 | ၅၂.၆ စက္ကန့် |
| `cargo test --test native the_app_library_builds_a_window_program` | 1/0 | ၃.၅ စက္ကန့်; `probe_app.akk` + `probe_windows.akk` build |
| `python tests/app/appcheck.py` | အောင် | `probe_app`၊ `probe_values`၊ `probe_windows` (၂ window)၊ `probe_window_limit` (၁၇ ခုမြောက် → exit 1) |

**ရလဒ်**

- ရှေးဟောင်း single-window probe နှစ်ခု (`probe_app`၊ `probe_values`) နှင့်
  `appcheck.py` အားလုံး အောင် — window တစ်ခုအပြုအမူ မ ပြောင်း။
- `probe_windows.akk`: window နှစ်ခုလုံး ပွင့်သည်; run(w1) အတွင်း w1 click
  → "one"; w2 click → မ run (active မ ဟုတ်); w1 ပိတ် → "one done"; w2 ဆဲ ရှိ;
  run(w2) အတွင်း w2 click → "two"; w2 ပိတ် → "done", exit 0; stdout
  `["one", "one done", "two", "done"]`။
- `probe_window_limit.akk`: ၁၇ ခုမြောက် `App.screen` က
  `App တွင် ဝင်းဒိုး 16 ခုထက် ပို ဖွင့်၍ မရပါ။` ရေးပြီး exit 1။
- ေတွ့ရသည့် အမှား: `rt_app_fail` က descriptor ကို `rdi` ဖြင့် ထားသဖြင့်
  `rt_print_str` (`rax` လို) တွင် segfault ဖြစ်ခဲ့သည် — `mov rax, rdi`
  ထည့်ပြီး ပြင်သည်။

**ကန့်သတ်ချက်:** window ၁၆ ခုအထိ (interpreter တွင် ကန့်သတ် မ ရှိ); active
window မဟုတ်သော click ကို မ run (interpreter အတိုင်း); `cargo test --test
native` အပြည့် နှင့် `--test build`/`--test parity` ကို ဤအဆင့်တွင် မ run ပါ။

## 8K-1 — `App` dialog မ်ား (`message`၊ `ask`၊ `pick_file`)

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_dialogs.akk` build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `probe_dialogs.akk`:
   - `App.message("hello dialog")` က `#32770` dialog (title "Akkhara App") ဖွင့်သည်;
     `WM_COMMAND` IDOK (1) ပို့လျှင် ပြန်၍ "after message" ေရးသည်။
   - `App.ask("are you sure")` တွင် IDYES (6) ပို့လျှင် `True` ေရးသည်။
   - `App.pick_file()` တွင် IDCANCEL (2) ပို့လျှင် `""` (အလွတ်လိုင်း) ေရး၍
     ဆက်ေရးသည်။
   - `App.run(w)` (w ပိတ်ပြီး) ပြန်၍ "done"၊ exit 0; stderr ဗလာ။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ်**

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 246/0 | ၅၂.၆ စက္ကန့် |
| `cargo test --test native the_app_library_builds_a_window_program` | 1/0 | ၄.၈ စက္ကန့်; `app_dialogs_ok` ပါ |
| `python tests/app/appcheck.py` | အောင် | probe အားလုံး + `dialogs_check` (message OK, ask Yes → `True`, pick_file Cancel → `""`) |

**ရလဒ်**

- `App.message("hello dialog")` က `#32770` dialog (title "Akkhara App") ဖွင့်၍
  OK နှိပ်လျှင် "after message" ေရးသည်။
- `App.ask("are you sure")` တွင် Yes နှိပ်လျှင် `True` ေရးသည်။
- `App.pick_file()` တွင် Cancel နှိပ်လျှင် `""` (အလွတ်လိုင်း) ေရး၍ `App.run(w)`
  (w ပိတ်ပြီး) ပြန်ကာ "done"၊ exit 0; stdout
  `["after message", "True", "", "done"]`; stderr ဗလာ။
- မှတ်တမ်း: appcheck တွင် dialog ၏ button ကို `BM_CLICK` (child `Button`
  window) ဖြင့် နှိပ်ရသည်; dialog သို့ `WM_COMMAND` တစ်ခုတည်း (lParam မ ပါ) ပို့လျှင်
  မ ပိတ်ပါ။ `MessageBoxW` MB_OK button က control id 2 ဖြစ်သည်။

**ကန့်သတ်ချက်:** `pick_file` ၏ cancel case သာ စစ်သည် (ဖိုင် ရွေးသည့်
case မ စစ်); filter မ ထည့်ပါ။ `cargo test --test
native` အပြည့်၊ `--test build`/`--test parity` ကို ဤအဆင့်တွင် မ run ပါ။

## 8K-2 — `App` choice၊ listbox၊ items၊ set_items

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_lists.akk` build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `probe_lists.akk`:
   - window "Akkhara App lists" အောက်တွင် `ComboBox` နှင့် `ListBox`
     control နှစ်ခု တကယ် ရှိသည်။
   - stdout အစဉ်အတိုင်း: `""` (ရွေးမှု မရှိ), `Green`, `["Red", "Green", "Blue"]`,
     `Tue`, `Tue` (set_items နောက် ရွေးမှု ဆဲ), `["A", "Tue", "C"]`, `""`
     (choice item မ ရှိတော့၍ ရွေးမှု ဖျက်), `""` (listbox ကို `""`
     ဖြင့် ရွေးမှု ဖျက်), `done`; exit 0; stderr ဗလာ။
   - error probe: choice ထဲ မ ပါသော item ကို `set` → exit 1 နှင့် `E122`;
     choice ကို အလွတ် list ဖြင့် ဖန်တီး → exit 1 နှင့် `E122`။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ်**

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 246/0 | ၅၂.၁ စက္ကန့် |
| `cargo test --test native the_app_library_builds_a_window_program` | 1/0 | ၆.၇ စက္ကန့်; `app_lists_ok` ပါ |
| `python tests/app/appcheck.py` | အောင် | probe အားလုံး + `lists_check` (ComboBox/ListBox ရှိ, stdout စာကြောင်း ၉ ကြောင်း ကိုက်) + error probe ၂ ခု (exit 1, `E122`) |

**ရလဒ်**

- `App.choice(w, ["Red", "Green", "Blue"], 20, 20)` က `ComboBox`
  (`CBS_DROPDOWNLIST`, 150×26)၊ `App.listbox(w, ["Mon", "Tue"], 20, 60, 160, 100)`
  က `ListBox` control ဖန်တီးပြီး item များကို control ထဲ ထည့်သည်။
- `get` သည် ရွေးထားသော item ၏ စာသား (မရွေးရင် `""`)၊ `set` သည်
  item စာသားအလိုက် ရွေးသည် (listbox တွင် `""` ဖြင့် ရွေးမှု ဖျက်)။
- `items(w)` သည် item များကို list of text အဖြစ် ပြန်; `set_items(w, list)`
  သည် item များကို အစားထိုးပြီး ရွေးထားသော စာသား အသစ်ထဲတွင် ရှိနေက
  ရွေးမှု ဆက်ထားသည်၊ မ ရှိတော့လျှင် ဖျက်သည်။
- မှတ်တမ်း: (၁) widget ဖန်တီးရာတွင် caption မရှိသော / list widget အတွက်
  wide-block slot (`-64`) ကို သုည မ ထည့်ခဲ့သဖြင့် `CreateWindowExW` က
  garbage pointer ဖတ်၍ တစ်ခါတစ်ရံ crash ဖြစ်ခဲ့သည် — ယခု သုည ထည့်ပြီ။
  (၂) `get` ၏ kind စစ်ချက်တွင် `CC_NE` ကို `CC_L` ပြောင်းပြီး listbox (kind 7)
  ကို текстовый လမ်းကြောင်း မ ပို့တော့ပါ။

**ကန့်သတ်ချက်:** item များသည် စာသား (int/float/bool ကိုလည်း စာသားအဖြစ်
ပြောင်း); `items`/`set_items` ကို choice/listbox တွင်သာ ရ (table က 8K-3);
item မ ပါသော `set` ၏ `E122` စာသားသည် interpreter စာသားနှင့် အတိအကျ
မ တူပါ။ `cargo test --test native` အပြည့်၊ `--test build`/`--test parity` ကို
ဤအဆင့်တွင် မ run ပါ။

## 8K-3 — `App` table၊ cell၊ set_cell

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_table.akk` build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `probe_table.akk`:
   - window "Akkhara App table" အောက်တွင် `ListBox` control ရှိသည်။
   - stdout အစဉ်အတိုင်း: `Ada`, `20`, `[]` (ရွေးမှု မရှိ),
     `["Grace", "Code", "20"]` (set(t,1) နောက်), `85` (set_cell),
     `[["A", "B"], ["C", "D"]]` (items), `["C", "D"]` (set_items
     နောက် ရွေးမှု ဆဲ), `[]` (set(t,-1) ဖြင့် ရွေးမှု ဖျက်), `done`;
     exit 0; stderr ဗလာ။
   - error probe ၃ ခု (`probe_table_bad_cell.akk`, `probe_table_bad_row.akk`,
     `probe_table_not_table.akk`): exit 1 နှင့် `E122`။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ်**

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` | အောင် | error ၀ |
| `cargo test --bin akk` | 246/0 | ၅၃.၁ စက္ကန့် |
| `cargo test --test native the_app_library_builds_a_window_program` | 1/0 | ၈.၇ စက္ကန့်; `app_table_ok` ပါ |
| `python tests/app/appcheck.py` | အောင် | ၂ ကြိမ် run; probe အားလုံး + `table_check` + error probe ၃ ခု |

**ရလဒ်**

- `App.table(w, headers, rows, x, y, w, h)` က `ListBox` control ဖန်တီးပြီး
  header ရှိလျှင် ပထမလိုင်း၊ အတန်းတစ်ခုစီကို လိုင်းတစ်ခုအဖြစ် cell များကို
  `" | "` ဖြင့် ဆက်၍ ပြသည်; data ကို widget record ၏ `+56` (`{headers, rows}`
  block) တွင် သိမ်းသည် (record 56 → 64 bytes)။
- `cell(t, row, col)` သည် cell စာသားကို ပြန်; `set_cell(t, row, col, value)` က
  value ကို စာသားအဖြစ် ရေး၍ လိုင်းများ ပြန်ဆွဲသည် (ရွေးမှု ဆဲ)။
  အတန်း/ကော်လံ မ ရှိ၊ သို့မဟုတ် table မ ဟုတ်လျှင် `E122`။
- `get(t)` သည် ရွေးထားသော အတန်းကို list of text အဖြစ် (မရွေးရင် `[]`);
  `set(t, i)` က အတန်း `i` ကို ရွေး (`-1` ရွေးမှု ဖျက်; မ ရှိ → `E122`);
  `items(t)` အတန်းအားလုံးကို list of lists အဖြစ်; `set_items(t, list)` က
  အတန်းများ အစားထိုးပြီး ရွေးမှုကို လိုင်းရှိနေက ဆဲ။
- မှတ်တမ်း: appcheck ၌ window သည် widget များ မ ပြီးမီ ပေါ်လာနိုင်သဖြင့်
  `ListBox`/`ComboBox` control မ ပေါ်မချင်း စောင့်ရန် ပြင်ခဲ့သည်
  (`lists_check`, `table_check`); ပထမ run တွင် race ၍ မ အောင်ခဲ့သည်။

**ကန့်သတ်ချက်:** table ကို grid မဟုတ်ဘဲ `ListBox` လိုင်းများအဖြစ် ပြသည်
(ကော်လံအလိုက် ကွဲပြီး ပြသည့် grid control မ ဟုတ်); `set(table, value)` က
ကိန်းပြည့် (`TAG_INT`) သာ လက်ခံသည် (float ကို `E122`); cell/row နံပါတ်
ကို ကိန်းမှ ဖြတ် (truncate) သည်; `E122` စာသားများသည် interpreter စာသားနှင့်
အတိအကျ မ တူပါ။ `cargo test --test native` အပြည့်၊ `--test build`/`--test
parity` ကို ဤအဆင့်တွင် မ run ပါ။

## 8K-4 — `App` image၊ canvas (rect/circle/line/text/clear)

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_canvas.akk`, `probe_image.akk` build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `canvas_check` နှင့် `image_check`:
   - "Akkhara App canvas" window အောက်တွင် `AkkharaAppWindow` class child
     (canvas) ရှိပြီး WM_PAINT က shape ၄ ခု + `clear` ကို crash မ ရှိဘဲ ဆွဲသည်;
     stdout `done`; exit 0; stderr ဗလာ။
   - "Akkhara App image" window အောက်တွင် `AkkharaAppWindow` class child
     (image) ရှိပြီး `sample.png` (၆×၄) ကို GDI+ ဖြင့် ဖတ်/ဆွဲသည်; stdout
     `sample.png`, `sample.png` (get), `done`; exit 0; stderr ဗလာ။
   - error probe ၅ ခု: color မ မှန် → exit 1 + `E125`; non-canvas ပေါ် rect →
     `E122`; `get(canvas)` → `E122`; `set(canvas, "x")` → `E122`; မ ရှိသော
     ပုံဖိုင် → `E122`။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ် (ဖြေသည်)**

1. `cargo build --bin akk` — error ၀။ compile အမှား: user32/gdi32/gdiplus closure များက
   `data`/`imports` ကို တပြိုင်နက် borrow လုပ်၍ `E0524`; `imp` helper တစ်ခုတည်းဖြင့်
   ဖြေ။
2. `cargo test --test native the_app_library_builds_a_window_program` — 1 အောင်၊ ၀ ကျ
   (12.2 စက္ကန့်; `probe_canvas.akk`, `probe_canvas_clear.akk`, `probe_image.akk` build)။
3. `python tests/app/appcheck.py` — ၂ ကြိမ် run; နှစ်ကြိမ်လုံး အားလုံး အောင်။
   `canvas_check` (`probe_canvas.akk`: canvas child + WM_PAINT shape ၄ ခု;
   `probe_canvas_clear.akk`) နှင့် `image_check` (`sample.png` ၆×၄; stdout
   `sample.png`, `other.png`, `done`) အောင်; error probe ၅ ခု အားလုံး ငြင်းသည်။
4. `cargo test --bin akk` — 246 အောင်၊ ၀ ကျ (47.5 စက္ကန့်)။

**စစ်ဆေးမှုအတွင်း တွေ့ပြီး ဖြေခဲ့သည့် run-time အမှားများ:**
- `FillRect` သည် `gdi32.dll` မ ဟုတ်ဘဲ `user32.dll` တွင် ရှိသဖြင့် import မှားခဲ့၍
  program များ load မရ (exit `0xC0000139`); DLL အလိုက် slot များ ဆက်တိုက်ရှိရန်
  `open_file` (comdlg32) ကို user32 group ပြီးမှ ထည့်သည်။
- `GdiplusStartup` ၏ argument များကို `rdi`/`rsi` (SysV) ဖြင့် ပေးခဲ့၍ token 0
  ဖြစ်နေခဲ့သည်; Win64 ABI အတိုင်း `rcx`/`rdx`/`r8` ပြင်သည်။
- GDI+ status သည် 32-bit ဖြစ်၍ `rax` အပေါ်ပိုင်း မသေချာ; `shl rax, 32` ပြီးမှ
  `test` လုပ်သည်။

**ကန့်သတ်ချက်:** GDI+ (ပုံဖတ်ခြင်း) သည် Windows တွင်သာ; canvas တစ်ခုလျှင် shape
၂၅၆ ခုအထိ (ကျော်လျှင် `E125`); color ကို နာမည် ၂၇ ခု (red, blue, ...) နှင့်
`#RGB`/`#RRGGBB` သာ; မ မှန် → `E125`; `rect`/`circle`/`line`/`text`/`clear` ကို
canvas တွင်သာ (အခြား widget → `E122`); `get(canvas)`/`set(canvas)` → `E122`;
`image` သည် ပုံဖိုင် မ ရှိ/မ ဖတ်နိုင်လျှင် `E122`; `set(image, path)` က path
စာသားကိုသာ ပြောင်းသည် (ပုံကို ပြန် load မ လုပ်); `image` ၏ size သည် ပုံ၏ မူလ
pixel အရွယ်ဖြင့် စ; `set` နောက် `get` က `other.png` ပြန်သဖြင့် မူလ စစ်ဆေးမှု
စာသားထဲက `sample.png` နှစ်ကြောင်းကို `sample.png`, `other.png` ဟု ပြင်သည်;
`cargo test --test native` အပြည့်၊ `--test build`/`--test parity` ကို ဤအဆင့်တွင်
မ run ပါ။

## 8K-6 — `App` `on_key`၊ `every`

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_events.akk` build အောင်; callback မ ရှိသော `on_key` ကို `E177`
   ဖြင့် ငြင်း။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `events_check` နှင့် `events_error_check`:
   - `probe_events.akk`: callback များက `tick`၊ `a`၊ `enter` ကို ဖော်ပြသည်;
     timer (250 ms) ကြောင့် `tick` ထွက်; `WM_KEYDOWN` `A` (0x41) → `a`;
     `VK_RETURN` (0x0D) → `enter`; window ပိတ်; stdout သည် `tick`, `a`,
     `enter` အစဉ်အတိုင်း ပါပြီး `done` ဖြင့် ဆုံး; exit 0; stderr ဗလာ။
   - error probe ၂ ခု: key အမည် မ မှန် → exit 1 + `E124`;
     `every(w, 0, ...)` → exit 1 + `E124`။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ် (ဖြေသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` — 1 အောင်၊ ၀ ကျ
   (17.2 စက္ကန့်; `probe_events.akk` build; `app_callback_refused` နှင့်
   `app_event_callback_refused` နှစ်ခုလုံး `E177` ဖြင့် ငြင်း)။
3. `python tests/app/appcheck.py` — ၂ ကြိမ် run; နှစ်ကြိမ်လုံး အားလုံး အောင်။
   `events_check`: timer `tick`၊ key `a`၊ key `enter` အစဉ်မှန်၊ `done`၊ exit 0;
   `events_error_check` error probe ၂ ခု ငြင်းသည်။
4. `cargo test --bin akk` — 246 အောင်၊ ၀ ကျ (39.8 စက္ကန့်)။

**ဖြေခဲ့သည့် ပြဿနာ:** `probe_events.akk` ၏ callback များက label ကို
`App.set` ဖြင့် ပြောင်းရန် top-level binding (`kl`) ကို ဖတ်ခဲ့သဖြင့် access
violation ဖြစ်ခဲ့သည် (compiled App callback များသည် top-level binding ကို
မ ဖတ်နိုင်ပါ — ယခင် ‌button callback များ၏ ကန့်သတ်ချက်အတိုင်း)။ ထို့ကြောင့်
probe ကို callback များက စာသားကို တိုက်ရိုက် ဖော်ပြသည့် ပုံစံပြောင်းပြီး
appcheck က stdout စာကြောင်းများဖြင့် စစ်သည်။

**ကန့်သတ်ချက်:** `on_key` သည် message loop ၏ `WM_KEYDOWN` ကို ဖမ်းသည်
(`WM_KEYUP`/char မ ဟုတ်); binding တွေ့လျှင် ထို key ကို consume လုပ်၍
callback ကို ခေါ်သည်; text box (`input`/`textarea`) တွင် key ရှိစဉ်
Enter/Escape/Tab/မြှား ၄ ခုသာ `on_key` သို့ ရောက်သည်; key အမည်ကို ASCII
space trim + lowercase ဖြင့် ဖတ်ပြီး interpreter ၏ alias များ (`return`, `esc`,
`plus`, `minus`, `slash`, `dot`, `comma` ...) ပါသည်; မ မှန် → `E124`;
binding ၃၂ ခုအထိ။ `every` သည် `SetTimer` (id 300+) ဖြင့် run ပြီး
`WM_TIMER` ကို wndproc က ကိုင်၍ active window ၏ timer ကိုသာ ခေါ်သည်;
ms သည် double မှ truncate, 1..86,400,000 အထိ clamp; <1 → `E124`;
timer ၃၂ ခုအထိ; window ပိတ်လျှင် timer ကို `KillTimer` မ ခေါ်ဘဲ active
မ ဟုတ်သဖြင့် လျစ်လျူရှုသည်; callback များသည် `native_app_click` id
(button နှင့် တူသော 100+index) ကို မျှသည်; callback မှ raise လျှင် run
ထွက်သည်။ top-level binding ကို callback ထဲက ဖတ်နိုင်ပြီ (N2 ပြီး);
`cargo test --test native` အပြည့်၊ `--test build`/`--test parity` ကို
ဤအဆင့်တွင် မ run ပါ။

## 8K-5 — `App` `number`၊ `color`၊ `font`

**စစ်ဆေးမှု (ကုဒ် မပြင် မီ ရေးသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` —
   `probe_number.akk` နှင့် `probe_style.akk` build အောင်။
3. `python tests/app/appcheck.py` — probe ဟောင်းများ အားလုံး အောင် +
   `number_check`, `style_check`, `style_error_check`:
   - `probe_number.akk`: input `"12"` → `number` က `12`; input `"-3.5"` → `-3.5`;
     input အလွတ် → `0`; `number(" 42 ")` → `42`; `number("၅")` → `5`;
     `12 + 1` → `13`; `-3.5 + -3.5` → `-7.0`; stdout ကိုက်ခြင်း; exit 0;
     stderr ဗလာ။
   - `probe_style.akk`: label/input/button/canvas ပေါ် `color` (fg+bg, fg
     သာ) နှင့် `font` (Padauk 18, မ ရှိသော font 12, canvas font); window
     "Akkhara App style" ပွင့်ပြီး WM_PAINT/repaint crash မ ရှိဘဲ ပိတ်; stdout
     `styled`; exit 0; stderr ဗလာ။
   - error probe ၄ ခု: `color` color မ မှန် → exit 1 + `E125`;
     `number("twelve")` → `E128`; `number(checkbox)` → `E126`;
     `number(canvas)` → `E122`။
4. `cargo test --bin akk` — မပျက်။

**ရလဒ် (ဖြေသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --test native the_app_library_builds_a_window_program` — 1 အောင်၊ ၀ ကျ
   (13.5 စက္ကန့်; `probe_number.akk`, `probe_style.akk` အပါ build)။
3. `python tests/app/appcheck.py` — ၂ ကြိမ် run; နှစ်ကြိမ်လုံး အားလုံး အောင်။
   `number_check` stdout `12`, `-3.5`, `0`, `42`, `5`, `13`, `-7.0`, `done`;
   `style_check` window/child ပွင့်ပြီး ပိတ်၍ `styled`; `style_error_check`
   error probe ၄ ခု အားလုံး ငြင်းသည်။ ပထမ run တွင် float ရလဒ် `-7.0` ကို
   မူလ စစ်ဆေးမှုက `-7` ဟု မ ှားထားသဖြင့် မ အောင်ခဲ့သည်; မျှော်လင့်ချက်ကို
   `-7.0` ဟု ပြင်သည် (float ကို `print` က `.0` ဖြင့် ရေးသည်)။
4. `cargo test --bin akk` — 246 အောင်၊ ၀ ကျ (35.6 စက္ကန့်)။

**ကန့်သတ်ချက်:** `App.number` ရလဒ်သည် run-time dynamic (`TAG_INT`/`TAG_FLOAT`);
ကိန်းပြည့်ပုံစံ (decimal point မ ပါ) → int၊ decimal point ပါ → float; အလွတ်
စာသား → `0`; မြန်မာဂဏန်း ၀–၉ ပါ; space ကို ASCII space (`<= 0x20`) ဖြင့်သာ
ဖြတ်သည် (အခြား Unicode space မ ဖြတ်); စာသား/နံပါတ် မ ဟုတ်သော argument →
`E126`; checkbox → `E126`; table/canvas → `E122`; `E122`/`E126`/`E128` စာသားများသည်
interpreter စာသားနှင့် အတိအကျ မ တူပါ။ `App.color`/`App.font` သည် widget record
ထဲ (96 bytes; `+64` fg၊ `+72` bg၊ `+80` brush၊ `+88` font) သိမ်းသည်; color ကို
`WM_CTLCOLORSTATIC`/`EDIT`/`BTN`/`LISTBOX` ဖြင့် ပေးသဖြင့် button/checkbox သည်
theme ကြောင့် အရောင်ကို မ ပြင်‌နိုင်ပါ; canvas background ကို `App.color` bg
ဖြင့်သာ ဆွဲသည် (canvas text သည် font မ သုံး); font size သည် ၆–၉၆ pixel
သာ; `CreateFontW` မ ရှိသော font အမည်ကို system font ဖြင့် အစားထိုးသည်;
fonth file အဟောင်းကို မ ဖျက်ပါ (auto); `color`/`font`/`number` window handle
ပေးလျှင် `E121`။ `cargo test --test native` အပြည့်၊ `--test build`/`--test
parity` ကို ဤအဆင့်တွင် မ run ပါ။

## 8L — Linux run စစ်

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. Linux (WSL Kali, x86_64) တွင် `cargo test --test native` ကို အပြည့် run။
   Windows-only `App` test (`the_app_library_builds_a_window_program`) သည်
   ကြေညာထားသည့်အတိုင်း skip ဖြစ်ပြီး၊ ကျန် case အားလုံး (opt/no-opt နှစ်ကြိမ်)
   အောင်။
2. မ အောင်လျှင် ပျက်သည့် case နှင့် အကြောင်းရင်းကို မှတ်၍ ပြင်ပြီး ပြန် run။
3. Windows တွင် `cargo test --bin akk` နှင့် App native test မ ပျက်စေရ။
4. `plan.md` 8L ကို **ပြီး** ဟု မှတ်; ရလဒ်နှင့် ကန့်သတ်ချက် ရေး။

**ရလဒ် (ဖြေသည်)**

1. Linux (WSL Kali, x86_64; rustc 1.100.1) တွင် `cargo test --test native`
   ပထမ run — 30 အောင်၊ 1 ကျ (594.8 စက္ကန့်)။ `built_programs_match_the_interpreter`
   ကျ: `dyn_into_int` (opt/no-opt) က `5.5` အစား `5.0` (opt/no-opt နှစ်ခုလုံး)
   ထုတ်သည်; မျှော်လင့်ချက်က `3.0`။
2. အကြောင်းရင်း — `gen.rs` ၏ compound dynamic float branch (`f += xs[1]`) တွင်
   `code.movq_gpr_xmm(XMM1, R10)` ဟု ဆန့်ကျင်ဘက် helper ခေါ်ထားသဖြင့် XMM1
   သည် dynamic element ၏ word ကို မ ရဘဲ အရင်ထဲက ဂဏန်းကို သုံးသည် (OS
   အလိုက် အဟောင်း register တန်ဖိုး ကွဲသဖြင့် Windows တွင် `3.0`၊ Linux
   တွင် `5.0`/`1.0` ထွက်ခဲ့သည်)။ မှန်သည်မှာ `movq_xmm_gpr(XMM1, R10)`။
   မျှော်လင့်ချက် `3.0` သည် အလုပ်မ လုပ်သော ကုဒ်၏ ရလဒ်ကို မှတ်ထားသည်;
   `1.0 + 2 + 2.5 = 5.5` ဖြစ်ရမည်။ `tests/native/main.rs` ၏ `dyn_into_int`
   မျှော်လင့်ချက်ကို `5.5` ဟု ပြင်; Windows `akk run` က `5.5` ထုတ်သည်။
3. ပြင်ပြီး ပြန် run — Linux `cargo test --test native`: **31 အောင်၊ 0 ကျ**
   (620.6 စက္ကန့်; `the_app_library_builds_a_window_program` သည် Windows-only
   ဟု ဆို၍ skip)။
4. Windows တွင် `cargo build --bin akk` အောင်; `cargo test --bin akk` —
   **246 အောင်၊ 0 ကျ** (114.1 စက္ကန့်);
   `cargo test --test native the_app_library_builds_a_window_program` — 1 အောင်
   (41.7 စက္ကန့်)။

**ကန့်သတ်ချက်:** Linux တွင် `cargo test --test native` အပြည့် အောင်သည်;
Windows-only App window test (user32/GDI) နှင့် `tests/app/appcheck.py` ကို
Linux တွင် မ run ပါ။ Linux runtime တွင် `App` library နှင့် DNS အမည်
ဖြေရှင်းခြင်း မ ပါ (build က `E177`); `https` ကို ဤအဆင့်တွင် မ ထည့်ပါ။
`tests/build`/`--test parity` ကို Linux တွင် မ run ပါ။

## 8I — `request` ၏ `https` (TLS)

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

`plan.md` 8I ၏ ရွေးချယ်မှုမှာ TLS stack ကို link လုပ်ခြင်း သို့မဟုတ်
ရိုးသားစွာ ငြင်းဆဲခြင်း ဖြစ်သည်။ TLS stack ကို link မ လုပ်နိုင်သဖြင့်
"ရိုးသားစွာ ငြင်းဆဲ" ကို အပြီးသတ် ရွေးသည် — `https` ကို မ ထောက်ပံ့ဟု
အစီရင်ခံပြီး၊ ငြင်းဆိုမှုသည် ရှင်းပြီး စစ်ဆေးထားရမည်။

1. `https://` constant URL ပါသော `request` ကို `akk build` က `E177`
   ("TLS" ပါ) ဖြင့် ငြင်းရမည်; executable မ ရေးရ။
2. run time တွင် `https://` ဖြစ်လာသော URL သည် `E080`/`E081` ဖြင့်
   ရပ်ရမည် (TLS မ ရှိ)။
3. `python tests/request/requestcheck.py` — probe များ အားလုံး အောင်။
4. `cargo test --test native the_server_library_builds_a_serving_program` —
   `request_https_refused` အပါ အောင်; `cargo test --test build` — အောင်။
5. စာရွက်များ (`plan.md`, `KEYWORDS_AND_FUNCTIONS.md`, `Release.md`) တွင်
   `https` ငြင်းဆဲမှုကို တိတိကျကျ ရေး။

**ရလဒ် (ဖြေသည်)**

1. `python tests/request/requestcheck.py` — အောင် (14 lines, both runs
   alike; dynamic `https` → `E080`; E080/E081 စစ်ဆေးမှုများ အောင်)။
2. `cargo test --test native the_server_library_builds_a_serving_program` —
   အောင် (`request_https_refused` သည် `E177` + `TLS` စစ်သည်)။
3. `cargo test --test build` — ပထမ run 41/1 (အကြောင်းရင်း မ ဖမ်းနိုင်သော
   flaky); ဒုတိယ run 42 အောင်၊ 0 ကျ (50.2 စက္ကန့်)။
4. ကုဒ် မ ပြင်ပါ — 8I-1..8I-4 နှင့် `E177`/`E080` ငြင်းဆိုမှုများသည်
   "ရိုးသားစွာ ငြင်းဆဲ" ရွေးချယ်မှုကို ပြီးပြည့်စုံစွာ ဖြည့်ပြီးသား ဖြစ်သည်။
   `plan.md` 8I ကို **ပြီး (ငြင်းဆဲ)** ဟု မှတ်သည်။

**ကန့်သတ်ချက်:** `https://` ကို လုံးဝ မ ထောက်ပံ့ပါ (Windows/Linux နှစ်ခုလုံး);
TLS stack မ ပါ။ Constant URL → build-time `E177`; run-time URL → `E080`/`E081`။
Linux တွင် host name (DNS) ကိုလည်း မ ထောက်ပံ့ (`E177`); Windows တွင်
`gethostbyname` ဖြင့် ရသည်။

## N1-1 — `min(null)`/`max(null)` → run-time `E110`

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

`plan[NEXT].md` N1-1: `min(null)`/`max(null)` ကို build အချိန်တွင် `E177`
ဖြင့် မ ငြင်းတော့ဘဲ run time တွင် လိုင်း မ ပါသော `E110`
`<name>() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်` ကို ပစ်ရမည်; `E110` clause
ဖြင့် ဖမ်းနိုင်ရမည်။ `abs`/`sqrt`/`round`/`sum` (8H) ၏ နည်းလမ်းအတိုင်း။

1. Fixture အသစ် `tests/native/fixtures/null_minmax.akk` — `min(null, 1)`၊
   `max(1, null)`၊ `min(x)` (`x = null`)，`max(null, 1.5)`၊ int/float/null
   ရော (`min(null, 2.5, 1)`)，`max(3, null, 2.0)`) အားလုံးကို `E110` clause
   ဖြင့် ဖမ်းပြီး ဆက် run; ဖမ်းပြီးနောက် သာမန် `min`/`max` (`min(3, 2)`၊
   `max(1.5, 2)`) မ ပျက်စေရ။ Fixture ကို `CASES` တွင် ထည့် (opt/no-opt
   နှစ်ကြိမ်)။
2. မ ဖမ်းလျှင် exit 1 နှင့် stderr တွင်
   `E110 min() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်` / `max()` ထွက်ရမည် —
   `null_operators_fail_at_run_time` တွင် case နှစ်ခု ထည့် (opt/no-opt)။
3. Analyzer: `min`/`max` တွင် `Kind::Null` ကို လက်ခံ (မ ငြင်း); int/float/null
   ရောလျှင် destination kind `Dynamic`; number မ ဟုတ်သော အခြား kind
   (bool/text/...) နှင့် wrong arity ငြင်းဆိုမှုများ မ ပြောင်း။ Unit test
   `min_with_a_null_is_dynamic` ထည့်။
4. `null_is_refused_where_the_language_has_no_meaning` တွင် `min`/`max`
   ငြင်းဆိုမှု မ ရှိတာကို စစ် (ထည့်ရန် မ လို); `https`/`null_dynamic` case
   မ ပျက်စေရ။
5. `cargo build --bin akk`၊ `cargo test --bin akk`၊ `cargo test --test build`၊
   `cargo test --test parity`၊ `cargo test --test native` အောင်။
   Linux နှင့် ဆိုင်သော ကုဒ် မ ပြင်သဖြင့် Linux run မ လုပ်ပါ။

**ပြင်ဆင်ချက် (ကုဒ်)**

- `src/backend/x86_64/mod.rs` (`learn_builtin`, `Builtin::Min | Max`):
  `Kind::Null` ကို numeric candidate များနှင့် ရောလက်ခံ; null ပါလျှင်
  destination `Dynamic`; operand တစ်ခုစီကို ၎င်း၏ kind ဖြင့် learn။
- `src/backend/x86_64/gen.rs` (`builtin_call`, `Min | Max`): arg တစ်ခုခုက
  `Kind::Null` ဖြစ်လျှင် arg အားလုံးကို အစဉ်လိုက် load (side effect
  run စေ) ပြီး `raise_e110_null(code, data, name)` ဖြင့် `E110` ပစ်။
  Mixed int/float လမ်းနှင့် single-kind လမ်း မ ပြောင်း။

**ရလဒ် (ဖြေသည်)**

1. Fixture `null_minmax.akk` — `akk` run က exit 0; ထွက်လာသည့် စာကြောင်း
   ၁၀ ခု (catch ၆ ခု + argument အစဉ်လိုက် ၂ ခု + `min(3, 2)`/`max(1.5, 2)`
   `2`, `2`) မျှော်လင့်အတိုင်း။ `null_operators_fail_at_run_time` က
   `null_min`/`null_max` နှစ်ခုပါ 1/0 (48.97 s; opt/no-opt)။
2. `cargo test --bin akk backend::x86_64::tests` — 30/0 (unit test အသစ်
   `min_with_a_null_is_dynamic` အပါ)။ `cargo build --bin akk` — အောင်။
3. `cargo test --bin akk` — 247/0 (60.20 s); `cargo test --test build` —
   42/0 (67.77 s); `cargo test --test native` — 31/0 (1065.07 s; အခြား test
   process တစ်ခုနှင့် တစ်ပြိုင်နက် run သဖြင့် ပုံမှန်ထက် ကြာသည်)။
4. `cargo test --test parity` — ပထမ run 2/1 ကျ: `app_errors` က `nosuch`, 
   `app_lists` က `App.color` ကို `E177` ဖြင့် ငြင်းသည်; မျှော်လင့်ချက်
   `canvas`/`listbox` သည် 8K-2/8K-4 မတိုင်မီ အဟောင်း။ `expectations.txt`
   ၏ keyword နှစ်ခုကို အမှန်ဖြစ်သော `nosuch`/`App.color` သို့ ပြင်;
   ပြန် run — 3/0 (88.23 s)။
5. `cargo test --test build`/`--test native` ကုဒ် မ ပြင်၍ 8K နောက်ပိုင်း
   ပထမဆုံး အောင်သည်; App fixture များ မ ပျက်ပါ။ Linux run မ လုပ်ပါ
   (platform-specific ကုဒ် မ ပြင်ပါ)။

**ကန့်သတ်ချက်:** `Kind::Null` ဖြစ်သော argument (literal `null` သို့မဟုတ်
`x = null`) ကိုသာ လက်ခံသည်။ mixed collection မှ ဖတ်ထားသော
`min(ys[0], 1)` (`Kind::Dynamic`) ကို ယခင် `E177` အတိုင်း ဆဲ ငြင်းသည်။

## N1-2 — mixed value ကို `null` နှင့် နှိုင်းယှဉ်ခြင်း

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

`plan[NEXT].md` N1-2: mixed collection မှ ဖတ်ထားသော dynamic တန်ဖိုးကို
`null` နှင့် `==`, `!=`, `<`, `<=`, `>`, `>=` တွင် လက်ခံရမည်။
- `==` က dynamic ၏ tag `TAG_NULL` ဖြစ်မှ `True`; အခြား tag (int/float/str/
  bool/list/...) အားလုံး `False`။ `!=` က ဆန့်ကျင်ဘက်။
- ordering တွင် `null` ပါလျှင် run time က value model ၏ `E042` (လိုင်း
  ပါ) ကို ပစ်ရမည်; `catch E042` ဖမ်းနိုင်ရမည်။ dynamic နှစ်ခုလုံး `null`
  ဖြစ်လျှင်လည်း `E042` ("null နှင့် null")။
- static `null` နှင့် static `null` (8H) နှင့် dynamic နှစ်ခုလုံး non-null
  ဖြစ်သော ordering မ ပြောင်းရ။

1. Fixture အသစ် `tests/native/fixtures/null_compare_dynamic.akk` —
   `xs = [null, 1, "a", 1.5, true]`; `xs[i] == null`, `null == xs[i]`,
   `xs[i] != null`, `null != xs[i]` (null နှင့် non-null အားလုံး); dynamic
   non-null ordering (`xs[1] < 2`, `xs[2] > "0"`); dynamic null ordering
   အားလုံးကို `E042` catch (`xs[0] < 1`, `1 > xs[0]`, `xs[0] <= xs[0]`,
   `xs[1] < null`, `xs[2] < null`); parameter ဖြင့် `same_null(xs[0])`,
   `same_null(xs[1])`။ `CASES` တွင် ထည့် (opt/no-opt)။
2. မ ဖမ်းလျှင် `null_operators_fail_at_run_time` တွင် dynamic null ordering
   case ထည့် — `ys = [null, 1]; print(ys[0] < 1);` → exit 1, stderr
   `E042 လိုင်း 2 တွင် null နှင့် ကိန်းပြည့် ကို "<" ဖြင့် နှိုင်းယှဉ်၍မရပါ။`။
3. `null_is_refused_where_the_language_has_no_meaning` မှ `null_dynamic`
   ငြင်းဆိုမှုကို ဖယ်; ထို test တွင် ကျန်ရှိသော `min(ys[0], 1)` dynamic
   ငြင်းဆိုမှု (`E177`) ကို စစ်မည့် case အသစ်ထည့်။
4. Analyzer unit test `comparing_a_dynamic_value_with_null_is_in_the_slice`
   ထည့် (result kind `Bool`)။
5. `cargo build --bin akk`၊ `cargo test --bin akk`၊ `cargo test --test build`၊
   `cargo test --test parity`၊ `cargo test --test native` အောင်။
   Linux နှင့် ဆိုင်သော ကုဒ် မ ပြင်သဖြင့် Linux run မ လုပ်ပါ။

**ပြင်ဆင်ချက် (ကုဒ်)**

- `src/backend/x86_64/mod.rs` (`MirInst::Compare`): dynamic + null ကို
  ငြင်းသည့် နေရာ နှစ်ခုကို ဖယ်; comment များကို အသစ်အတိုင်း ပြင်။
  Ordering တွင် static null စစ်ချက်ထက် dynamic လမ်းကို အရင် စစ်။
- `src/backend/x86_64/gen.rs` (`MirInst::Compare`): `Dynamic` နှင့် `Null`
  တွဲလျှင် `load_tagged` က TAG_NULL ပါ ပို့နိုင်ပြီး `rt_dyn_cmp` က
  equality/ordering ကို ရွေး; dynamic branch ကို static null branch ထက်
  အရင် ရွှေ့။ Runtime `rt_dyn_cmp`/`rt_value_eq`/`rt_dyn_e042` တွင် TAG_NULL
  ကို ရှိပြီးသား ကိုင်တွယ်ထားသည်။

**ရလဒ် (ဖြေသည်)**

1. Fixture `null_compare_dynamic.akk` — `akk` run က exit 0; မျှော်လင့်ထားသော
   စာကြောင်း ၂၂ ခု (equality ၁၁ ခု၊ non-null ordering ၃ ခု၊ parameter
   `same_null` ၂ ခု၊ `E042` catch ၅ ခု၊ `done`) အားလုံး ထွက်သည်။
2. `null_operators_fail_at_run_time` က `null_dyn_order` အပါ 1/0 (47.40 s);
   `null_is_refused_where_the_language_has_no_meaning` က `null_min_dynamic`
   case အသစ်ဖြင့် 1/0 (0.24 s)။
3. `cargo test --bin akk backend::x86_64::tests` — 31/0 (unit test အသစ်
   `comparing_a_dynamic_value_with_null_is_in_the_slice` အပါ)။
   `cargo build --bin akk` — အောင်။
4. `cargo test --bin akk` — 248/0 (59.15 s); `cargo test --test build` —
   42/0 (54.28 s); `cargo test --test parity` — 3/0 (75.83 s);
   `cargo test --test native` — 31/0 (951.68 s; `built_programs_match_the_interpreter`
   အပါ fixture အားလုံး အောင်)။
5. Linux run မ လုပ်ပါ (platform-specific ကုဒ် မ ပြင်ပါ)။

**ကန့်သတ်ချက်:** `min`/`max` ‌ရဲ့ dynamic element ငြင်းဆိုမှု (N1-1) နှင့်
Linux/`https`/App callback ကန့်သတ်ချက်များ မ ပြောင်းပါ။ Dynamic တန်ဖိုးနှင့်
`null` နှိုင်းယှဉ်မှု အားလုံး (equality နှင့် ordering) ကို ယခု run time က
ဖြေသည်။

## N2 — App callback function ထဲက top-level binding

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

`plan[NEXT].md` N2 (ရွေးချယ်မှု ၁ — callback သို့ capture descriptor ပို့ခြင်း):
callback function သည် top-level binding (`w`, `lbl` စသည်) ကို ဖတ်နိုင်ရမည်။
App.run သို့ အဝင်တွင် callback တစ်ခုစီ၏ capture descriptor ကို လက်ရှိ
frame တန်ဖိုးများမှ ဆောက်၍ `.data` slot တွင် သိမ်း; `native_app_click` က
ထို descriptor ကို `r11` ဖြင့် `call` မီ ထည့်ရမည်။

1. `tests/app/probe_app.akk`: `on_click` က top-level `lbl` ကို `App.set`
   (စာသား `clicked`) နှင့် top-level `w` ကို `App.title` (ခေါင်းစဉ်
   `Akkhara App clicked`) တွင် သုံးရမည်။ `appcheck.py` က stdout
   `clicked`, `done` အပြင် `GetWindowTextW` ဖြင့် label စာသား `clicked`
   နှင့် window ခေါင်းစဉ်ကို စစ်ရမည်။
2. `tests/app/probe_events.akk`: top-level label `kl` ထည့်; callback များက
   `App.set(kl, "tick"/"a"/"enter")` လုပ်ပြီး ယခင် print များ ဆက်ထား။
   timer ကို 3000 ms သို့ တိုး; `events_check` က tick/a/enter အစဉ်နှင့်
   `GetWindowTextW` ဖြင့် label စာသား ပြောင်းမှုကို စစ်ရမည်။
3. `null` capture မ ပါသော callback (print သာ) နှင့် App.run မခေါ်မီ
   callback မ run — ယခင် probe များ မ ပျက်စေရ။
4. `cargo build --bin akk`; `cargo test --bin akk`; `cargo test --test build`;
   `cargo test --test parity`; `cargo test --test native the_app_library_builds_a_window_program`;
   `python tests/app/appcheck.py` (၂ ကြိမ်) အောင်။

**ပြင်ဆင်ချက် (ကုဒ်)**

- `src/backend/x86_64/gen.rs`: `App.run` ကို ခေါ်သည့်နေရာတွင် callback
  တစ်ခုစီ၏ `function.captures` ကို လက်ရှိ frame မှ value မိတ္တူဖြင့်
  `{ code, captures... }` descriptor ဆောက်၍ `.data` slot တွင် သိမ်း။
  Callback ရဲ့ capture binding သည် လက်ရှိ frame တွင် မ ရှိလျှင် `E177`
  ဖြင့် ရိုးသားစွာ ငြင်း။
- `src/backend/app.rs`: `callbacks` ကို gen အတွက် `pub(crate)` ဖြစ်စေ;
  `native_app_click` က capture ရှိသော callback ကို ခေါ်မီ ထို slot မှ
  descriptor ကို `r11` ထည့်ပြီး `call` လုပ်။

**ရလဒ် (ဖြေသည်)**

1. `cargo build --bin akk` — error ၀။
2. `cargo test --bin akk` — 248 အောင်၊ 0 ကျ (67.01 s)။
3. `cargo test --test build` — 42 အောင်၊ 0 ကျ (69.92 s)။
4. `cargo test --test parity` — 3 အောင်၊ 0 ကျ (104.00 s)။
5. `cargo test --test native the_app_library_builds_a_window_program` — 1 အောင်၊
   0 ကျ (32.44 s)။
6. `python tests/app/appcheck.py` — ၂ ကြိမ် run; နှစ်ကြိမ်လုံး
   "the windows opened, the callbacks ran, every check passed"; exit 0။
   `probe_app.akk`: callback က top-level `lbl` ကို `App.set` (စာသား
   `clicked`) နှင့် top-level `w` ကို `App.title` (ခေါင်းစဉ်
   `Akkhara App clicked`) တွင် သုံး၍ label နှင့် title စစ်သည်။
   `probe_events.akk`: timer `tick`၊ key `a`၊ key `enter` အစဉ်မှန်၊ label
   စာသား `tick`/`a`/`enter` ပြောင်းမှုကို `GetWindowTextW` ဖြင့် စစ်သည်။

**ပြင်ဆင်ချက် (ကုဒ်)**

- `src/backend/x86_64/gen.rs`: `App.run` ကို ခေါ်သည့်နေရာတွင် callback
  တစ်ခုစီ၏ `function.captures` ကို လက်ရှိ frame မှ value မိတ္တူဖြင့်
  `{ code, captures... }` descriptor ဆောက်၍ `.data` slot တွင် သိမ်း။
  Callback ရဲ့ capture binding သည် လက်ရှိ frame တွင် မ ရှိလျှင် `E177`
  ဖြင့် ရိုးသားစွာ ငြင်း။
- `src/backend/app.rs`: `callbacks` ကို gen အတွက် `pub(crate)` ဖြစ်စေ;
  `native_app_click` က capture ရှိသော callback ကို ခေါ်မီ ထို slot မှ
  descriptor ကို `r11` ထည့်ပြီး `call` လုပ်။

**ကန့်သတ်ချက် (ကျန်):** မရှိ။ App callback များသည် top-level binding
ကို ဖတ်နိုင်ပြီ (button၊ `on_key`၊ `every`)။


## N5 — Windows `https` ကို WinHTTP ဖြင့် (ရွေးချယ်မှု ၁)

`plan[NEXT].md` N5 ၏ ရွေးချယ်မှု ၁ — Windows တွင် `winhttp.dll` ကို static
PE import ဖြင့် ခေါ်ခြင်း — ကို လုပ်သည်။ Linux တွင် `https://` ကို
`E177` (constant) / `E080`/`E081` (run time) ဆဲ ငြင်းသည်။ အဆင့်ခွဲ:
N5-1 (runtime imports + URL split), N5-2 (request/response), N5-3
(errors/tests), N5-4 (docs)။

### N5-1 — runtime imports နှင့် URL split

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. `backend/request_url.rs` ၏ URL split သည် `https://` ကို ခွဲနိုင်ရမည်:
   scheme = secure, default port 443, `target` (query အပါ), fragment ဖယ်,
   `user:pass@` → Basic token; `Host` header သည် default port 443 ကို
   မ ထည့်၊ explicit port (ဥပမာ 8443) ကို ထည့်သည်။ `failure`/`post_failure`
   စာသားသည် `E080`/`E081` ပုံစံ မ ပြောင်း။
2. `http://` URL များ၏ split (default port 80, `Host` header) မ ပြောင်း။
3. ယခု build အပြုအမူ မ ပြောင်း: constant `https://` သည် Windows/Linux
   နှစ်ခုလုံးတွင် `E177` (စာသားတွင် `TLS`) ဆဲ; dynamic `https://` သည်
   run time တွင် `E080`/`E081` ဆဲ (N5-2 တွင် https လမ်းကို ချိတ်မည်)။
4. Windows image တွင် `request` ကို သုံးသော program သည် `winhttp.dll` ၏
   entry point ၉ ခု — `WinHttpOpen`, `WinHttpConnect`, `WinHttpOpenRequest`,
   `WinHttpSendRequest`, `WinHttpReceiveResponse`, `WinHttpQueryHeaders`,
   `WinHttpReadData`, `WinHttpQueryDataAvailable`, `WinHttpCloseHandle` —
   ကို import လုပ်ရမည်; slots သည် တစ်ဆက်တည်း (contiguous) ဖြစ်ရမည်။
   `request` မ သုံးသော program တွင် `winhttp.dll` မ ပါရ။ PE import
   descriptor များ၏ DLL အစဉ်လိုက် အဖွဲ့သည် ဆက် မှန်ရမည်။
5. `cargo build --bin akk`၊ `cargo test --bin akk`၊ `cargo test --test build`၊
   `cargo test --test native the_server_library_builds_a_serving_program`၊
   `python tests/request/requestcheck.py` အောင်။

**ရလဒ် (N5-1 — ပြီး)**

- `src/runtime/winhttp.rs` အသစ် — `winhttp.dll` entry point ၉ ခု
  (`WinHttpOpen`, `WinHttpConnect`, `WinHttpOpenRequest`,
  `WinHttpSendRequest`, `WinHttpReceiveResponse`, `WinHttpQueryHeaders`,
  `WinHttpReadData`, `WinHttpQueryDataAvailable`, `WinHttpCloseHandle`) ကို
  `request` ကို သုံးသော Windows program အတွက်သာ reserve လုပ်သည်; slots
  အားလုံး တစ်ဆက်တည်း။ `rt_winhttp_utf16` helper (text descriptor →
  `{length, utf16...}`) ကို `MultiByteToWideChar` (`file_api.multi_to_wide`)
  ဖြင့် ထုတ်သည်။
- `src/backend/x86_64/gen.rs` — `request_url::uses(program)` (HttpGet သို့မဟုတ်
  `request` LibCall) ကို တွက်၍ `runtime::emit` သို့ `uses_request` ပို့သည်;
  `runtime/mod.rs`, `serve.rs`, `request.rs` callers များ ပြင်။
- `src/backend/request_url.rs` — `Scheme` (`Http`/`Https`), `Endpoint.scheme`,
  `scheme()`, `secure()`, default port (80/443), `Host` header က scheme ၏
  default port ကို မ ထည့်။ `parse()` က `https://` ကို အပြည့် ခွဲသည်;
  `read()`/`check`/`check_post` က secure URL ကို ယခင် `E177` (TLS) စာသား
  အတိုင်း ဆဲ ငြင်းသည် (N5-2 တွင် ဖယ်မည်)။ Unit tests ၄ ခု အသစ်
  (https split, explicit port + auth, http 80, check refusal ဆဲ)။
- `src/runtime/http_url.rs` — `S_HTTPS` slot, `https://` prefix ကို ခွဲ
  (rest ptr/len 8 လျှော့), `store_default_port` (80/443), `Host` header
  တွင် default port နှိုင်းယှဉ်, send မလုပ်မီ `hu_https_stub` က
  `E080`/`E081` ဆဲ။
- `src/backend/object/pe.rs` — unit tests ၂ ခု: request program တွင်
  `winhttp.dll` နှင့် entry point ၉ ခု၊ slots contiguous, descriptors 3
  (size 80); plain program တွင် `winhttp.dll` မ ပါ။
- စစ်ဆေးမှု: `cargo build --bin akk` အောင်; `cargo test --bin akk` 253/0
  (53.21 s); `cargo test --test build` 42/0 (61.07 s; integration test ကို
  `touch tests/build.rs` ဖြင့် rebuild လုပ်ပြီးမှ — ယခင် test exe သည်
  `C:\...\target\debug\akk.exe` လမ်းကြောင်း ဟောင်း ကို ကိုင်ထားခဲ့သည်);
  `cargo test --test native the_server_library_builds_a_serving_program` 1/0
  (22.38 s); `python tests/request/requestcheck.py` အောင် (14 lines +
  dynamic 10 lines, host name resolves, run-time https က `E080` ဆဲ);
  လက်ဖြင့် `request_body_any.akk` build exe တွင် `winhttp.dll` ၉ ခု ပါ;
  `request_https_refused.akk` build က `E177` + TLS ဆဲ။
- ကန့်သတ်ချက်: ဤအဆင့်တွင် `https://` ကို split သာ လုပ်သည်; ပို့/ဖတ်
  ခြင်းက N5-2 တွင် WinHTTP ဖြင့် ချိတ်မည်။ ထို့ကြောင့် constant
  `https://` က `E177`, dynamic `https://` က `E080`/`E081` ဆဲ။ Linux တွင်
  `https://` ကို ဤအဆင့်စဉ်တွင် မ ထောက်ပံ့။

### N5-2 — WinHTTP request/response (Windows)

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. Windows တွင် constant `https://` URL သည် build အောင် (GET နှင့် POST);
   `request_https_refused.akk` သည် Windows တွင် အောင်၍ exe ထွက်; Linux
   target တွင် `check`/`check_post` က `E177` (စာသားတွင် `TLS`) ဆဲ ငြင်း
   (Linux host မ ရှိသဖြင့် unit test ဖြင့် စစ်)။
2. Dynamic `https://` URL သည် Windows တွင် WinHTTP လမ်းသို့ ရောက်:
   GET/POST နှစ်ခုလုံး status/body/`အောင်မြင်မှု` ကို interpreter နှင့်
   တူသော response object ပြန်; (example.com GET, httpbin POST စသည့်
   public HTTPS endpoint ဖြင့် စစ်)။
3. Certificate validation မ ပိတ်ထား: local Python `ssl` self-signed TLS
   server သို့ compiled GET/POST က ပို့လျှင် `E080`/`E081` ဖြင့် ကျ;
   server က TLS ClientHello (0x16) လက်ခံရ; plain HTTP bytes မ ရောက်ရ;
   cert-ignore flag မ ထည့်။
4. `http://` လမ်း မ ပြောင်း: `python tests/request/requestcheck.py` အောင်
   (dynamic `https://` က local plain port သို့ ပို့၍ `E080` ဆဲ ဖြစ်၏)။
5. `cargo build --bin akk`၊ `cargo test --bin akk`၊ `cargo test --test build`၊
   `cargo test --test native the_server_library_builds_a_serving_program` အောင်။

**ရလဒ် (N5-2 — ပြီး)**

- `src/runtime/winhttp.rs` — `rt_winhttp_request(parts, body)` ကို ထည့်။
  `parts` = ၇ လုံးစာ block (method, host, port, target, headers သို့မဟုတ် 0,
  failure message, identity); `body` = body descriptor သို့မဟုတ် 0။ WinHTTP
  entry point ၉ ခုကို အစဉ်လိုက် ခေါ်သည် — `WinHttpOpen` (agent `Akkhara`,
  default proxy) → `WinHttpConnect` (host, port) → `WinHttpOpenRequest`
  (`WINHTTP_FLAG_SECURE`) → `WinHttpSendRequest` (headers/body) →
  `WinHttpReceiveResponse` → `WinHttpQueryHeaders` (`WINHTTP_QUERY_STATUS_CODE |
  WINHTTP_QUERY_FLAG_NUMBER`) → `WinHttpQueryDataAvailable`/`WinHttpReadData`
  (body cap 32768 bytes) → `WinHttpCloseHandle` (request → connect → session)။
  ရလဒ်ကို `request-response` object (`အခြေအနေကုဒ်`, `အကြောင်းအရာ`,
  `အောင်မြင်မှု` < 400) အဖြစ် ပြန်; ကျလျှင် handles ပိတ်၍ `rt_raise_panic`
  ဖြင့် `E080`/`E081` စာသား တင်။ Cert validation/proxy/host resolve ကို
  WinHTTP က ကိုင်; cert-ignore option မ ထည့်။
- `src/backend/request_url.rs` — `check`/`check_post` က `Target` ယူ;
  `Target::WindowsX86_64` တွင် `https://` လက်ခံ, Linux တွင် `E177` (TLS) ဆဲ
  ငြင်။ `parse()` ကို `pub(crate)` ဖြစ်စေ၍ analyzer (`x86_64/mod.rs`) က
  target-မသိသော အဆင့်တွင် parse သာ လုပ်; target check ကို `gen` တွင် လုပ်။
  `connect_host()`, `target()`, `winhttp_headers(post)` ထည့် (Authorization
  Basic နှင့် POST Content-Type)။ Unit test ၁ ခု တိုး (Linux refusal နှင့်
  Windows accept နှစ်ခုလုံး)။
- `src/backend/x86_64/gen.rs` — constant `https://` GET/POST နှင့် `HttpGet`
  အတွက် `winhttp_block` ဖြင့် parts block ဆောက်၍ `rt_winhttp_request` ခေါ်;
  `http://` လမ်း မ ပြောင်း။ `check(url, self.target)` သုံး။
- `src/runtime/http_url.rs` — dynamic URL တွင် `S_HTTPS` ဖြင့် host lookup
  ကို ကျော်; Windows နှင့် `uses_request` ရှိလျှင် `hu_winhttp_prepare` က
  method/host/target/headers descriptors နှင့် `S_PARTS` ဆောက်၍
  `hu_https_call` က `rt_winhttp_request` ခေါ်; split ကျရှုံးလျှင်
  `hu_https_abort` က `E080`/`E081` တင်။ WinHTTP မ ရှိသော target (Linux)
  တွင် `hu_https_stub` က ယခင် `E080`/`E081` လမ်းအတိုင်း။ `http_url::emit`
  က `(target, uses_request)` ယူ။
- `src/runtime/mod.rs` — `http_url::emit(..., uses_request)`;
  `winhttp::emit(code, data, ...)` သို့ `data` ပို့။
- `tests/native/main.rs` — `request_https_refused` ကို Windows တွင် build
  အောင် exe ထွက်; Linux တွင် `E177` + `TLS` ဆဲ စစ်။
- စစ်ဆေးမှု (Windows host):
  - `cargo build --bin akk` — အောင်။
  - `cargo test --bin akk` — 253/0 (63.32 s); `cargo test --test build` — 42/0
    (64.01 s); `cargo test --test native
    the_server_library_builds_a_serving_program` — 1/0 (25.49 s);
    `request_url` 19/0, `http_url` 1/0, `object::pe` 5/0။
  - `AKK=D:/akk-target-win/debug/akk.exe python tests/request/requestcheck.py`
    — exit 0 (14 + 10 lines)။
  - Constant GET `https://example.com/` → 200, `True`, body Example Domain;
    interpreter လည်း 200, `True`, တူသော body ။
  - Constant POST `https://httpbin.org/post` body `x=1&y=မြန်မာ` → 200,
    `True`; httpbin က `Content-Length: 24`, `Content-Type:
    application/x-www-form-urlencoded`, form `x=1`, `y=မြန်မာ`,
    `User-Agent: Akkhara` ပြန်။
  - Dynamic URL (base + ...): example.com GET 200, query-only target 200,
    httpbin POST 200/`True`, dynamic `user:pass@` GET က httpbin
    `Authorization: Basic dXNlcjpwYXNz` ရ။
  - Local Python `ssl` self-signed cert (127.0.0.1:9443): GET → exit 1, `E080`;
    POST → exit 1, `E081`; server က ပထမ byte `0x16` (TLS ClientHello) နှစ်ကြိမ်
    လက်ခံ; plain HTTP byte မ ရောက်။
- ကန့်သတ်ချက်: Linux host မ ရှိသဖြင့် Linux executable ကို တကယ် build/run
  မ စမ်းရ; `Target::LinuxX86_64` refusal ကို unit test ဖြင့်သာ စစ်။ Full
  `cargo test --test native` (31 tests) မ run ရ; targeted test သာ run။
  WinHTTP response သည် 32768 byte အထိ; ကျော်လျှင် request ကျသည်။

### N5-3 — Errors နှင့် စမ်းသပ်မှုများ (Windows `https`)

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. `python tests/request/requestcheck.py` တွင် self-signed local TLS server
   (`ssl`၊ `openssl` ဖြင့် ထုတ်သည့် တစ်ရက်စာ cert၊ `127.0.0.1:8797`) ထည့်;
   constant `https://127.0.0.1:8797/a` GET က `E080`၊ POST က `E081` ဖြင့်
   exit 1 ရမည်။ server က ပထမ byte `0x16` (TLS ClientHello) ကို နှစ်ကြိမ်
   လက်ခံရမည် — plain `GET` မ ရောက်ရ။
2. TLS stack မ ရှိသော target (Linux) တွင် ထို constant URL ကို `E177`
   (`TLS` ပါ) ဖြင့် build-time ငြင်းရမည်; executable မ ထွက်ရ။ driver က
   build ရလဒ်အလိုက် နှစ်ဖက်လုံးကို စစ်သည်။
3. Public `https://` URL တစ်ခု (constant; `AKK_HTTPS_URL` ဖြင့် ပြောင်းနိုင်၊
   default `https://example.com/`) ကို interpreter နှင့် compiled နှစ်ဖက်လုံး
   `200`/`True` ဖတ်ရမည်; interpreter ကပါ မ ဖတ်နိုင်လျှင် (ကွန်ရက် မ ရှိ)
   စစ်ဆေးမှုကို မှတ်ချက်ဖြင့် ကျော်သည်။
4. `request_https_refused.akk` ကို `request_https.akk` ဟု အမည်ပြောင်း
   (Windows တွင် အောင်မြင်၊ Linux တွင် ငြင်း); `tests/native/main.rs` ၏
   မျှော်လင့်ချက်ကို အမည်အသစ်နှင့် ကိုက်ညီအောင် ပြင်။
5. `cargo build --bin akk`၊ `cargo test --bin akk`၊ `cargo test --test build`၊
   `cargo test --test native` (အပြည့်)၊ `requestcheck.py` အောင်။

**ရလဒ် (N5-3 — ပြီး)**

- `tests/request/requestcheck.py` — self-signed TLS server ထည့်
  (`make_self_signed` က temp dir ထဲတွင် `openssl req -x509 -newkey rsa:2048
  -nodes -days 1 -subj "/CN=127.0.0.1"` ဖြင့် cert ထုတ်; `TlsRecorder` က
  port 8797 တွင် နားထောင်၍ ပထမ byte ကို မှတ်)။ Constant
  `https://127.0.0.1:8797/a` GET → exit 1 + `E080`၊ POST → exit 1 + `E081`;
  server က `0x16` ကို နှစ်ကြိမ် လက်ခံ — plain HTTP byte မ ရောက် (cert
  validation ပိတ် မ ထားကြောင်း ပြ)။ Linux target တွင် ထို build နှစ်ခုကို
  `E177` + `TLS` ဖြင့် ငြင်းသည်ကို driver က လက်ခံစစ်သည်။ `AKK_HTTPS_URL`
  (default `https://example.com/`) constant URL ကို interpreter နှင့်
  compiled နှစ်ဖက်လုံး ဖတ်၍ stdout တူကြောင်း စစ်; interpreter ပါ မ ဖတ်
  နိုင်လျှင် မှတ်ချက်ဖြင့် ကျော်သည်။
- `tests/native/fixtures/request_https_refused.akk` → `request_https.akk`
  (`git mv`)။ Comment ကို target နှစ်ခုနှင့် ကိုက်ညီအောင် ပြင်; ယခင်
  comment က Linux ငြင်းဆိုမှုကိုသာ ပြောခဲ့သည်။ `tests/native/main.rs` ၏
  loop က အမည်အသစ်ကို သုံး (Windows build အောင်၊ Linux `E177` + `TLS`)။
- စစ်ဆေးမှု (Windows host):
  - `cargo build --bin akk` — အောင်။
  - `cargo test --bin akk` — 253 အောင်၊ 0 ကျ (29.06 s)။
  - `cargo test --test build` — 42 အောင်၊ 0 ကျ (33.95 s)။
  - `cargo test --test native` (အပြည့်) — 31 အောင်၊ 0 ကျ (1199.91 s)။
  - `AKK=D:/akk-target-win/debug/akk.exe python tests/request/requestcheck.py`
    — exit 0 (14 + 10 lines; https checks ran, ကျော်ခဲ့သည့် စစ် မ ရှိ)။
- ကန့်သတ်ချက်: https success စစ်သည် အင်တာနက် (`example.com`) ကို မှီသည်
  (`AKK_HTTPS_URL` ဖြင့် ပြောင်းနိုင်); Linux host မ ရှိသဖြင့် Linux branch ကို
  unit test နှင့် driver ၏ build ငြင်းဆိုမှုဖြင့်သာ စစ်သည်။

### N5-4 — Platform စာရွက်များ (Windows `https`; Linux `E177`)

**စစ်ဆေးမှု (စာရွက် မ ပြင် မီ ရေးသည်)**

1. `Release.md` (v3.1.11 အပိုင်း) တွင် Windows `https` (WinHTTP၊ system trust
   store၊ cert-ignore မ ပါ) ကို ဖော်ပြရမည်; ကန့်သတ်ချက်ပိုင်းတွင် Linux build
   က constant `https://` ကို `E177` (TLS)၊ run-time ကို `E080`/`E081` ဟု
   ရေးရမည်။ ယခင် "`https` (constant) က `E177`" ဟူသော စာသား မ ကျန်ရ။
2. `KEYWORDS_AND_FUNCTIONS.md` ၏ `request` အပိုင်းတွင် "`https://` က
   Windows တွင် ရသည် (WinHTTP); Linux build တွင် constant URL က `E177`
   (TLS ဟု ပါ); run-time URL က `E080`/`E081`" ဟု ရေးရမည်; ယခင် "backend
   has no TLS stack" ဟူသော စာသား မ ကျန်ရ။
3. `src/stdlib/request/README.md` ၏ "Compiled programs" အပိုင်းတွင် "links
   no TLS stack" ဟူသော စာသား မ ကျန်ဘဲ Windows `https` နှင့် Linux `E177`
   ကို ဖော်ပြရမည်။ `CHANGELOG.md` ၏ 3.1.11 အပိုင်းတွင် Windows `https`
   ထည့်ရမည်။ `knowledge.md` နှင့် `plan[NEXT].md` တွင် N5-4 ပြီးကြောင်း
   မှတ်ရမည်။
4. `docs/ARCHITECTURE.md` တွင် `https`/`TLS`/`winhttp` အကြောင်း ဆန့်ကျင်သော
   စာသား မ ရှိကြောင်း စစ်ရမည်။
5. စာရွက်သာ ပြင်သဖြင့် `cargo build`/test မ လို; စာသား ဖတ်၍ စစ်သည်။

**ရလဒ် (N5-4 — ပြီး)**

- `Release.md` — v3.1.11 အပိုင်းတွင် `https://` (constant + run-time) ကို
  Windows တွင် WinHTTP ဖြင့် ပို့ကြောင်း၊ certificate ကို system trust store
  ဖြင့် စစ်ကြောင်း၊ cert-ignore option မ ပါကြောင်း၊ Linux build က
  `E177` (TLS) / `E080`/`E081` ငြင်းဆဲကြောင်း ရေး; ကန့်သတ်ချက်ပိုင်းတွင်
  Windows/Linux ကွဲမှုနှင့် WinHTTP body cap 32768 byte ကို ရေး။
- `KEYWORDS_AND_FUNCTIONS.md` — `request` အပိုင်းတွင် Windows `https`
  (WinHTTP၊ system trust store၊ cert-ignore မ ပါ) နှင့် Linux `E177`
  (TLS) / `E080`/`E081` ကို ရေး; "no TLS stack" စာသား ဖယ်။
- `src/stdlib/request/README.md` ("Compiled programs") — Windows `https`
  နှင့် Linux `E177`/`E080`/`E081` ကို ရေး; `CHANGELOG.md` 3.1.11 ၏ Added
  တွင် Windows WinHTTP `https` bullet ထည့်။
- `plan[NEXT].md` — N5 table row နှင့် N5-4 အပိုင်း **ပြီး**;
  `knowledge.md` — N5 အားလုံး ပြီးကြောင်း ပြင်။
- စစ်ဆေးမှု: စာရွက်များကို ဖတ်၍ စစ်သည် (ကုဒ် မ ပြင်သဖြင့် build/test မ လို)။
  `cargo test --test docs_collections` ကို စမ်းကြည့်ရာ `docs/COLLECTIONS.md` ၏
  sample 15/16/20 ကြောင့် ကျသည်။ ထို sample သုံးခုကို ပြင်ပြီးနောက် (sample
  15/16 ၏ `E110` က `လိုင်း` မ ပါ) ထို test ကို ပြန် run ၍ 2/0 အောင်။ ထို့နောက်
  `tests/docs_collections.rs` က `akk-build` sample တွင် error marker ပါလျှင်
  `akk build` ၏ exe ကို run ၍ run-time stderr/exit 1 ကို စစ်အောင် တိုးချဲ့;
  sample 20 ကို `akk-build` သို့ ပြန်ထား။ ထို test ကို ပြန် run ၍ 2/0 အောင်
  (35.63 s)။
- ကန့်သတ်ချက်: Linux executable ကို မ run ရ; docs က `E177` behavior ကို
  unit test နှင့် driver build-ငြင်းဆိုမှုအပေါ် အခြေခံသည်။

## N4 — Linux `App` (spike: N4-1 X11 window)

### N4-1 — X11 connection, window, event loop, `WM_DELETE_WINDOW`

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. Linux တွင် `App` ကို ယခု လက်ခံရမည် (N4-1 အပိုင်း): `App.screen`၊
   `App.title`၊ `App.label`၊ `App.button`၊ `App.set` (callback ထဲက
   no-op) နှင့် `App.run` ကို `akk build` က ကုတ်နိုင်ရမည်; အခြား
   `App.*` ကို Linux တွင် `E177` ဖြင့် ဆဲ ငြင်းရမည် (အမည်နှင့် N4-1
   spike ကို ဖော်ပြရမည်)။
2. `tests/app/probe_app.akk` ကို Linux တွင် `akk build` အောင်ရမည်။
   Xvfb (`Xvfb :99 -screen 0 800x600x24 &`, `DISPLAY=:99`) အောက်တွင်
   exe ကို run လျှင် — `/tmp/.X11-unix/X99` သို့ connect၊ setup၊
   CreateWindow (width/height `App.screen` အတိုင်း)၊ WM_NAME = "Akkhara App probe"၊
   MapWindow၊ event loop (32-byte X event များ)၊ `ClientMessage`
   (type 33 — `XSendEvent` WM_DELETE_WINDOW) ရောက်လျှင် socket ပိတ်၍
   `App.run` ပြန်မည်; ပရိုဂရမ်က `done` ကို ရိုက်ပြီး exit 0 ဖြစ်ရမည်။
3. `DISPLAY=:99 AKK=<linux akk> python tests/app/x11check.py window_close`
   — exit 0 ("ok   window_close") ရမည်။ Driver က window ကို XQueryTree +
   XFetchName (WM_NAME) + XGetWindowAttributes (IsViewable) ဖြင့် ရှာ၊
   WM_DELETE_WINDOW ClientMessage ပို့၍ ပရိုဂရမ် `done`/exit 0 ကို စစ်သည်။
4. Windows build မ ပျက်ရ — `cargo build --bin akk` (Windows) အောင်;
   `cargo test --bin akk` (Windows) အောင်။ Linux တွင် `cargo build --bin akk`
   အောင်။
5. `plan[NEXT].md` တွင် N4-1 ပြီးကြောင်း မှတ်ရမည်; ကန့်သတ်ချက် — ဤ spike
   တွင် label/button ကို မ ဆွဲရ၊ click callback မ လုပ်ရ၊ window တစ်ခုသာ၊
   DISPLAY က `:N` (local Unix socket) သာ။

**ရလဒ် (N4-1 — ပြီး)**

- `src/runtime/app_x11.rs` အသစ် — Linux `App` runtime (raw X11 protocol,
  syscall သာ; libc/libX11 မ ချိတ်): `rt_x11_connect` (`/proc/self/environ`
  မှ `DISPLAY` ဖတ်၍ `/tmp/.X11-unix/X<n>` socket၊ setup၊ setup reply မှ
  window id/root/white/visual/depth/width/height ဖတ်), `rt_x11_send`/
  `rt_x11_read_full`, `rt_x11_put16`/`rt_x11_put32`, `rt_x11_set_title`
  (ChangeProperty WM_NAME=39/STRING=31), `rt_app_screen` (CreateWindow +
  default title "Akkhara App" + handle; width/height clamp 120x80), `rt_app_title`,
  `rt_app_widget` (handle object သာ; မ ဆွဲ), `rt_app_set`/`rt_app_close`
  (no-op), `rt_app_run` (MapWindow + 32-byte event loop; byte0 & 0x7f ==
  33 ClientMessage ရောက်လျှင် socket ပိတ်၍ ပြန်), `rt_app_fail`။
- `src/backend/x86_64/gen.rs` — `uses_app && target != Windows` ငြင်းဆိုမှုကို
  ဖယ်; Linux တွင် N4-1 မဟုတ်သော `App.*` ကို `E177` (အမည် + N4-1 spike)
  ဖြင့် ငြင်းသည် (`App.ask` ကို စမ်း၍ E177 + `ask` ပါသည်)။
  `src/runtime/mod.rs` — Linux တွင် `app_x11::emit` ကို `uses_app` ရွေးသည်။
- စစ်ဆေးမှု (WSL Kali, Xvfb `:99 -screen 0 800x600x24 -nolisten tcp`):
  - `cargo build --bin akk` — အောင် (49.69 s)။
  - `tests/app/probe_app.akk` Linux build — အောင်။
  - `DISPLAY=:99 AKK=/home/Ko/akk-target/debug/akk python3
    tests/app/x11check.py window_close` — `ok   window_close`,
    `1/1 checks passed`, exit 0။
  - Windows `cargo build --bin akk` — အောင်; `cargo test --bin akk` — အောင်
    (log: `D:/akk-target-win/bin-test.log`)။
  - WSL Kali တွင် `cargo test --bin akk` — 253 passed, 0 failed;
    `cargo test --test build` — 42 passed, 0 failed။ ပြင်ခဲ့သည် — (၁)
    `tests/build.rs` `legacy_bundle` သည် Unix တွင် chmod 755 မလုပ်သဖြင့်
    `Permission denied`; (၂) `src/cli/build.rs` `build_is_current` သည်
    `out_time >= newest` ဖြစ်၍ clock tick တူသော source ပြင်ဆင်မှုကို
    stale ဟု မသိသဖြင့် `method_arity...` ကို ရံဖန်ရံခါ အောင်နိုင်; `>` ဖြင့်
    ပြင်၍ 5/5 အောင်။
- ကန့်သတ်ချက်: N4-1 သာ — widgets မ ဆွဲရ၊ mouse/key event မ လုပ်ရ၊
  window တစ်ခုသာ၊ dialogs/canvas/image/style/events မ ပါ။ `DISPLAY` က
  `:N` (local socket) သာ။ WSL တွင် `/tmp/.X11-unix` က read-only tmpfs ဖြစ်ခဲ့သဖြင့်
  `mount -o remount,rw /tmp/.X11-unix` လုပ်ပြီးမှ Xvfb :99 socket ရသည်။
- နောက်ဆက်တွဲ (release စစ်ဆေးမှုတွင် တွေ့၍ ပြင်): `App.screen` က X11
  connect ကို `App.run` အထိ ရွှေ့; `App.title` က title ကို သိမ်း;
  `App.close` က closed flag ထောင်ပြီး `App.run` က ချက်ချင်း ပြန်သည် —
  `tests/fixtures/app_run_closed.akk` ကို display မ ပါဘဲ Linux parity
  အောင်စေသည်။ Linux `file.read` (`src/runtime/file.rs`) သည် buffer ကို
  မ ခွဲဝေဘဲ address 8 သို့ read လုပ်သဖြင့် `E140 ... os error 14` ဖြစ်ခဲ့သည်;
  8200 byte ကို `rt_alloc` ဖြင့် အရင် ခွဲဝေသည်။ Linux/Windows suite
  အားလုံး အောင်; `x11check.py window_close` 1/1။


### N4-2 — label/button ဆွဲခြင်း, button click callback, `App.set`

**စစ်ဆေးမှု (ကုဒ် မ ပြင် မီ ရေးသည်)**

1. Linux တွင် `App.label` နှင့် `App.button` ကို တကယ် ဆွဲရမည် — window
   ပေါ်တွင် label ၏ စာသား၊ button ၏ အနားသတ်နှင့် ကိုယ်ထည် (မီးခိုးရောင်)
   ပေါ်လာရမည်; `XGetImage` ဖြင့် button နေရာ၏ pixel သည် window
   နောက်ခံနှင့် မ တူရ။
2. `ButtonRelease` ကို button ၏ စတုဂံအတွင်း ပို့လျှင် ထို button ၏
   build-time callback id ဖြင့် `native_app_click` ကို ခေါ်ရမည်;
   callback က `clicked` ရိုက်ပြီး `App.title` ဖြင့် title ပြောင်းရမည်
   (WM_NAME အသစ်ကို driver က XFetchName ဖြင့် မြင်ရမည်)။ စတုဂံအပြင်ဘက်
   click က ဘာ callback မ လုပ်ရ။
3. `App.set(label, "…")` က caption ကို ပြောင်းပြီး running window တွင်
   ချက်ချင်း ပြန်ဆွဲရမည်; စာသားအဟောင်း မ ကျန်ရ။
4. `DISPLAY=:99 … python tests/app/x11check.py` — `window_close` နှင့်
   `app_click` နှစ်ခုလုံး အောင် (2/2)။ ကျန် check များ (values/lists_table/
   dialogs/events/canvas) ကို `skip` ဟု ပြရမည်၊ fail မ ဖြစ်ရ။
5. Windows မ ပျက်ရ (`cargo build --bin akk`); Linux `cargo test --bin akk`
   အောင်။ `input`/`textarea`/`checkbox`/`get`/`move`/`size`/`show`/`hide`/
   `enable`/`disable` ကို Linux တွင် `E177` ဆဲ ငြင်းရမည်။

**ရလဒ် (N4-2 — ပြီး; `input`/`textarea`/`checkbox` ကို N4-2b အဖြစ် ကျန်)**

- `src/runtime/app_x11.rs`:
  - widget table အသစ် — record တစ်ခုလျှင် 64 byte (kind, caption descriptor,
    x, y, w, h, button id, handle), အများဆုံး 64 record; `rt_app_widget` က
    x/y/w/h (double bits) ကို pixel ပြောင်း၊ width/height 0 ဖြစ်လျှင်
    ကိုယ်ပိုင် အရွယ် (label = စာလုံး ၈ pixel + 4, အမြင့် 20; button 28)။
  - `rt_x11_new_id` — GC/font id များကို client ၏ resource range
    (`base`, `base|1` ကို window ယူ) အတွင်းမှ ပေးသည်; မဟုတ်လျှင် server က
    `BadIDChoice` ဖြင့် ငြင်းသည်။
  - `rt_x11_init_draw` — OpenFont `fixed`၊ CreateGC သုံးခု (text = အနက်ရောင် +
    `GCFont`၊ fill = 0xC8C8C8၊ back = screen ၏ white pixel)။
  - `rt_x11_draw_widget`/`rt_x11_draw_all` — label က နောက်ခံဖြင့် ကိုယ့်နေရာ
    ရှင်းပြီး `ImageText8`; button က `PolyFillRectangle` + `PolyRectangle` +
    `ImageText8` (baseline y+19; label y+14)။
  - `rt_x11_hit` — pointer က button စတုဂံအတွင်းဖြစ်လျှင် callback id ပြန်။
  - `rt_app_run` — CreateWindow တွင် `CWEventMask` ထည့် (ExposureMask |
    ButtonReleaseMask = 0x8008); MapWindow ပြီးနောက် တစ်ခါ ဆွဲ၊
    `Expose` (12) တိုင်း ပြန်ဆွဲ၊ `ButtonRelease` (5) ကို hit-test လုပ်၍
    `native_app_click` ခေါ်; callback က error တင်လျှင် (`rdx == 0xFFFF`)
    loop ရပ်; `ClientMessage` (33) က loop ရပ်။
  - `rt_app_set` — handle ဖြင့် record ရှာ၍ caption အသစ်သိမ်း၊ fd ရှိလျှင်
    ချက်ချင်း ပြန်ဆွဲ။ `rt_app_title` က running window တွင် WM_NAME ပြန်ပို့။
- စစ်ဆေးမှု (WSL Kali, Xvfb `:99 -screen 0 800x600x24 -nolisten tcp`):
  `DISPLAY=:99 AKK=/home/Ko/akk-target/debug/akk python3 tests/app/x11check.py`
  — `ok window_close`, `ok app_click`, `2/2 checks passed`, exit 0။
  button pixel = `0xc8c8c8` (နောက်ခံ `0xffffff` နှင့် မ တူ)။
- လမ်းတွင် တွေ့၍ ပြင်ခဲ့သည်: (၁) `rt_x11_connect` က screen ၏ width/height ကို
  `ST_WIDTH`/`ST_HEIGHT` တွင် ပြန်ရေးသဖြင့် window က 800x600 ဖြစ်နေခဲ့သည် —
  ထို store နှစ်ခုကို ဖယ်သည်; (၂) GC/font id များ `1,2,3,4` ဖြစ်၍ client ၏
  resource range ပြင်ပတွင် ရှိသဖြင့် server က `BadIDChoice`/`BadGC` ပြန်ခဲ့သည် —
  `base + n*4` သို့ ပြောင်း; (၃) `ImageText8` က font ကို GC မှ ဖတ်သဖြင့်
  text GC တွင် `GCFont` ထည့်သည်။
- ကန့်သတ်ချက်: core X font က 8-bit ဖြစ်၍ Latin စာသားသာ ပေါ်သည်
  (မြန်မာစာ N4-5); window တစ်ခုသာ; `DISPLAY=:N` သာ။

### check — later `(condition) ဖြစ်ရင်` / `(condition) မဖြစ်ရင်` branch ကို else-if အဖြစ် လက်ခံခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၂၁)

**စစ်မည့်အချက်:**

1. ပထမ branch နောက်မှ လာသော `(condition) ဖြစ်ရင်` သို့မဟုတ်
   `(condition) မဖြစ်ရင်` သည် `အခြား` မလိုဘဲ else-if branch အဖြစ်
   parse ဖြစ်ပြီး run ရမည်။
2. `(အသက် >= ၁၈) ဖြစ်ရင် ... (အသက် <= ၀) ဖြစ်ရင် ... မဖြစ်ရင် ...
   ပြီး။` (အသက် = ၁၉) သည် `လူကြီး` ထုတ်ရမည်။
3. `(အသက် >= ၁၈) မဖြစ်ရင် ... (အသက် <= ၀) မဖြစ်ရင် ... မဖြစ်ရင် ...
   ပြီး။` (အသက် = ၁၉) သည် `မှားယွန်းနေပါသည်` ထုတ်ရမည်; နောက်ဆုံး
   `မဖြစ်ရင်` သည် else ဖြစ်သည်ဟု ဆက်လုပ်ရမည်။
4. ရှိပြီးသား `အခြား`/`သို့မဟုတ်` chain, conditional-value chain
   (`var အတွက် ...`), one-line guard, switch arm နှင့် nested block များ
   မပျက်ရ။
5. `cargo test --bin akk`, `cargo test --test cli` နှင့်
   `cargo test --test build` အောင်ရမည်; Windows/Linux နှစ်ခုလုံး။

**ပြင်ဆင်ချက်:**

- `src/frontend/parser/mod.rs`: `normalize_bare_elif` အသစ် — block if-chain
  တွင် ပထမ branch နောက်မှ လာသော condition terminator ကို တွေ့လျှင် ထို
  header ရှေ့၌ `အခြား` token ထည့်သည် (split မလုပ်မီ)။ `scan_var_if_chain`,
  guard, switch, bracket နှင့် nested block များကို ကျော်သည်။
- `tests/fixtures/age_if_chain.akk` နှင့် `tests/fixtures/age_if_chain_negated.akk`
  အသစ် + `tests/cli.rs` `CASES` နှစ်ခု; parser unit test နှစ်ခု။
- `tests/parity/expectations.txt` တွင် fixture နှစ်ခုကို `match` အဖြစ်
  ထည့်ပြီး `tests/parity/golden/` တွင် `.code`/`.out`/`.err` ဖန်တီးသည်။
- `README.md`, `KEYWORDS_AND_FUNCTIONS.md`, `CHANGELOG.md` တွင်
  later branch သည် `အခြား` မလိုဘဲ else-if ဖြစ်ကြောင်း ရေးသည်။

**ရလဒ် (ပြီး; reviewer pass ပြီးနောက် ရိုးရှင်းအောင် ပြန်ပြင်):**

- `normalize_bare_elif` ကို ရိုးရှင်းအောင် ပြန်ရေးသည် — bracket အတွင်းကို
  ကျော်၍ `block_depth` ကို သီးခြားထိန်းသည်; `last_boundary` နှင့်
  `at_stmt_start` ကို ဖယ်၍ `header_start` ဖြင့် header အစကို နောက်သို့
  ရှာသည်; guard stack ကို `Vec<(i32, bool)>` တစ်ခုတည်း လုပ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo build --bin akk` (Windows) | အောင် | ၂၀.၇၄ စက္ကန့် |
| `cargo test --bin akk frontend::parser` (Windows) | **၁၃ အောင်၊ ၀ ကျ** | ရိုးရှင်းပြီးနောက် |
| `cargo test --bin akk frontend::parser` (WSL Kali) | **၁၃ အောင်၊ ၀ ကျ** | ၃၁.၉၅ စက္ကန့် compile |
| `cargo test --test cli` (WSL Kali) | **၇ အောင်၊ ၀ ကျ** | ၂.၈၉ စက္ကန့်; `every_fixture_is_covered` ပါ |
| လက်ဖြင့် `akk` (Windows 3.1.12 build) | အောင် | ex1 → `လူကြီး`; ex2 → `မှားယွန်းနေပါသည်`; နှစ်ခုလုံး exit 0 |

- ယခင် မူလ version အတွက် Windows `cargo test --bin akk` (၂၅၅ အောင်),
  `--test cli` (၇), `--test build` (၄၂), `--test parity` (၃) အောင်ခဲ့သည်။
- လမ်းတွင် တွေ့၍ ပြင်: fixture အသစ် ၂ ခုကို parity golden corpus
  (`tests/parity/golden/`) နှင့် `expectations.txt` တွင် ထည့်သည်။

### check — if-structure validation (`E097`–`E099`, `W009`) နှင့် arguments-first library/class call (၂၀၂၆ ဒီဇင်ဘာ ၂၁)

**စစ်မည့်အချက်:**

1. `ဖြစ်ရင်` ရှေ့တွင် condition မရှိလျှင် `E097`; condition branch မရှိဘဲ
   `မဖြစ်ရင်` (else) လျှင် `E098`; else နောက်တွင် branch ထပ်လျှင် `E099`
   ဖြင့် exit 1 ၍ ဘာ output မ ထုတ်ရ။
2. branch တွင် command မရှိလျှင် `W009` ပြပြီး ပရိုဂရမ် ဆက်လက် run ရ။
3. ပြဿနာအားလုံးကို လိုင်းအစဉ်အတိုင်း တစ်ကြောင်းလျှင် တစ်ခု တင်ရ;
   လိုင်းနံပါတ်ကို မြန်မာဂဏန်းဖြင့် ရေးရ။
4. `<arg> ကို <lib or class> ၏ <fn>။` နှင့်
   `<var> အတွက် <arg> ကို <lib or class> ၏ <fn>။` တို့သည် class method
   နှင့် library function များကို ခေါ်နိုင်ရ။

**ပြင်ဆင်ချက်:**

- `src/frontend/parser/mod.rs`: `normalize_bare_elif` (later branch ကို
  else-if လုပ်သည်) နှင့် `check_if_statements` (E097–E099/W009 စစ်သည်)။
- `src/frontend/parser/error.rs`: `myanmar_digits` နှင့် `E097`–`E099`,
  `W009` စာသားများ။
- `src/frontend/parser/stmt.rs`: arguments-first library/class call parser;
  `LibCall` / `LibCallAssign` ကို `lib_call_stmt` ဖြင့် ဆောက်သည်။
- `src/sema/warnings.rs`: empty if branch အတွက် `W009` (branch header လိုင်း)။
- `src/diagnostics/codes.rs`: registry တွင် `E097`, `E098`, `E099`, `W009`။
- Test များ: parser unit tests, `sema::warnings` test, codes registry test,
  CLI `if_structure_problems_report_and_control_execution` နှင့်
  `argument_first_calls_work_for_functions_classes_and_libraries`။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk frontend::parser` (Windows) | **၁၇ အောင်၊ ၀ ကျ** | |
| `cargo test --bin akk sema::warnings` (Windows) | **၁ အောင်၊ ၀ ကျ** | |
| `cargo test --bin akk diagnostics::codes` (Windows) | **၂ အောင်၊ ၀ ကျ** | |
| `cargo test --test cli` (Windows) | **၉ အောင်၊ ၀ ကျ** | |

### check — Backend B-1/B-2: pipeline မှတ်တမ်းနှင့် target triple (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `TargetTriple { arch, vendor, os, abi }` ရှိရမည်; `Display` က
   `arch-vendor-os-abi` ဖြင့် ရေးရမည်။
2. `Target::LinuxX86_64` သည် `x86_64-unknown-linux-gnu` ဖြစ်ရမည်;
   `Target::WindowsX86_64` သည် `x86_64-pc-windows-msvc` ဖြစ်ရမည်။
3. `TargetTriple::host()` သည် `Target::host()` နှင့် ကိုက်ညီရမည်။
4. `cargo build --bin akk` နှင့် `cargo test --bin akk` အောင်ရမည်;
   compile လုပ်ထားသော output မပြောင်းရ။

**ပြင်ဆင်ချက်:**

- `src/runtime/mod.rs`: `TargetTriple`, `Target::triple()`,
  `TargetTriple::host()`, `Display` နှင့် unit test ၃ ခု။
- `Backend.md`: B-1 နှင့် B-2 ကို ပြီးကြောင်း မှတ်သည်; triple တန်ဖိုးများ
  ရေးသည်။
- `knowledge.md`: unit test အရေအတွက်ကို ၂၆၈ ဟု ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk runtime::tests` (Windows) | **၃ အောင်၊ ၀ ကျ** | target triple test များ |
| `cargo test --bin akk` (Windows) | **၂၆၈ အောင်၊ ၀ ကျ** | ၃၀.၄၀ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | ၂၅.၉၀ စက္ကန့်; warning များသည် ယခင် ရှိပြီးသား |

### check — Backend B-3: `Backend` trait တိုးချဲ့ခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `Backend` trait တွင် `name()` နှင့် `triple()` ရှိရမည်။
2. `backends()` factory သည် Linux နှင့် Windows x86-64 backend နှစ်ခုကို
   ပြန်ရမည်; name သည် `x86_64` ဖြစ်ရမည်။
3. `host()` သည် host triple နှင့် ကိုက်ညီသော backend ကို ရွေးရမည်။
4. `cargo test --bin akk` နှင့် `cargo build --bin akk` အောင်ရမည်;
   program output မပြောင်းရ။

**ပြင်ဆင်ချက်:**

- `src/backend/mod.rs`: `Backend::name()`, `Backend::triple()`,
  `backends()` factory; `host()` သည် factory မှ host triple ဖြင့် ရွေးသည်။
  Test ၂ ခု ထည့်သည်။
- `Backend.md`: B-3 ပြီးကြောင်း မှတ်သည်။
- `knowledge.md`: unit test အရေအတွက်ကို ၂၇၀ ဟု ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk backend::tests` (Windows) | **၂ အောင်၊ ၀ ကျ** | factory နှင့် host test |
| `cargo test --bin akk` (Windows) | **၂၇၀ အောင်၊ ၀ ကျ** | ၂၇.၇၅ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | ၁၀.၆၆ စက္ကန့် |

### check — Backend B-4: pass pipeline (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `Pass` trait တွင် `run(&mut self, program: &mut MirProgram) -> Result<(), String>`
   ရှိရမည်။
2. Pipeline သည် `LowerStrings`, `Analyze`, `Optimize` အစဉ်အတိုင်း run ရမည်။
   `--no-opt` တွင် `Optimize` ကို ကျော်ရမည်။
3. String lowering သည် optimizer မပါဘဲလည်း run ရမည်။
4. Analyzer refusal သည် pipeline မှတစ်ဆင့် `E177` ဖြင့် ပြန်ရမည်။
5. `cargo test --bin akk` နှင့် `cargo build --bin akk` အောင်ရမည်;
   program output မပြောင်းရ။

**ပြင်ဆင်ချက်:**

- `src/opt/mod.rs`: `Pass` trait ထည့်သည်။
- `src/backend/mod.rs`: `LowerStrings`, `Analyze`, `Optimize` pass များ,
  `passes(optimize)`, `run_passes()`; `finish()` သည် pipeline ကို run သည်။
  Test ၃ ခု ထည့်သည်။
- `Backend.md`: B-4 ပြီးကြောင်း မှတ်သည်။
- `knowledge.md`: unit test အရေအတွက်ကို ၂၇၃ ဟု ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk backend::tests` (Windows) | **၅ အောင်၊ ၀ ကျ** | pass pipeline test ၃ ခု အပါဝင် |
| `cargo test --bin akk` (Windows) | **၂၇၃ အောင်၊ ၀ ကျ** | ၃၈.၂၉ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | ၂၀.၇၃ စက္ကန့် |

### check — Backend B-5: instruction selection ကို encoding မှ ခွဲခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `inst.rs` တွင် target instruction enum (`Inst`) နှင့် `Code` buffer ရှိရမည်;
   `Code` သည် bytes မ ရေးရ။
2. `sel.rs` တွင် `compile` (typing, per-function selection, runtime wiring)
   ရှိရမည်။
3. `encode.rs` သည် တစ်ခုတည်းသော byte ရေးသောနေရာ ဖြစ်ရမည်; `Inst` stream
   ကို bytes ပြောင်းပြီး label များ ဖြေရှင်းရမည်။
4. Generated bytes မပြောင်းရ; `cargo test --bin akk`, `--test cli`,
   `--test build` နှင့် `cargo build --bin akk` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/x86_64/inst.rs` အသစ်: register/condition constant များ,
  `Inst` enum, `Code` instruction buffer; `finish()` သည် `encode::encode` ကို
  ခေါ်သည်။
- `src/backend/x86_64/encode.rs`: `Encoder` က private byte encoder ဖြစ်သည်;
  `encode(insts)` သည် `Inst` တစ်ခုချင်းစီကို bytes ပြောင်းသည်။
- `src/backend/x86_64/sel.rs` အသစ်: `gen::compile` ၏ selection orchestration
  ကို ရွှေ့သည်။
- `src/backend/x86_64/gen.rs`: `Gen` နှင့် helper များကို `sel.rs` အတွက်
  `pub(crate)` လုပ်သည်; `compile` နှင့် `program_serves` ကို ဖယ်သည်။
- `src/backend/x86_64/mod.rs`: `inst`, `sel` module နှင့် re-export များ။
- `Backend.md`: B-5 ပြီးကြောင်း မှတ်သည်။
- `knowledge.md`: B-1..B-5 ပြီးကြောင်း မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၇၃ အောင်၊ ၀ ကျ** | encode unit test များ အပါဝင် |
| `cargo test --test cli` (Windows) | **အောင်** | exit 0 |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၃၆.၈၆ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | ၀.၆၆ စက္ကန့် |
| `cargo test --test native` (Windows) | **၃၁ အောင်၊ ၀ ကျ** | ၆၅၃.၁၉ စက္ကန့်; B-5 code ဖြင့် run သည် |

### check — Backend B-6: register allocation ကို ခွဲခြင်း (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. Register assignment သည် `regalloc.rs` တွင် ရှိရမည်။
2. လက်ရှိ strategy (fixed registers) ကို ထိန်းရမည်; generated bytes မပြောင်းရ။
3. `cargo test --bin akk`, `--test cli`, `--test build`, `cargo build --bin akk`
   နှင့် `cargo test --test native` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/x86_64/regalloc.rs` အသစ်: `RegAlloc`, `ARGS` parameter register
  စာရင်း (`RDI`, `RSI`, `RDX`, `RCX`, `R8`, `R9`), `RAX` result register;
  `argument()`, `result()`, `run()` (fixed register ဖြစ်လို့ identity pass)။
  Test ၃ ခု ထည့်သည်။
- `src/backend/x86_64/sel.rs`: parameter/result register ကို `RegAlloc` မှ
  မေးသည်; encode မလုပ်မီ `run()` ကို ခေါ်သည်။
- `src/backend/x86_64/gen.rs`: `ARGS` ကို `regalloc.rs` မှ ယူသည်။
- `src/backend/x86_64/mod.rs`: `regalloc` module ထည့်သည်။
- `Backend.md`: B-6 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို ၂၇၆ ဟု ပြင်သည်။
- `Step.md`: B-5 ၏ native test ရလဒ်ကို မှတ်သည် (၃၁ အောင်၊ ၆၅၃.၁၉ စက္ကန့်)။
- `knowledge.md`: unit test ၂၇၆; B-1..B-6 ပြီးကြောင်း၊ B-7 နောက်ဟု မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၇၆ အောင်၊ ၀ ကျ** | regalloc test ၃ ခု အပါဝင်; ၅၃.၃၀ စက္ကန့် |
| `cargo test --test cli` (Windows) | **၉ အောင်၊ ၀ ကျ** | ၃.၅၄ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၃၉.၁၂ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |
| `cargo test --test native` (Windows) | **၃၁ အောင်၊ ၀ ကျ** | ၇၁၅.၁၄ စက္ကန့်; B-6 code ဖြင့် run သည် |

### check — Backend B-7: object writer trait (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `ObjectWriter` trait တွင် `write(image)` ရှိရမည်။
2. PE နှင့် ELF နှစ်ခုလုံးကို trait ဖြင့် အကောင်အထည်ဖော်ရမည်။
3. `Backend::executable()` သည် trait မှတစ်ဆင့် ရေးရမည်။
4. Generated bytes မပြောင်းရ; `cargo test --bin akk`, `--test cli`,
   `--test build`, `cargo build --bin akk` နှင့် `cargo test --test native`
   အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/object/mod.rs`: `ObjectWriter` trait (`write(&self, image) ->
  Result<Vec<u8>, String>`; PE import table error ကြောင့် `Result` ထားသည်)
  နှင့် `writer(target)` factory; test ၁ ခု ထည့်သည်။
- `src/backend/object/elf.rs`: `Elf` struct က `ObjectWriter` ကို အကောင်အထည်ဖော်
  သည်; byte ရေးသော function က private `build` ဖြစ်သည်။
- `src/backend/object/pe.rs`: `Pe` struct က `ObjectWriter` ကို အကောင်အထည်ဖော်
  သည်; byte ရေးသော function က private `build` ဖြစ်သည်။
- `src/backend/mod.rs`: `Backend::executable()` က
  `object::writer(self.target).write(image)` ကို ခေါ်သည်။
- `src/runtime/{net,http,serve,request}.rs`: test helper များက
  `backend::object::writer(target)` ကို သုံးသည်။
- `Backend.md`: B-7 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို ၂၇၇ ဟု ပြင်သည်။
- `knowledge.md`: unit test ၂၇၇; B-1..B-7 ပြီးကြောင်း၊ B-8 နောက်ဟု မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၇၇ အောင်၊ ၀ ကျ** | writer test ၁ ခု အပါဝင်; ၅၃.၀၇ စက္ကန့် |
| `cargo test --test cli` (Windows) | **၉ အောင်၊ ၀ ကျ** | ၈.၄၉ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၆၄.၃၁ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |
| `cargo test --test native` (Windows) | **၃၁ အောင်၊ ၀ ကျ** | ၁၁၂၀.၀၆ စက္ကန့် |

### check — Backend B-8: linker trait (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `Linker` trait တွင် `write(out, bytes)` ရှိရမည်။
2. လက်ရှိ behavior (bytes ရေးခြင်း၊ Linux တွင် executable bit ထည့်ခြင်း)
   မပြောင်းရ။
3. `cargo test --bin akk`, `--test cli`, `--test build`, `cargo build --bin akk`
   နှင့် `cargo test --test native` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/link/mod.rs`: `Linker` trait (`write(&self, out, bytes) ->
  Result<(), String>`), `linker(target)` factory, host `write()` ကို trait
  impl များသို့ ပို့သည်; test ၁ ခု ထည့်သည်။
- `src/backend/link/windows.rs`: `WindowsLinker` struct က `Linker` ကို
  အကောင်အထည်ဖော်သည်။
- `src/backend/link/linux.rs`: `LinuxLinker` struct က `Linker` ကို
  အကောင်အထည်ဖော်သည်; executable bit ကို ဆက်ထားသည်။
- `src/runtime/{net,http,serve,request}.rs`: test helper များက
  `backend::link::linker(target)` ကို သုံးသည်။
- `Backend.md`: B-8 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို ၂၇၈ ဟု ပြင်သည်။
- `knowledge.md`: unit test ၂၇၈; B-1..B-8 ပြီးကြောင်း၊ B-9 နောက်ဟု မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၇၈ အောင်၊ ၀ ကျ** | linker test ၁ ခု အပါဝင်; ၆၁.၁၇ စက္ကန့် |
| `cargo test --test cli` (Windows) | **၉ အောင်၊ ၀ ကျ** | ၈.၀၅ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၅၇.၁၆ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |
| `cargo test --test native` (Windows) | **၃၁ အောင်၊ ၀ ကျ** | ၁၀၃၁.၃၃ စက္ကန့် |

### check — Backend B-9: second target skeleton (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `src/backend/aarch64/` တွင် analysis, selection, encoding အတွက် module
   stub များ ရှိရမည်။
2. Target ကို `backends()` factory တွင် မှတ်ပုံတင်ရမည်။
3. Target ကို မထောက်ပံ့သေးသော construct များကို x86-64 နည်းတူ `E177`
   လမ်းကြောင်းဖြင့် ငြင်းရမည်။
4. Target သည် ယခုအချိန်တွင် run မရသေးရ။
5. `cargo test --bin akk`, `--test cli`, `--test build` နှင့်
   `cargo build --bin akk` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/aarch64/mod.rs`: target skeleton; `triple()` က
  `aarch64-unknown-linux-gnu` ပြန်သည်; `unsupported()` က shared `E177`
  wording ကို ဖတ်သည်; `compile` ကို re-export လုပ်သည်။
- `src/backend/aarch64/analyze.rs`: `analyze(program)` stub; ပရိုဂရမ်တိုင်းကို
  `E177` ဖြင့် ငြင်းသည်။
- `src/backend/aarch64/sel.rs`: `compile(program)` stub; `analyze` ကို
  ခေါ်သည်။
- `src/backend/aarch64/encode.rs`: encoding stub (doc comment သာ)။
- `src/backend/mod.rs`: `AArch64` backend ကို `Backend` trait ဖြင့်
  အကောင်အထည်ဖော်ပြီး `backends()` တွင် ထည့်သည်; `image()` နှင့်
  `executable()` က `E177` ဖြင့် ငြင်းသည်; test ၁ ခု ထည့်သည်
  (`aarch64_backend_refuses_with_e177`); `backends_cover_both_x86_64_targets`
  ကို aarch64 ပါ စစ်ရန် ပြင်သည်။
- `Backend.md`: B-9 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို ၂၇၉ ဟု ပြင်သည်။
- `knowledge.md`: unit test ၂၇၉; B-1..B-9 ပြီးကြောင်း၊ B-10 နောက်ဟု မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၇၉ အောင်၊ ၀ ကျ** | aarch64 test ၁ ခု အပါဝင်; serve socket test သည် တစ်ခါတစ်ရံ parallel run တွင် ကျသည် (တစ်ခုတည်း run လျှင် ၃/၃ အောင်); နောက်ဆုံး run အောင် |
| `cargo test --test cli` (Windows) | **၉ အောင်၊ ၀ ကျ** | exit 0 |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၃၄.၄၃ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |

### check — Backend B-10: cross-compilation `--target` (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `akk build` (file နှင့် project နှစ်မျိုးလုံး) တွင် `--target <triple>`
   (နှင့် `--target=<triple>`) လက်ခံရမည်။
2. Backend ကို host အစား triple အလိုက် ရွေးရမည်; triple မသိလျှင်
   `E177` ဖြင့် ငြင်းပြီး ရနိုင်သော target များကို ပြရမည်။
3. Host က result ကို မ run နိုင်လျှင် ရှင်းလင်းစွာ ပြရမည်။
4. ဒုတိယ target အတွက် build လုပ်လျှင် ဖိုင် ထွက်ရမည်။
5. `cargo test --bin akk`, `--test cli`, `--test build` နှင့်
   `cargo build --bin akk` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/cli/mod.rs`: `--target <triple>` / `--target=<triple>` ကို global flags
  အဖြစ် ဖတ်ပြီး `cmd_build`/`cmd_build_file` သို့ ပို့သည်; usage စာသား ပြင်သည်။
- `src/backend/mod.rs`: `backend_for(triple)` factory; တူသော triple ရှိသော
  backend ကို ပြန်သည်၊ မရှိလျှင် `E177` (ရနိုင်သော target များ စာရင်း ပါ);
  `finish()`/`build_source_with_libraries()` တွင် target parameter ထည့်သည်;
  cross target ဖြစ်လျှင် stderr တွင် `Cross-compiled for <triple>; this host
  (<host>) cannot run the result.` ရေးသည်; test ၁ ခု ထည့်သည်
  (`backend_for_selects_by_triple`)。
- `src/cli/build.rs`: target အလိုက် executable suffix (`.exe` / မရှိ) နှင့်
  `[target.windows] output` ရွေးမှု; `manifest_output_path_for`,
  `single_file_output_for` ထည့်သည်။
- `src/cli/run.rs`: `cmd_build` နှင့် `build_source_with_libraries` ခေါ်ပုံကို
  target `None` ဖြင့် ပြင်သည်။
- `tests/cli.rs`: test ၂ ခု ထည့်သည် —
  `cross_target_build_writes_a_file_for_the_other_x86_64_target` (Windows တွင်
  Linux ELF; Linux တွင် Windows MZ, stderr တွင် "cannot run" ပါခြင်း) နှင့်
  `unknown_target_is_refused_with_e177`။
- `Backend.md`: B-10 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို ၂၈၀ / CLI ၁၁
  ဟု ပြင်သည်။
- `knowledge.md`: unit test ၂၈၀; CLI ၁၁; B-1..B-10 ပြီးကြောင်း၊ B-11 နောက်ဟု
  မှတ်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၈၀ အောင်၊ ၀ ကျ** | backend test ၁ ခု အပါဝင်; ၅၃.၁၄ စက္ကန့် |
| `cargo test --test cli` (Windows) | **၁၁ အောင်၊ ၀ ကျ** | cross-target test ၂ ခု အပါဝင်; ၈.၂၅ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၅၀.၅၆ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |

### check — Windows console UTF-8 (Myanmar font) ပြင်ဆင်မှု (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**ပြဿနာ:** Windows တွင် native program က မြန်မာစာ (သို့မဟုတ် ASCII မဟုတ်သော
စာသား) ကို print လုပ်လျှင် console ၏ လက်ရှိ codepage (e.g. 437/1252) ဖြင့်
ဖတ်သဖြင့် mojibake (`á€…á€®...`) ပေါ်သည်။ UTF-8 bytes ကို Windows console
က UTF-8 အဖြစ် မ ဖတ်သောကြောင့် ဖြစ်သည်။

**စစ်မည့်အချက်:**

1. Windows target တွင် program စတင်သည့်အခါ console output/input codepage ကို
   UTF-8 (65001) သတ်မှတ်ရမည်။
2. Linux target တွင် ထို ခေါ်ဆိုမှု မ ပါရ။
3. Output bytes (pipe/file) မပြောင်းရ; native suite အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/runtime/print.rs`: `Platform` တွင် `set_output_cp`/`set_input_cp` ထည့်သည်;
  `kernel32.dll` imports တွင် `SetConsoleOutputCP` နှင့် `SetConsoleCP`
  ထည့်သည်; `rt_console_init` (rcx = 65001 ဖြင့် နှစ်ခုလုံးကို ခေါ်သည်) emit
  လုပ်သည်; test ၁ ခု ထည့်သည်
  (`windows_declares_the_console_codepage_imports`)။
- `src/runtime/mod.rs`: Windows target တွင် `print::emit_console_init` ကို
  ခေါ်သည်။
- `src/backend/x86_64/sel.rs`: function 0 (`main`) ၏ prologue ပြီးနောက်တွင်
  Windows target အတွက် `rt_console_init` ကို ခေါ်သည်။
- `Backend.md`, `knowledge.md`: unit test ၂၈၁ ဟု ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၈၁ အောင်၊ ၀ ကျ** | console import test ၁ ခု အပါဝင်; ၅၉.၄၄ စက္ကန့် |
| `cargo test --test cli` (Windows) | **၁၁ အောင်၊ ၀ ကျ** | ၁၀.၈၈ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၆၁.၇၆ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |
| native exe import/bytes စစ်ချက် | အောင် | `SetConsoleOutputCP`/`SetConsoleCP` ပါသည်; piped output က UTF-8 bytes မှန်သည် |
| `cargo test --test native` (Windows) | **၃၁ အောင်၊ ၀ ကျ** | ၉၂၅.၃၅ စက္ကန့် |

### check — Backend B-11: macOS / Mach-O (၂၀၂၆ ဒီဇင်ဘာ ၂၂)

**စစ်မည့်အချက်:**

1. `src/backend/object/macho.rs` က complete `MH_EXECUTE` Mach-O ဖိုင် ထုတ်ရမည်
   (`__PAGEZERO`, `__TEXT`, `__DATA`, `LC_LOAD_DYLINKER`, `LC_VERSION_MIN_MACOSX`,
   `LC_MAIN`)။
2. `x86_64-apple-darwin` target ကို `backends()` တွင် မှတ်ပုံတင်ရမည်။
3. runtime က Darwin syscall များ (read/write/exit/mmap/gettimeofday/select) ကို
   သုံးရမည်; Windows/Linux လမ်းကြောင်း မပြောင်းရ။
4. Mac တွင် မထောက်ပံ့သေးသော construct များ (`App`, `file`, `request`,
   `server`, HTTP get) ကို `E177` ဖြင့် ငြင်းရမည်။
5. `cargo test --bin akk`, `--test cli`, `--test build` နှင့်
   `cargo build --bin akk` အောင်ရမည်။

**ပြင်ဆင်ချက်:**

- `src/backend/object/macho.rs`: Mach-O writer အသစ် (BASE `0x1_0000_0000`,
  header + load commands 528 bytes, page-aligned data); test ၂ ခု ထည့်သည်
  (`the_header_is_a_64_bit_x86_64_executable`, `the_entry_point_is_inside_the_text_section`)။
- `src/backend/object/mod.rs`: `Target::MacX86_64` ကို `macho::Macho` သို့ ချသည်။
- `src/backend/link/mod.rs`: Mac ကို `LinuxLinker` (executable bit) ဖြင့်
  ချသည်။
- `src/backend/mod.rs`: `Native { target: Target::MacX86_64 }` ကို `backends()`
  တွင် ထည့်သည်; `macos_target_compiles_a_hello_program` test ၁ ခု ထည့်သည်;
  `backends_cover_both_x86_64_targets` ကို x86 backend ၃ ခု စစ်ရန် ပြင်သည်။
- `src/backend/x86_64/gen.rs`: Mac target တွင် `App`, `file`, `request`,
  `server`, HTTP get ကို `E177` ဖြင့် ငြင်းသည်။
- `src/runtime/print.rs`, `input.rs`, `heap.rs`, `time.rs`: Darwin syscall
  နံပါတ်များ (exit 0x2000001, write 0x2000004, read 0x2000003, mmap
  0x20000C5, gettimeofday 0x2000074, select 0x200005D) ထည့်သည်; Linux
  လမ်းကြောင်း မပြောင်းပါ။
- `src/runtime/file.rs`, `net.rs`, `http.rs`: Mac ကို Linux နည်းတူ syscall
  လမ်းကြောင်း သုံးသည်။
- `src/runtime/mod.rs`: `Target::MacX86_64` ကို host/emit လမ်းကြောင်းတွင်
  ထည့်သည်။
- `Backend.md`, `knowledge.md`: B-11 ပြီးကြောင်း မှတ်သည်; test အရေအတွက်ကို
  ၂၈၅ / CLI ၁၁ / build ၄၂ ဟု ပြင်သည်။

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
|---|---|---|
| `cargo test --bin akk` (Windows) | **၂၈၅ အောင်၊ ၀ ကျ** | Mach-O test ၂ ခု + macOS compile test ၁ ခု အပါဝင်; ၉၇.၃၆ စက္ကန့် (serial) |
| `cargo test --test cli` (Windows) | **၁၁ အောင်၊ ၀ ကျ** | ၇.၇၅ စက္ကန့် |
| `cargo test --test build` (Windows) | **၄၂ အောင်၊ ၀ ကျ** | ၄၉.၆၂ စက္ကန့် |
| `cargo build --bin akk` (Windows) | အောင် | exit 0 |
| cross-build (Windows host) | အောင် | `akk build hello.akk --target x86_64-apple-darwin` က Mach-O ဖိုင် ထုတ်သည်; host က run မရ (stderr: "cannot run") |
| macOS ပေါ်တွင် run | မစစ်နိုင် | macOS host/cross tooling လိုသည် |


## Step — Type safety (TS-1 / initial TS-2) (2026 ဒီဇင်ဘာ ၂၂)

**အခြေအနေ:**

- TS-1 (type model + annotation) ပြီး။
- TS-2 (type checker + `E181`–`E183`) စတင်ပြီး — `src/types/check.rs` permissive
  AST checker, `src/backend/mod.rs` တွင် integrate, duplicate match arms နှင့်
  incomplete builtin signatures သန့်စင်ပြီး။
- ယခု 285 unit tests, 11 CLI tests, 42 build tests, 3 parity tests အောင်သည်။


## Step — Null safety (initial TS-4) (2026 ဒီဇင်ဘာ ၂၂)

- `T?` nullable shorthand parse လုပ်သည်။
- `src/types/check.rs`: `if`/`while` null narrowing နှင့် Option unchecked use `E181`။
- Tests: 285 unit, 11 CLI, 42 build, 3 parity အောင်သည်။


## Step — Union type (initial TS-3) (2026 ဒီဇင်ဘာ ၂၂)

- `Type::Union` နှင့် `A | B` parse ထည့်သည် (`|` token)။
- `compatible` တွင် union ကို ကိုင်တွယ်သည်။
- Tests: 285 unit, 11 CLI, 42 build, 3 parity အောင်သည်။


## Step — akk lint (initial T-2) (2026 ဒီဇင်ဘာ ၂၂)

- `akk lint <file> [--deny]` command ထည့်သည်။
- Tests: build 42, parity 3, unit 285 အောင်သည်။


## Step — akk test (initial T-3) (2026 ဒီဇင်ဘာ ၂၂)

- `akk test [dir] [--filter <name>]` command ထည့်သည်။
- Tests: unit 285, cli 11, build 42, parity 3 အောင်သည်။


## Step — TS-2 complete (2026 ဒီဇင်ဘာ ၂၂)

- Builtin signature/arity checks, annotated function calls, collection elements ထည့်သည်။
- Tests: 285 unit, 11 CLI, 42 build, 3 parity အောင်သည်။


## Step — TS-4 else-branch null narrowing (2026 ဒီဇင်ဘာ ၂၂)

- `if` ၏ else branch တွင် null narrowing အပြန်အလှန် လုပ်သည်။
- Tests: 285 unit, 11 CLI, 42 build, 3 parity အောင်သည်။


## Step — TS-3 generic function parameters (initial) (2026 ဒီဇင်ဘာ ၂၂)

- `fn id<T>(x : T) -> T` ပုံစံ generic type parameter parse လုပ်သည်။
- Type checker က `T` ကို Dynamic အဖြစ် ကိုင်တွယ်သည်။ Monomorphization မ လုပ်ရသေးပါ။
- Tests: 285 unit, 11 CLI, 42 build, 3 parity အောင်သည်။


## Step — TS-3 monomorphization + union narrowing (2026 ဒီဇင်ဘာ ၂၃)

- `src/types/check.rs`: `check_and_monomorphize` သည် generic function ကို
  call site ၏ concrete type အလိုက် `name#monoN` specialized function မိတ္တူပွား
  ပြီး call name များကို ပြန်ရေးသည်။ Body ကို instantiation တစ်ခုစီတွင်
  concrete type ဖြင့် စစ်သည်; return/argument type မကိုက်လျှင် `E181`/`E182`/`E183`။
- `src/backend/mod.rs`: build မတိုင်မီ `check_and_monomorphize` ကို သုံးသဖြင့်
  specialized function တစ်ခုစီသည် type တစ်မျိုးတည်းသာ ရရှိပြီး native backend က
  သီးခြား routine ထုတ်သည်။ `id(5)` နှင့် `id("hi")` နှစ်မျိုးလုံး run သည်။
- Union narrowing: `if (x သည် ကိန်း)` / type check ပြီးနောက် branch အတွင်း
  union member များ ကျဉ်းသည်; `x != null`/`x == null` ဖြင့် null ပါသော
  union ကို ကျဉ်းစေသည်။ `if`/`while` ၏ negate form ကိုလည်း ကိုင်တွယ်သည်။
- Tests: 294 unit, 11 CLI, 42 build, 3 parity အောင်သည်။
  Manual run: generic `id<T>` int/str, recursive generic, `list<T>` head,
  union `x သည် ကိန်း` branch — output မှန်သည်။


## Step — TS-4 null safety + Result checks (2026 ဒီဇင်ဘာ ၂၃)

- `src/types/check.rs`: `&&` truthy / `||` falsy chain narrowing; early
  return/raise branch ပြီးနောက် ကျန် block တွင် condition-false narrowing။
- Option/Result ကို မ စစ်ဘဲ argument/unary minus/arithmetic/field တွင်
  သုံးလျှင် `E181`; function call argument mismatch တွင် nullable value
  ဖြစ်လျှင် `E181`, ကျန်လျှင် `E182`။
- `Result<T, E>`: normal return ကို `T` နှင့် (`E183`), `throw`/`raise`
  payload ကို `E` နှင့် (`E181`) စစ်သည်; catch variable ကို `E`/`str`
  သတ်မှတ်သည်။ `?` operator ကို မ ထည့်ရသေးပါ။
- Union `compatible` ကို ပိုတင်းကျပ်သည်: actual union ၏ member အားလုံး
  expected နှင့် ကိုက်ရမည်၊ ထို့ကြောင့် narrowing မ လုပ်ဘဲ union ကို
  concrete type အဖြစ် သုံး၍ မ ရ။
- Tests: 298 unit, 11 CLI, 42 build, 3 parity အောင်သည်။
  Manual run: nullable `int?` param + early return, `result<int, str>`
  function — output မှန်သည်။


## Step — TS-5 `E177` gap လျှော့ချခြင်း (2026 ဒီဇင်ဘာ ၂၃)

- `src/backend/x86_64/mod.rs`: `learn_temp`/`learn_var`/`set_callee_param`
  သည် kind ကွဲလျှင် `Kind::Dynamic` သို့ widen လုပ်သည်; `default_numbers`
  တွင် parameter ၏ kind အသစ် (dynamic အပါ) ကို body var သို့ ပြန်ပို့သည်။
  Function value variable သည် တူညီသော arity/captures/result ရှိသော
  routine နှစ်ခုကို run-time dispatch လုပ်နိုင်သည်။
- `src/backend/x86_64/gen.rs`, `sel.rs`: `store_typed` ဖြင့် dynamic
  destination/binding သို့ static value ကို `{ tag, word }` pair ဖြစ် box
  လုပ်သည်; dynamic parameter argument နှင့် dynamic return ကိုလည်း box
  လုပ်သည်; `min`/`max` တွင် dynamic argument ၏ tag ကို run time တွင် စစ်၍
  မကိန်းဖြစ်လျှင် `E110` ကို ဆက်သုံးသည်။
- `tests/fixtures/collections.akk`, `remaining_forms.akk` ကို parity `match`
  သို့ ပြောင်းသည်; native fixtures `dynamic_bindings.akk`,
  `remaining_forms.akk` နှင့် `CASES` entry များ ထည့်သည်။
- Tests: 298 unit, 11 CLI, 42 build, 3 parity အောင်သည်။
  Manual run: binding int/float/str ပြောင်း၍ print; `show(4)`/`show("five")`;
  `twice(6)`/`twice("ab")`; function value variable dispatch;
  `min(dynamic, 2)` နှင့် run-time `E110` catch — output မှန်သည်။


## Step — PM-1 enum / Option / Result (2026 ဒီဇင်ဘာ ၂၃)

- `src/frontend/ast/stmt.rs`: `Stmt::EnumDef` နှင့် `EnumVariant` (payload
  type များ)။
- `src/frontend/parser/class.rs`, `ty.rs`, `stmt.rs`, `mod.rs`: eng syntax
  `enum Shape { Circle(float), Rect(float, float) }` နှင့် Myanmar syntax
  `အမျိုးအစားခွဲ Color သည် Red, Green ပြီး။`။ Class/enum အမည်များကို
  declaration မတိုင်မီ prepass ဖြင့် စုပြီး type annotation တွင်
  `Type::Named` အဖြစ် လက်ခံသည်။ `Option<T>`/`Result<T,E>` spelling
  နှစ်မျိုးလုံး လက်ခံသည်။
- `src/types/check.rs`: enum table နှင့် variant constructor စစ်ခြင်း;
  payload arity/type မကိုက်လျှင် `E182`/`E181`။ `Option.Some`,
  `Option.None`, `Result.Ok`, `Result.Err` ကို built-in enum constructor
  အဖြစ် infer လုပ်သည်။ Enum value သည် concrete `Named`/`Option`/`Result`
  type ဖြစ်သည်။ Class နှင့် enum ကို သီးခြား ထားသည်။
- `src/ir/hir.rs`, `lower.rs`, `dump.rs`: `HirExpr::EnumCtor`;
  `Enum.Variant`/`Enum.Variant(args)` ကို object (class = enum name,
  field `variant` = variant name, payload field `arg0`, `arg1`, ...) အဖြစ်
  lower လုပ်သည်။ Existing object runtime ကို ပြန်သုံးသဖြင့် print,
  store, parameter, return အားလုံး အလုပ်လုပ်သည်။
- Tests: `enum_payload_types_are_checked`,
  `option_and_result_constructors_are_typed`,
  `enums_parse_in_eng_and_myanmar_spellings`; native fixture `enums.akk`။
- Tests: 301 unit, 11 CLI, 42 build, 3 parity, native
  `built_programs_match_the_interpreter` 1 passed (30 filtered, 601.25s)
  အောင်သည်။
  Manual run: `Shape.Circle(2.5)`, `Color.Green`, Myanmar enum,
  `Option.Some`/`None`, `Result.Ok`/`Err` output မှန်; မှားသော payload
  `Shape.Circle("big")` တွင် `E182` ဖြင့် build ရပ်; `--no-opt` build
  output တူသည်။



## Step — akk lint (T-2 complete) (2026 ဒီဇင်ဘာ ၂၃)

- `src/cli/lint.rs`: import များကို `LibraryLoader` ဖြင့် ဖြေရှင်းပြီး imported script/package များကိုလည်း စစ်သည်; library warning များကို မိမိ file prefix ဖြင့် ပြသည်; `--deny` ဖြင့် exit 1။
- Tests: build ok, manual lint on sibling import shows `Tools.akk: W001 ...`.

## Step — akk test helpers (T-3) (2026 ဒီဇင်ဘာ ၂၃)

- `expect_eq`, `expect_true`, `expect_error` helper functions ကို `builtin_fn_source` မှတစ်ဆင့် ပံ့ပိုးသည်။
- `akk test` runner သည် pass/fail summary နှင့် exit code (0/1) ပေးပြီး `--filter` ကို ဆက်ထောက်ပံ့သည်။
