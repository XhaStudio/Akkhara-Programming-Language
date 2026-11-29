# Akkhara `v3.1.9-alpha.3` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ နိုဝင်ဘာ ၂၉
**အထူးအဆင့် (tag):** `v3.1.9-alpha.3`

ဤဗားရှင်းသည် native `akk build` backend တွင် **destructuring**
(`[a, b] = value` နှင့် `(a, b) = value`) ကို ထည့်သွင်းပါသည်။ ယခင်
အထိ ဤ statement ကို IR က မော်ဒယ်မလုပ်နိုင်သဖြင့် `E176` ဖြင့်
ငြင်းဆိုခဲ့သည်။ ယခု MIR တွင် ကိုယ်ပိုင် instruction အဖြစ် ပါလာပြီး
interpreter နှင့် stdout၊ stderr နှင့် exit status အတိအကျ တူညီပါသည်။
run-time `E155` တွင် error စာကြောင်းကို အတိအကျ ရေးသည် — interpreter က
ထို့နောက် ထပ်ဆောင်း ပြသော source ကိုးကားချက် အကွက်ကို မရေးပါ
(compiled program တွင် run time ၌ source စာသား မပါသဖြင့်)။

ထို့အပြင် ဤဗားရှင်းတွင် native backend သည် **`အချိန်`** (နာရီနှင့်
စောင့်ခြင်း) နှင့် **`ဂျေဆန်`** (JSON ဖတ်ခြင်း၊ ရေးခြင်း၊ အလှဆင်ခြင်း၊
member ရယူခြင်း) library နှစ်ခုကို ပံ့ပိုးပါသည် — ယခင်က ဤ import
နှစ်ခုကို `E176` ဖြင့် ငြင်းခဲ့သည်။ အသေးစိတ်ကို အပိုင်း ၇ တွင် ဖတ်ပါ။

---

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- `[a, b] = <စာရင်း>;` နှင့် `(a, b) = <အုပ်စု>;` — အမည်တစ်ခုလျှင်
  အချက်တစ်ခု၊ ရေးထားသော အစီအစဉ်အတိုင်း။
- ညာဘက်တန်ဖိုးကို **တစ်ခါတည်း** တွက်သည် — function ခေါ်ခြင်း ပါလျှင်
  တစ်ခါသာ run သည်။
- စာရင်းတစ်ခုလျှင် အမည်တိုင်းသည် ၎င်း၏ ဒြပ်စင် kind ကို ရသည်။
  အုပ်စု (tuple) တစ်ခုလျှင် အမည်တိုင်းသည် **ကိုယ့်နေရာ၏** kind ကို
  ရသည် — ထို့ကြောင့် `[n, s] = (1, "x");` တွင် `n` ကို int၊ `s` ကို
  စာသားအဖြစ် သိနိုင်သည်။
- ရှိပြီးသား အမည်ဖြစ်လျှင် binding အသစ် မဖန်တီးဘဲ ထို binding ကို
  ပြောင်းသည် — interpreter ၏ assignment အတိုင်း။ `x = 0;` ပြီးနောက်
  `[x, y] = [7, 8];` ဆိုလျှင် `print(x)` သည် `7` ကို ရသည်။
- Myanmar ပုံစံ `[c, d] သည် [4, 5] ဖြစ်၏။` လည်း အတူတူ အလုပ်လုပ်သည်။
- ဒြပ်စင်တစ်ခုသည် ကိုယ်တိုင် စုစည်းမှု ဖြစ်နေလျှင် ၎င်းကိုလည်း
  ဆက်ဖတ်နိုင်သည် — `[m, n] = [[1, 2], [3, 4]];` ပြီးနောက် `m[1]` သည်
  အတိအကျ int ဖြစ်သည်။

## ၂။ ဘယ်လို လုပ်ဆောင်သနည်း

- **IR**: `src/ir/mir.rs` တွင် `MirInst::Destructure { names, value, line }`
  အသစ်။ `names` သည် `VarId` များ ဖြစ်ပြီး၊ `src/ir/lower.rs` က
  `Stmt::Destructure` ကို တိုက်ရိုက် ချသည် (ယခင် `Opaque` မဟုတ်တော့)။
  အမည်တစ်ခု ရှိပြီးသားဖြစ်လျှင် `declare_or_resolve` က ထို `VarId` ကို
  ပြန်ပေးသည်။
- **Analyzer** (`src/backend/x86_64/mod.rs`): တန်ဖိုး၏ `Shape` ကို ကြည့်သည်။
  `Seq(List, inner)` ဖြစ်လျှင် အမည်တိုင်း `inner` ၏ kind ကို ရသည်။
  `Tuple(items)` ဖြစ်လျှင် နေရာအလိုက် kind များ ရသည်။
  parameter ၏ ပုံစံသည် call site များမှ နောက်ပိုင်း round တွင် ရောက်လာ
  သဖြင့် မသိသေးလျှင် ဤ round တွင် ဘာမှ မလုပ်ဘဲ စောင့်သည်။
- **Codegen** (`src/backend/x86_64/gen.rs`): descriptor ၏ ဒုတိယ word
  (အရှည်) ကို အမည်အရေအတွက်နှင့် နှိုင်းယှဉ်သည်။ မတူလျှင်
  `rt_panic_destructure_count` ကို ခေါ်သည်။ ညီလျှင် ဒြပ်စင်တိုင်း၏
  word ကို `16 + i * 16 + 8` အနေအထားမှ ယူပြီး ၎င်း၏ binding slot ထဲ
  တိုက်ရိုက် သိမ်းသည်။
- **Runtime** (`src/runtime/collections.rs`):
  `rt_panic_destructure_count` သည် `rdi` (လိုင်း)၊ `rsi` (အမည်အရေ)၊
  `rdx` (အချက်အရေ) ကို ယူပြီး interpreter ၏ `E155` စာကြောင်းကို အတိအကျ
  ရေးကာ exit 1 ဖြစ်သည်။
- `E154`/`E155` စာသားများကို `src/shared/errors.rs` သို့ ရွှေ့ထားသဖြင့်
  interpreter၊ VM နှင့် native build သုံးမျိုးလုံး တူညီသော စကားလုံးများ
  သုံးသည်။

## ၃။ ဥပမာ

```akk
[a, b] = [1, 2];
print(a + b);                    # 3

(a, b) = (10, 20);
print(a * b);                    # 200

x = 0;
y = 0;
[x, y] = [7, 8];
print(x - y);                    # -1

[p, q] = true ? [1, 2] : [3, 4];
print(p + q);                    # 3

fn split(pair) {
    [u, v] = pair;
    return u * v;
}
print(split([3, 4]));            # 12

[s, t] = ("x", 7);
print(s);                        # x
print(t);                        # 7
```

အရေအတွက် မကိုက်လျှင် (run time တွင်သာ သိနိုင်သော စာရင်းတစ်ခု) —

```
print("before");
[a, b] = [1, 2, 3];
```

stdout တွင် `before` ထွက်ပြီး၊ stderr တွင်

```
E155 လိုင်း 2 တွင် အမည် 2 ခု ခွဲထုတ်ရန် ရေးထားပြီး တန်ဖိုးတွင် အချက် 3 ခု ရှိပါသည်။
```

ဟု ရေးကာ exit 1 ဖြစ်သည် — interpreter ၏ ထို စာကြောင်းနှင့် ဘိုက်တိုင်း
တူညီသည်။ interpreter သည် ထို့နောက် မူရင်း စာကြောင်းကို ကိုးကားသော
အကွက် (`line 5| …` နှင့် မြှား) ကို ထပ်ဆောင်း ပြသည်။ executable တွင်
run time ၌ source စာသား မပါသဖြင့် ထို အကွက်ကို မရေးပါ — error ၏
အဓိက စာကြောင်း၊ လိုင်းနံပါတ်နှင့် exit status မှာ တူညီသည်။

## ၄။ ငြင်းဆိုမှုများ

- `[a, b] = "စာသား";` ကဲ့သို့ စာရင်း သို့မဟုတ် အုပ်စု မဟုတ်သော
  တန်ဖိုးကို build အချိန်တွင် interpreter ၏ `E154` စာသားဖြင့်
  ငြင်းသည် (လိုင်းနံပါတ် ပါသည်)။
- အုပ်စုတစ်ခုဖြစ်ပြီး အရေအတွက် build အချိန်တွင် သိနေလျှင်
  (`(1, 2)` နှင့် အမည် ၃ ခု) — `E155` ဖြင့် ငြင်းသည်။
- run time တွင်သာ သိနိုင်သော အရေအတွက်ကို `rt_panic_destructure_count`
  က ကိုင်တွယ်သည် (အထက်တွင် ပြထားသည်)။
- run time တွင်သာ tag ပါလာသော တန်ဖိုး (heterogeneous စုစည်းမှု၏
  ဒြပ်စင်) ကို destructure လုပ်လျှင် မှန်းဆပြီး မလုပ်ဘဲ documented
  `E177` ဖြင့် ရပ်သည်။
- ကျန်ငြင်းဆိုမှုများ — closure/function value/`map`/`filter`/`reduce`၊
  class၊ library (`E176`)၊ `input()`၊ parameter ၆ ခုထက် ပို၊ `null`၊
  စာသားထဲ အက္ခရာ ရေးခြင်း၊ အလွတ် ခွဲခြားစာသားဖြင့် `split` စသည် —
  ယခင်အတိုင်း `E177` ဖြင့် ဆက်လက် ငြင်းဆဲ ဖြစ်သည်။

## ၅။ parity နှင့် စမ်းသပ်မှု

- `tests/fixtures/destructure_forms.akk` သည် ယခင် `refuse E176` မှ
  **match** သို့ ပြောင်းလာသည် — ယခု corpus fixture တွင် native build နှင့်
  interpreter ကွာဟမှု မရှိပါ။ `tests/parity/expectations.txt` တွင်
  match ၁၉၊ refuse ၄၀ (fixture ၅၉)။
- `tests/native/fixtures/destructure.akk` သည် `--opt`/`--no-opt`
  နှစ်မျိုးလုံးတွင် interpreter output နှင့် တိုက်ရိုက် နှိုင်းယှဉ်သည် —
  စာရင်း၊ အုပ်စု၊ ရှိပြီးသား အမည်၊ `?:` ရလဒ်၊ parameter ၏ စုစည်းမှု၊
  binding မှတစ်ဆင့် ပြန်လာသော အုပ်စု၊ နက်သော စာရင်းနှင့်
  Myanmar ပုံစံ။
- `tests/native/fixtures/destructure_count.akk` သည် run-time `E155`
  စာကြောင်းကို လိုင်းနံပါတ်အပါအဝင် ဘိုက်တိုင်း တိုက်စစ်သည်။
- Analyzer တွင် `E154` (စာသားကို destructure) နှင့် `E155`
  (အုပ်စု အရေအတွက် မကိုက်) အတွက် unit test နှစ်ခု ထည့်ထားသည်။
- `cargo fmt --all -- --check` — clean (exit 0)။
- `cargo test --all-targets` — unit ၃၂၅၊ `tests/bundle.rs` ၄၂၊
  `tests/cli.rs` ၈၊ `tests/cli_project.rs` ၁၃၊ `tests/docs_collections.rs` ၂၊
  `tests/native/` ၂၄၊ `tests/parity/` ၃ — စုစုပေါင်း **၄၁၇** အားလုံး
  အောင်မြင်၊ ကျရှုံးမှု မရှိ။
- Native fixture အသစ် ၂ ခု (`destructure.akk`၊ `destructure_count.akk`)
  ဖြင့် စုစုပေါင်း fixture အရေအတွက် ၅၃ မှ **၅၅** သို့ တက်သည်။
  `tests/native/fixtures/` တွင် stray `.exe` သို့မဟုတ် `build/`
  directory မကျန်ပါ။ `akk --version` သည် `akk 3.1.9-alpha.3` ဟု
  ပြသည်။

## ၆။ သိထားရန် ကန့်သတ်ချက်များ

- ဒြပ်စင် kind များ မတူသော စာရင်းတစ်ခုကို destructure လုပ်လျှင်
  အမည်များတွင် static kind မရှိသဖြင့် ထို အမည်များကို ဖတ်သည့်နေရာတွင်
  `E177` ဖြင့် ငြင်းသည် (heterogeneous ဒြပ်စင် ဖတ်ခြင်း၏ ယေဘုယျ
  စည်းမျဉ်းအတိုင်း)။
- `pin` ဖြင့် ကြေညာထားသော အမည်တစ်ခုကို destructure ဖြင့် ပြန်ရေးခြင်း
  အတွက် သီးခြား စစ်ဆေးမှု မပါသေးပါ။
- GC/collector မရှိသေးသဖြင့် arena သည် ပုံသေ ၂၅၆ KiB ဖြစ်သည်။
  ကုန်ဆုံးလျှင် `E177` ဖြင့် ရိုးသားစွာ ရပ်ပြီး exit 1 ဖြစ်သည်။
- Linux ELF output ကို ဤ host တွင် မ run နိုင်သေးပါ။ Windows `.exe`
  ကိုသာ တကယ် run စမ်းထားသည်။
- aarch64၊ Mach-O၊ register allocation၊ inlining နှင့် benchmarks
  မပါသေးပါ။

## ၇။ `အချိန်` နှင့် `ဂျေဆန်` — library အသစ် နှစ်ခု

ယခင်က native backend တွင် `အချိန်` နှင့် `ဂျေဆန်` ကို တင်သွင်းလျှင်
`E176` ဖြင့် ငြင်းခဲ့သည်။ ယခု function တိုင်း ကိုယ်ပိုင် runtime code ဖြင့်
အလုပ်လုပ်ပြီး interpreter နှင့် stdout၊ stderr၊ exit status တူညီသည်။

### ၇.၁ `အချိန်` (time)

- `ယခု()` — Unix epoch မှ စက္ကန့်အရေအတွက် (`int`)။ Windows တွင်
  `GetSystemTimeAsFileTime`၊ Linux တွင် `clock_gettime` syscall ကို
  တိုက်ရိုက် ခေါ်သည်။
- `စောင့်(စက္ကန့်)` — ထို အချိန်အထိ ရပ်စောင့်သည်။ Windows `Sleep`၊
  Linux `nanosleep`။ `0` ပေးလျှင် ချက်ချင်း ပြန်လာသည်။ ဤ function သည်
  ရလဒ် မပေးပါ — statement အဖြစ်သာ သုံးရသည်။
- အနုတ်ကိန်း၊ NaN သို့မဟုတ် infinity ပေးလျှင် `E061` ဖြစ်သည်။
  စာကြောင်းသည် interpreter ၏ စာကြောင်းနှင့် ဘိုက်တိုင်း တူညီသည်
  (ကိန်းကို `format!` ပုံစံဖြင့်၊ `.0` မပါဘဲ)။ `စမ်းရန်`/`E061 ကို ဖမ်းပါ`
  ဖြင့် ဖမ်းနိုင်သည်။

```akk
နည်းပညာများ အချိန် ကို အသုံးပြုပါ။

t အတွက် အချိန် ၏ ယခု() ကို လုပ်ပါ။
အကယ်၍ (t > 1600000000) ဖြစ်လျှင်
    "after 2020" ကို ဖော်ပြပါ။
ပြီး။
အချိန် ၏ စောင့်(0.5) ကို လုပ်ပါ။
```

### ၇.၂ `ဂျေဆန်` (json)

- `ရေးပါ(တန်ဖိုး)` — တန်ဖိုးကို JSON စာသား အဖြစ်၊ အနေအထား မပါဘဲ။
- `လှပစွာ(တန်ဖိုး)` — အလွတ်အကွက် ၂ ခုဖြင့် လှပစွာ ရေးသည်။
- `ရယူ(d, key, default)` — dict ထဲမှ member တန်ဖိုး၊ မရှိလျှင် `default`။
  `d` သည် dict မဟုတ်လျှင်လည်း `default` ပြန်သည်။
- `ဖတ်(စာသား)` — JSON စာသားကို တန်ဖိုးအဖြစ် ဖတ်သည်။

ရေးခြင်း၏ စည်းမျဉ်းများသည် interpreter အတိုင်း — စာသားထဲက `"`၊ `\`၊
newline၊ tab နှင့် ထိန်းချုပ်အက္ခရာများကို `\u00XX` အထိ escape လုပ်သည်။
ကိန်းပြည့်သည် ကိန်းပြည့်အဖြစ်၊ ဒဿမသည် `.0` သို့မဟုတ် exponent ပါလာသည်
(ထို့ကြောင့် `2.0` သည် `2` အဖြစ် မပြောင်း)။ **NaN နှင့် infinity ကို
JSON တွင် မရှိသဖြင့် `null` ဟု ရေးသည်** — interpreter နှင့် တူသည်။
အလွတ် `[]`/`{}` နှင့် စာရင်း/အုပ်စု/အစု/dict အားလုံး ပါသည်။

`ရယူ` ၏ ရလဒ် kind ကို build အချိန်တွင် သတ်မှတ်သည် — member ၏ kind နှင့်
`default` ၏ kind တူလျှင် ထို kind၊ မတူလျှင် သို့မဟုတ် member kind များ
မတူလျှင် ရလဒ်သည် **dynamic pair** ဖြစ်ပြီး `print` နှင့် `ရေးပါ` အတွက်
အလုပ်လုပ်သည်။ တွက်ချက်မှု လိုအပ်သည့်နေရာတွင် ရိုးသားစွာ `E177` ဖြင့်
ငြင်းသည်။

### ၇.၃ ဥပမာ

```akk
နည်းပညာများ ဂျေဆန် ကို အသုံးပြုပါ။

d အတွက် ဂျေဆန် ၏ ဖတ်("\{\"name\": \"မြန်မာ\", \"age\": 3\}") ကို လုပ်ပါ။
print(d);                             # {"name": "မြန်မာ", "age": 3}
print(ဂျေဆန်.ရေးပါ(d));              # {"name":"မြန်မာ","age":3}
n အတွက် ဂျေဆန် ၏ ရယူ(d, "name", "မရှိ") ကို လုပ်ပါ။
n ကို ဖော်ပြပါ။                       # မြန်မာ
m အတွက် ဂျေဆန် ၏ ရယူ(d, "city", "မရှိ") ကို လုပ်ပါ။
m ကို ဖော်ပြပါ။                       # မရှိ
print(ဂျေဆန်.လှပစွာ([1, 2]));
```

`လှပစွာ` ၏ ရလဒ် —

```
[
  1,
  2
]
```

### ၇.၄ ငြင်းဆိုမှုများ

- **`ဖတ်` ၏ စာသားသည် constant မဟုတ်လျှင်** (ကိန်းရှင်၊ function ရလဒ် စသည်)
  `E177` ဖြင့် ငြင်းသည် — run-time JSON parser ကို ဤ slice တွင် မထည့်ရသေးပါ။
  Interpreter ကမူ run time တွင် parse လုပ်သည်။ ဤကွာဟမှုကို
  `tests/native/main.rs` ၏ ငြင်းဆိုမှု test တွင် တိတိပပ မှတ်တမ်းတင်ထားသည်။
- မမှန်သော constant စာသားကို `E132` ဖြင့် ငြင်းသည် — အကြောင်းရင်းနှင့်
  အက္ခရာအမှတ် ပါသည်။ (interpreter က `လိုင်း N` ကိုပါ ရေးသည်၊ build
  အချိန်တွင် MIR instruction ၌ line slot မရှိသဖြင့် မပါပါ။)
- `ရယူ` တွင် `default` ၏ kind မသေချာလျှင် (ဥပမာ ကိုယ်တိုင် dynamic
  ဖြစ်နေလျှင်) `E177` ဖြင့် ငြင်းသည်။

### ၇.၅ စမ်းသပ်မှု

- `tests/native/main.rs` တွင် test အသစ် နှစ်ခု:
  `the_time_and_json_libraries_match_the_interpreter` (case ၈ ခု ×
  `--opt`/`--no-opt` — နာရီ၊ `E061` raise/catch၊ parse-write-pretty-len၊
  `ရယူ`၊ escape၊ scalar၊ infinity → `null`) နှင့်
  `json_parse_of_runtime_text_is_refused_by_the_native_backend`။
- `tests/fixtures/json_values.akk` အသစ် — parity တွင် **match** အဖြစ်
  စာရင်းသွင်းထားသည်။
- `tests/parity/expectations.txt`: `native_import` သည် ယခု **match**
  (json import ကို native က ကိုင်တွယ်သည်)၊ `json_lib` နှင့်
  `eng_lib_catch` သည် `refuse E177` (အကြောင်းရင်း ကွဲပြားလာသဖြင့်)။

### ၇.၆ ဖိုင်များ

- `src/runtime/time.rs`၊ `src/runtime/json.rs` — runtime code အသစ်။
- `src/runtime/print.rs` — `Platform` တွင် `now`/`sleep` slot နှင့် Windows
  import များ။
- `src/backend/x86_64/gen.rs` — LibCall arms နှင့် JSON constant tree
  emitter၊ `Image.data_pointers` ဖြင့် data pointer patch။
- `src/backend/x86_64/mod.rs` — analyzer ၏ LibCall arms နှင့် `json_shape`။
- `src/stdlib/mod.rs` — library whitelist နှင့် function များ။

---

## အဆင့်မြှင့်နည်း

```bash
akk update            # နောက်ဆုံး ဗားရှင်းသို့
akk update v3.1.9-alpha.3
akk --version         # akk 3.1.9-alpha.3
```

> ယခင် ထွက်ရှိမှု မှတ်တမ်းများ —
> [`docs/releases/v3.1.8-alpha.3.md`](docs/releases/v3.1.8-alpha.3.md)၊
> [`docs/releases/v3.1.7-alpha.3.md`](docs/releases/v3.1.7-alpha.3.md)၊
> [`docs/releases/v3.1.6-alpha.3.md`](docs/releases/v3.1.6-alpha.3.md)၊
> [`docs/releases/v3.1.5-alpha.3.md`](docs/releases/v3.1.5-alpha.3.md)၊
> [`docs/releases/v3.1.4-alpha.3.md`](docs/releases/v3.1.4-alpha.3.md)၊
> [`docs/releases/v3.1.3-alpha.3.md`](docs/releases/v3.1.3-alpha.3.md)၊
> [`docs/releases/v3.1.2-alpha.3.md`](docs/releases/v3.1.2-alpha.3.md)၊
> [`docs/releases/v3.1.1-alpha.3.md`](docs/releases/v3.1.1-alpha.3.md)၊
> [`docs/releases/v3.1.0-alpha.3.md`](docs/releases/v3.1.0-alpha.3.md)။
