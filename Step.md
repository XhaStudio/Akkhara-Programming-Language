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
  build-time route table နှင့် `server-request` object (အဆင့် ၃) ပြီးစီး။
- **မရှိသေးသည်:** dispatch နှင့် response writer (အဆင့် ၄)။ ထို့ကြောင့်
  `serve`၊ `request`၊ `App` တို့ကို `E177` ဖြင့် ရိုးသားစွာ ငြင်းဆဲ ဖြစ်သည်။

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

## အဆင့် ၄ — Dispatch နှင့် response writer

route index → compiled handler သို့ တိုက်ရိုက် call၊ `serve` က accept loop ကို
run။ Status line + headers + body (`HEAD` တွင် body မပါဘဲ `Content-Length`
ထိန်း)၊ `404`/`405`+`Allow`၊ handler ကျရှုံးလျှင် `500` နှင့် ဆက်နားထောင်၊
တောင်းဆိုမှု တစ်ခုလျှင် log လိုင်း။

- Gate: `tests/server/servercheck.py` ကို native probe များဖြင့် run၍ request
  ၄၂ ခုလုံး အောင်။ ထိုအခါ `serve`/route ၏ `E177` ငြင်းဆိုမှုများ ဖယ်ရှားမည်။

## အဆင့် ၅ — `request` (http သာ)

အဆင့် ၁ ၏ socket အလွှာပေါ် TCP client။ Windows တွင် `getaddrinfo`; Linux တွင်
libc မရှိသဖြင့် DNS resolver ကို ကိုယ်တိုင်ရေးခြင်း သို့မဟုတ် documented
ငြင်းဆိုမှု။ `https://` ကို ဆက်လက်ငြင်းမည် (TLS stack မရှိ)။

- Gate: `request-response` object ၏ parity (status/body/ok) + ကွန်ရက် ကျရှုံးမှု
  လမ်းကြောင်း။

## အဆင့် ၆ — `App` (Windows သာ)

`user32`/`gdi32` window + message loop၊ widget painting၊ callback ကို build time
တွင် function အမည်မှ တိုက်ရိုက် ချိတ်။ Linux တွင် ငြင်းဆိုမှု ဆက်ထား။

- Gate: window တစ်ခု ဖွင့်၍ button callback run ကြောင်း headless စစ်ခြင်း။

## အဆင့် ၇ — Interpreter ဖယ်ရှားခြင်း

`akk run` ကို native build + run ဖြစ်စေ၊ parity suite ကို golden corpus
(မှတ်ထားသော stdout/stderr/exit) နှင့် နှိုင်းယှဉ်ရန် ပြောင်း၊ ထို့နောက်
`src/interp` ကို ဖျက်။ Interpreter သည် ယခု တစ်ခုတည်းသော reference oracle
ဖြစ်နေသဖြင့် ၎င်းကို အရင်ဖျက်လျှင် parity စမ်းသပ်မှု တစ်ခုလုံး အခြေမရှိတော့ပါ။

- Gate: interpreter မပါဘဲ `cargo test --all-targets` အောင်။
