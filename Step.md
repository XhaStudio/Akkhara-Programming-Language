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
