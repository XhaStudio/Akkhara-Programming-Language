# Plan — native backend တွင် မထောက်ပံ့သေးသည့် အပိုင်းများ

ဤစာရွက်သည် `akk build` (native backend) က ယခု `E177`/`E176` ဖြင့်
ငြင်းနေသည့် အပိုင်းများကို အဆင့်လိုက် ဖြေရှင်းရန် အစီအစဉ် ဖြစ်သည်။
အဆင့်တိုင်းတွင် — `Step.md` ၌ check ကို အရင် ရေး → ကုဒ် ပြင် →
ငြင်းဆိုမှု ဖယ်လျှင် အပြုသဘော fixture ထည့် → `cargo test --test build`
နှင့် `cargo test --test native` စစ်။

## အဆင့် စာရင်း

| အဆင့် | အပိုင်း | အတိုင်းအတာ | အခြေအနေ |
|---|---|---|---|
| 1 | mixed collection element ကို `str()` လုပ်ခြင်း | သေး | **ပြီး** |
| 2 | `pin` ကို run time တွင် စစ်ခြင်း (`E104`) | အလယ် | **ပြီး** |
| 3 | Library alias ကို သီးခြား statement အဖြစ် ရေးခြင်း | အလယ် | **ပြီး** |
| 4 | Function value ကို `print` လုပ်ခြင်း | သေး | **ပြီး** |
| 5 | mixed element ကို arithmetic/နှိုင်းယှဉ်/iterate/`pop`/`sort`/`sum` | ကြီး | **ပြီး** |
| 6 | `null` ကို arithmetic/ordering/condition/`len`/နှိုင်းယှဉ် | အလယ် | **ပြီး** |
| 7 | Arity ကို build အချိန်တွင် စစ်ခြင်း (constructor + function) | အလယ် | **ပြီး** |
| 8 | Network: `https` (TLS), DNS အမည်, `serve`, dynamic route | အလွန်ကြီး | ရွှေ့ဆိုင်း |

## အဆင့် ၁ — mixed element ကို `str()`

ယခု: `xs = [1, "a"]; print(str(xs[0]));` → `E177 a \`str\` of a dynamic`။

- အကြောင်း: codegen (`gen.rs::to_str`) နှင့် MIR type pass (`MirInst::ToStr`)
  က `Dynamic` ကို လက်ခံပြီးသား; analyzer ၏ `Builtin::Str` arm သာ မ လက်ခံ။
- လုပ်: analyzer တွင် `Kind::Dynamic` ကို လက်ခံ။ `rt_str_dynamic` က
  run time tag အလိုက် ရေးပြီးသား။
- စစ်: fixture `dyn_str.akk`; README နှင့် Step.md ပြင်; native suite။

## အဆင့် ၂ — `pin`

ယခု: `pin N :int = 1; N = 2;` သည် တိတ်တဆိတ် run သည် (interpreter က `E104`)။

- လုပ်: HIR တွင် pinned `VarId` များကို မှတ်; ထို name ကို ပြန်ရေးသည့်
  Store/SetIndex ကို `SetError` (identity `E104`, စာကြောင်း
  `eng_const_reassign_err(name, line)`) + `raise_target` သို့ Goto အဖြစ် lower။
- စစ်: fixture `pin_write.akk` — ဖမ်းသည်/မ ဖမ်းသည် နှစ်မျိုး; `build.rs`
  ၏ `bytecode_pin_and_type_errors_match_the_interpreter` ကို run စစ်သို့ ပြန်။

## အဆင့် ၃ — Library alias statement

ယခု: `ကျပန်း ကို သုံးပါ။` ပြီးနောက် `ကျပန်း အဖြစ် r2။` → `E176`။

- လုပ်: `Stmt::FuncAlias` ၏ `original` သည် native library ဖြစ်ပြီး ထို
  library ကို import ထားလျှင် alias ကို program ၏ library list တွင်
  မှတ် (name resolution က ရှာနိုင်စေ); code မ ထုတ်။
- စစ်: fixture `lib_alias_stmt.akk` (`r2 ၏ ကိန်း(1, 2)`); README ပြင်။

## အဆင့် ၄ — Function value ကို `print`

ယခု: `print(double);` → `E177 printing a function value`။

- လုပ်: interpreter ၏ display ပုံစံကို ရှာ (ဥပမာ `<fn double>`)။
  **ရလဒ်:** interpreter မ ရှိ; value model က callable ကို `label()` ဖြင့်
  ရေးပြီး အမည်ရှိ function ၏ အမည်သာ ကုဒ်တွင် အခြေခံ ရှိ။ lambda အတွက်
  `<fn>` ကို ကျွန်ုပ်တို့ ရွေး (သက်သေ မ ရှိ)။ `Step.md` အဆင့် ၄ တွင် ရေး။
- စစ်: fixture `print_fn.akk`; **ကျွန်ုပ်တို့ သတ်မှတ်သည့် စာသားကိုသာ** စစ်
  (interpreter နှင့် နှိုင်းယှဉ်၍ မ ရတော့)။

## အဆင့် ၅ — mixed element ၏ တခြား အသုံးများ

ယခု ငြင်းသည်: arithmetic, ordering, iterate, `pop`/`remove`/`sort`/`sum`,
`push` တွင် shape မ ကိုက်ခြင်း။

- လုပ် (ခွဲစိတ်):
  1. equality/`==` — runtime tag-aware (အများစု ရှိပြီး)။
  2. arithmetic — runtime တွင် tag နှစ်ခုကို ကြည့်၍ int/float/text ပေါင်း;
     မ ကိုက်လျှင် interpreter ၏ error ကို ပစ်။
  3. iterate — element တစ်ခုစီကို `Dynamic` အဖြစ် ယူ (descriptor က tag သယ်ပြီးသား)။
  4. `sum`/`sort`/`pop`/`remove` — runtime က tag အလိုက် လုပ်; `sort` တွင်
     မတူညီသော kind များအတွက် interpreter ၏ error။
- စစ်: fixture များ `dyn_arith.akk`, `dyn_iter.akk`, `dyn_sort.akk`။
- **အခြေအနေ:** 5A (iterate, `==`/`!=`, `pop`/`remove`) **ပြီး** — fixture
  `dyn_iter.akk`။ 5B (arithmetic, ordering, `sum`, `sort`) **ပြီး** — fixture
  `dyn_arith.akk` နှင့် `dyn_errors.akk` (E040/E042/E110)။

## အဆင့် ၆ — `null`

ယခု: `null + 1`, `null < 1`, `len(null)`, `null == 1` စသည် `E177`။

- လုပ်: interpreter ၏ error code များ (`E040`/`E042`/`E110`) ကို run time တွင်
  ပစ်; `null == x` သည် `False` (ရှိပြီး)။
- စစ်: fixture `null_ops.akk`။
- **အခြေအနေ: ပြီး** — `E040`, `E042`, `E110 len` (catch ဖမ်းနိုင်); `if (null)`
  ၏ `E043` နှင့် အခြား builtin များ၏ `E110` ကို ငြင်းဆဲ (Step.md တွင် ရေး)။

## အဆင့် ၇ — Constructor arity

ယခု: arity မမှန်သော `Point(1)` ကို build အချိန်တွင် မ စစ် (run လျှင်
ကွဲပြားနိုင်)။

- လုပ်: constructor ၏ parameter အရေအတွက်ကို build အချိန်တွင် စစ်;
  မမှန်လျှင် `E177` ဖြင့် ငြင်း (interpreter ၏ E034 စာသား မ ရှိတော့)။
- စစ်: `tests/build.rs` ၏ `class_errors_match_in_both_backends` ကို တင်းကျပ်။
- **အခြေအနေ: ပြီး** — အတိအကျ မ ကိုက်လျှင် build မ အောင်; ၂ လုံး/၀ လုံး
  နှစ်မျိုးလုံး ငြင်း, အရေအတွက် မှန်လျှင် အောင်။
- **၇B (ပြီး):** constructor မ ဟုတ်သော function ၏ arity ကိုလည်း စစ်;
  `a call to `add` with N argument(s) (it takes M)` ဖြင့် `E177` ငြင်း။
  `tests/build.rs` ၏ `function_arity_is_refused_by_the_build` က pin။
  default parameter ကို native တွင် မ ဖြည့်သေးသဖြင့် argument နည်းခေါ်လှင်လည်း
  ငြင်းခံရသည် (အခြေအနေအရ ရိုးသားသော ငြင်းဆိုမှု)။
- **၇C (ပြီး):** default parameter တန်ဖိုးကို native တွင် ဖြည့်။ argument
  အရေအတွက် တစ်မျိုးစီအတွက် function ၏ ကော်ပီ တစ်ခု ဆောက်၍ body အစတွင်
  default ကို ဖြည့်သည်; default သည် ရှေ့ parameter များကို ဖတ်နိုင်။
  function value ဖြင့် ခေါ်လျှင်မူ full count လိုအပ်ဆဲ။
- **၇D (ပြီး):** method ခေါ်ပုံ နှစ်မျိုး၏ argument အရေအတွက်ကို build
  အချိန်တွင် စစ် — class အမည်ဖြင့် `Point.twice(p)` နှင့် object ဖြင့်
  `p.twice()` (object သည် method ၏ `self` parameter ကို ဖြည့်သည်)။
  မမှန်လျှင် `E177` ဖြင့် count နှစ်ခုလုံး ပြသည်။ receiver ၏ class ကို
  build အချိန်တွင် မသိလျှင် (parameter၊ function ရလဒ်) အမည်ဖြင့်
  `E177` ငြင်းဆဲ။

## အဆင့် ၈ — Network (ရွှေ့ဆိုင်း)

- `https://` — TLS stack လိုသည်; compiled program တွင် link မ လုပ်နိုင်။
- DNS အမည် — resolver လိုသည် (လောလောဆယ် dotted IPv4 သာ)။
- `serve` နှင့် run-time route — HTTP server loop လိုသည်။
- ဆုံးဖြတ်ချက်: ဤအဆင့်ကို မလုပ်သေး; README တွင် ငြင်းဆိုမှုအဖြစ် ထားရှိ။
  လုပ်လျှင် OS syscall (`getaddrinfo`, socket) နှင့် TLS library ကို
  သီးခြား အဆင့်အဖြစ် ခွဲရမည်။
