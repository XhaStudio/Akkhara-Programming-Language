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

## အဆင့် ၈ — ကျန် ငြင်းဆိုမှုများ (၂၀၂၆ ဒီဇင်ဘာ ၁၄)

ဤအဆင့်သည် `E177`/`E176` ဖြင့် ငြင်းဆဲနေသည့် ကျန် အပိုင်းအားလုံးကို
အဆင့်ငယ်များအဖြစ် ခွဲသည်။ အဆင့်တိုင်းတွင် `Step.md` ၌ check ကို အရင် ရေး၊
ကုဒ် ပြင်၊ ငြင်းဆိုမှု ဖယ်တိုင်း အပြုသဘော fixture ထည့်၊ `cargo test --test build`
နှင့် `cargo test --test native` စစ်သည်။

| အဆင့် | အပိုင်း | အတိုင်းအတာ | အခြေအနေ |
|---|---|---|---|
| 8A | `grid[row, column]` ကော်မာ index (read/write/`+=`) | သေး | **ပြီး** |
| 8B-1 | typed declaration ၏ run-time `E103` | အလယ် | **ပြီး** |
| 8B-2 | program မ ထုတ်သော code ကို `catch` (clause မ ကိုက်ဘဲ ကျော်) | အလယ် | **ပြီး** |
| 8C | `min`/`max` တွင် int နှင့် float ရော | အလယ် | **ပြီး** |
| 8D-1 | run-time tag ရှိ text argument: `contains` needle၊ `starts_with`/`ends_with`၊ `replace` | အလယ် | **ပြီး** |
| 8D-2 | `enumerate`၊ `join`၊ `split` နှင့် dynamic haystack/collection | ကြီး | **ပြီး** |
| 8E | mixed value ကို typed binding သို့ `+=`; `(x သည် ကိန်း)` | အလယ် | **ပြီး** |
| 8F | function parameter တစ်ခုကို collection shape အမျိုးမျိုး | ကြီး | **ပြီး** |
| 8G | parameter/return မှ receiver ၏ class; function value ခေါ်လျှင် default | အလယ် | **ပြီး** |
| 8H | `if (null)` ၏ `E043`; `abs(null)` စသည့် `E110` | အလယ် | **ပြီး** |
| 8I-1 | `request`: DNS အမည်ကို run time တွင် (Windows `gethostbyname`) | အလယ် | **ပြီး** |
| 8I-2 | `request.post` ၏ text မ ဟုတ် body (`str(body)`) | သေး | **ပြီး** |
| 8I-3 | `request` ၏ URL ထဲ user/pass (`Authorization: Basic`) | သေး | **ပြီး** |
| 8I-4 | `request` ၏ run time တွင် တွက်သော URL | ကြီး | **ပြီး** |
| 8I | `request`: `https` (TLS) | အလွန်ကြီး | မလုပ် |
| 8J-1 | `server`: run-time route path (route table ကို run time တွင် ဆောက်) | ကြီး | **ပြီး** |
| 8J-2 | `App`: ဒုတိယ window | ကြီး | မလုပ် |
| 8K | `App`: `table`၊ `image`၊ `canvas`၊ `choice`၊ `listbox`၊ `items`၊ `cell`၊ `number`၊ `color`၊ `font`၊ `on_key`၊ `every`၊ `dialog` | အလွန်ကြီး | မလုပ် |
| 8L | Linux လမ်းကြောင်းကို တကယ် run စစ်ခြင်း | အလယ် | မလုပ် |

### 8A — ကော်မာ index

- လုပ်: `lower.rs` တွင် `[a, b]` ကို `[a][b]` nested index အဖြစ် ချ;
  read (`Expr::Index`)၊ write (`SetIndex`) နှင့် `+=` (`SetIndexOp`) သုံးမျိုးလုံး။
- စစ်: `multi_index.akk` — `2`, `3`, `20`, `20`, `8`, `[[1, 20], [8, 4]]`။
- ကန့်သတ်ချက်: ၃ လုံးအထက် ကော်မာ၊ သို့မဟုတ် dict ကို `[a, b]` ဖြင့်
  ဖတ်လျှင် error စာသားသည် nested index ၏ စာသား ဖြစ်သည် (value model ၏
  `E050`/`E052` မ ဟုတ်)။

### 8B — typed declaration နှင့် `catch` code

**တွေ့ရှိချက် (၂၀၂၆ ဒီဇင်ဘာ ၁၄):** "this program never produces that error"
ငြင်းဆိုမှုကို ဖယ်ကြည့်လျှင် `n :int = "no";` သည် run time တွင် `E103`
မ ပစ်သည်ကို တွေ့သည် — `try`/`finally` က ကျော်သွားပြီး exit 0 ဖြစ်သည်။
ထို့ကြောင့် ငြင်းဆိုမှုကို ပြန်ထားသည်။

- 8B-1 (**ပြီး**): `EngDecl` ၏ type mismatch ကို run time တွင် `E103` (လိုင်း ပါ) ဖြင့်
  ပစ်ရန် runtime check ထည့် — HIR `DeclCheck`, MIR `EngDeclCheck`,
  `rt_dyn_decl_err`။ `catch E103` ကို ယခု လက်ခံ။ `eng_catch` fixture သည်
  `E105` (pin redeclare) ငြင်းဆိုမှုတွင် ရပ် — 8B-2 ကျန်။
- 8B-2 (**ပြီး**): `analyze` ၏ "program မ ထုတ်သော code" ငြင်းဆိုမှုနှင့်
  ထိုအတွက် တွက်ထားသော `raised` set ကို ဖယ်; clause မ ကိုက်လျှင်
  `finally` run ပြီး ဆက် unwind သည်။ `eng_catch` ကို match စစ်သို့ ပြောင်း။
  ဒါကို ဖြစ်စေရန် `pin` ထပ်ကြေညာမှု `E105` ကို run time check အဖြစ်
  ထည့်သည် (မပါလျှင် `eng_catch` ၏ stdout မ ကိုက်)။
- စစ်: `tests/build.rs` ၏ try/catch test နှစ်ခု run စစ်သို့ ပြောင်း;
  `catch_code.akk` အသစ်ကို native CASES သို့ ရွှေ့။

### 8C — `min`/`max` ရော

- လုပ်: `int`/`float` ရောသော argument များကို တူညီသော double ဖြင့် နှိုင်းယှဉ်၊
  အနိုင်ရ argument ၏ မူလ tag/word ကို ပြန်; dest `Dynamic`။ runtime helper
  `rt_dyn_minmax` ထည့်။
- စစ်: fixture `min_mixed.akk` (`min(1, 2.5)` → `1`၊ `max(1, 2.5)` → `2.5`၊
  ကိန်း ၃ ခု၊ တူညီသော တန်ဖိုး)။ `REFUSED` မှ `min_mixed` ကို ဖယ်။
- **အခြေအနေ: ပြီး** — `mod.rs` က dest ကို `Dynamic` သတ်မှတ်; `gen.rs` က
  tag/word stack တွင် သိမ်း၍ double အဖြစ် နှိုင်းယှဉ်ပြီး အနိုင်ရသူ၏
  မူလ tag/word ကို `rt_pair_make` ဖြင့် ပြန်။

### 8D — run-time tag ရှိ VALUE အပေါ် text builtin များ

- လုပ်: runtime helper တစ်ခုစီက argument ၏ tag ကို စစ်၍ text လမ်းသို့ လွှဲ;
  မ ကိုက်လျှင် `E110` စာသားကို run time တွင် ဆောက် (tag အလိုက် message
  ကို build အချိန် intern လုပ်)။
- စစ်: fixture `dyn_text.akk` — ကောင်းသော အသုံး ၇ မျိုး; `dyn_text_err.akk` —
  `catch` ဖမ်းသော `E110`။ `REFUSED` မှ case ၅ ခု ဖယ်။
- **8D-1 (ပြီး):** text argument လိုအပ်သော `contains` needle၊
  `starts_with`/`ends_with`၊ `replace` တွင် dynamic ကို လက်ခံ; tag မ ကိုက်လျှင်
  `rt_e110_builtin` က `E110` ပစ်။ `REFUSED` မှ case ၃ ခု ဖယ်။
  `enumerate`၊ `join`၊ `split`၊ dynamic haystack ကို 8D-2 တွင် ကျန်။
- **8D-2 (ပြီး):** `contains` haystack၊ `join` ၏ coll/sep၊ `split`၊
  `enumerate` တွင် dynamic ကို လက်ခံ; `gen.rs` က tag အလိုက် runtime routine
  သို့ လွှဲ; မ ကိုက်လျှင် `E110`။ `REFUSED` မှ `contains_dynamic_value` နှင့်
  `enumerate_dynamic` ဖယ်။ fixtures `dyn_text_ops.akk`၊ `dyn_text_ops_err.akk`။

### 8E — mixed value ကို typed binding

- လုပ်: `Binary` ၏ dest တွင် binding ၏ kind ကို သိလျှင် runtime ရလဒ်၏ tag ကို
  စစ်၍ မ ကိုက်လျှင် `E040`; `(x သည် ကိန်း)` ကို int/float နှစ်မျိုးအတွက်
  ခွင့်ပြု။
- စစ်: `dyn_into_int.akk`၊ `is_number.akk`။
- **အခြေအနေ: ပြီး** — compound store တွင် RHS dynamic ၏ tag ကို စစ်
  (int binding → int tag သာ၊ float binding → int/float); မ ကိုက်လျှင် `E040`
  (လိုင်း ပါ၊ `catch` ဖမ်းနိုင်)။ `StoreVar` တွင် `line`/`target` ထည့်။
  `(x သည် ကိန်း)` အတွက် `IsNumber` အသစ်; text ကို runtime `rt_is_num_text`
  (trim + Rust parse grammar) ဖြင့် စစ်။ `REFUSED` မှ `dynamic_arithmetic_into_int`
  ဖယ်။

### 8F — parameter ၏ collection shape

- လုပ်: call site အလိုက် function ကို ကော်ပီဆောက် (monomorphize) သို့မဟုတ်
  parameter ကို `Dynamic` သတ်မှတ်၍ element read ကို run time tag ဖြင့် ဖြေ။
- စစ်: `collection_param.akk` — list of text နှင့် list of int နှစ်ခု။
- **အခြေအနေ: ပြီး** — monomorphize မ လုပ်ဘဲ ဒုတိယ လမ်းကို သုံးသည်:
  call site နှစ်ခု၏ element shape မ တူလျှင် `widen_shape` က `Mixed` သို့ ချဲ့;
  `Mixed` မှ ဖတ်သော ဒြပ်စင်ကို `Kind::Dynamic` ဟု သိပြီး
  (`widen_kind`: `Dynamic` နှင့် တစ်ခြား kind ကို `Dynamic` သို့ ချဲ့),
  run time က tag အတိုင်း ဖြေသည်။ `REFUSED` မှ `collection_param_mismatch` ဖယ်။

### 8G — receiver class နှင့် default

- လုပ်: parameter/return တွင် class tag ကို သယ် (`class_of` ကို runtime pair
  တွင် သိမ်း) သို့မဟုတ် call site မှ class ကို ခန့်မှန်း; function value ၏
  arity ကို default အပါ မှတ်။
- စစ်: `method_param.akk`, `fn_value_default.akk`။
- **8G-1 (ပြီး):** `Lower.var_fn` (binding → function index) — `f = greet;`၊
  `g = f;`၊ `d = fn(x, k = 3) {...}` တွင် မှတ်; `CallValue` တွင် ထို routine ၏
  default ကို named call ကဲ့သို့ helper ဖြင့် ဖြည့်။ Helper အမည်တွင် function
  index ပါသဖြင့် lambda နှစ်ခု မ ကွဲ။ `HirProgram.var_fn` အသစ်။
  gen/analyzer မ ပြောင်း (argument အားလုံး ပြည့်သည်)။ `fn_value_default.akk`။
- **8G-2 (ပြီး):** `class_flow` scan (AST ကို မချမီ) — named function တစ်ခု၏
  `return` အားလုံး တူညီသော class ဖြစ်လျှင် result class; call site အားလုံး
  တူညီသော class ပေးလျှင် ထို parameter ၏ class။ function ကို value အဖြစ်
  ကိုင်လျှင် ထို entry ကို မ ယုံ။ `Lower.expr_class` ကို `note_class`၊
  `EngAssign` နှင့် `FuncCallAssign` တွင် သုံး; `function()` တွင် parameter ၏
  class ကို ကြိုထည့်။ `method_param.akk`။

### 8H — `null` ၏ ကျန် လမ်း (ပြီး)

- လုပ်: `Branch` တွင် `line` နှင့် `target` ထည့်၍ `if (null)` ကို လိုင်း ပါသော
  `E043` ဖြင့် ပစ် (raise ကို `target` သို့ ပို့ - `try` ၏ clause က ဖမ်းနိုင်);
  `abs`/`sqrt`/`floor`/`ceil`/`round`/`sum` တွင် `null` ကို လက်ခံပြီး
  run time ၌ လိုင်း မ ပါသော `E110` ပစ်။ analyzer က `Kind::Null` ကို
  cond နှင့် ထို builtin များ၏ arg အဖြစ် လက်ခံ။
- စစ်: `null_more.akk`, `null_builtin.akk`; `null_condition`/`null_abs`/
  `null_round`/`null_sqrt`/`null_sum` case များ (exit 1, stderr စာသား)။
- မှတ်ချက်: `min(null)`/`max(null)` ကို မ ထည့် - ယခင် `E177` ငြင်းဆိုမှု
  အတိုင်း ကျန်သည်။ ၎င်းသည် `E110` မ ဟုတ်; သီးခြား အလုပ်။

### 8I — `request`

- `https` — TLS stack (Windows `schannel`၊ Linux `openssl`) ကို link; သို့မဟုတ်
  ရိုးသားစွာ ငြင်းဆဲ။
- DNS — `getaddrinfo` ကို runtime တွင် ခေါ်။
- user/pass၊ run-time URL၊ text မဟုတ် body — တစ်ခုချင်း ဖယ်။
- စစ်: `tests/request/requestcheck.py` တွင် case အသစ်။

#### 8I-1 — DNS (ပြီး)

- လုပ်: `Endpoint` တွင် `Host::Address`/`Host::Name`; ဂဏန်း IPv4 ကို
  ယခင်အတိုင်း image ထဲတွင် `sockaddr` အဖြစ် တည်ဆောက်၊ host name ကို
  `rt_net_lookup` (Windows `ws2_32` ၏ `gethostbyname`) ဖြင့် request ပို့သည့်
  နေရာတွင် resolve။ မ ရလျှင် connect မ ဖြစ်ဘဲ `E080`။
- Linux runtime သည် syscall သာ ဖြစ်သဖြင့် resolver မ ပါ — Linux build က
  host name ကို `E177` ဖြင့် ငြင်းသည်။
- စစ်: `request_name_ok.akk` (build)၊ `tests/request/probe_dns.akk`
  (localhost GET/POST → `200`/`201`)။
- မှတ်ချက်: `https`၊ user/pass၊ run-time URL၊ text မဟုတ် body က
  ယခင် `E177` အတိုင်း ကျန်။

#### 8I-2 — text မ ဟုတ် body (ပြီး)

- လုပ်: `request.post(url, body)` ၏ body ကို `str(body)` ၏ စာသားအဖြစ် ပို့
  (`to_str` — int/float/bool/null/dynamic/object/function)။ analyzer က
  collection (`List`/`Tuple`/`Set`/`Dict`) ကိုသာ `E177`။
- စစ်: `request_body_any.akk` (build); `probe_request.akk` တွင် int body →
  server က `42` ကို ၂ byte အဖြစ် ဖတ်။

#### 8I-3 — user/pass (ပြီး)

- လုပ်: `user:pass@host` URL တွင် userinfo ကို base64 လုပ်၍ `Authorization:
  Basic …` header အဖြစ် GET/POST head ထဲ ထည့်; `Host:` တွင် host သာ။
  `@` မ ပါလျှင် ယခင်အတိုင်း။
- စစ်: `request_userinfo_ok.akk` (build); `probe_request.akk` တွင် GET/POST
  auth → server က header ကို ပြန်။
- မှတ်ချက်: userinfo ကို percent-decode မ လုပ်။ `https`၊ run-time URL က
  `E177` ဆဲ။

#### 8I-4 — run time တွင် တွက်သော URL (ပြီး)

- လုပ်: `runtime/http_url.rs` အသစ် — `rt_http_url_get`/`rt_http_url_post` က
  URL ကို request ပို့သည့်နေရာတွင် ခွဲ (`http://`၊ `#`၊ `/`/`?`၊ `@`၊ `:`၊
  port၊ ဂဏန်း IPv4 / host name)၊ base64 token နှင့် request text ကို
  `rt_sb_*`/`rt_concat_str` ဖြင့် ဆောက်သည်။ `MirInst::HttpGet.url` ကို
  `Operand` ဖြစ်စေ; analyzer/gen က Const(Str) မဟုတ်သော URL ကို `Str`/
  `Dynamic` သာ လက်ခံ။
- စစ်: `request_dynamic_ok.akk` (build); `probe_dynamic.akk` (GET/POST/query/
  auth); `requestcheck.py` တွင် run-time `ftp://` → `E079` (URL quote) နှင့်
  run-time `https://` → `E080`။
- မှတ်ချက်: run-time `https://` က `E080`/`E081` (constant က `E177`); Linux
  runtime တွင် resolver မ ရှိ၍ run-time host name က `E080`။ `Dynamic` URL
  က text မ ဟုတ်လျှင် run time `E079`; static int စသည် build-time `E177`။

#### 8J-1 — run-time route path (ပြီး)

- လုပ်: route table ကို `.data` arena (count ၁ + route တစ်ခုလျှင် ၅ လုံး၊
  `MAX_ROUTES = 256`) အဖြစ် သတ်မှတ်၍ registration statement တိုင်း
  `rt_route_add` (`runtime/route_add.rs`) ကို ခေါ်သည် — path သည် စာသား
  ဟုတ်မဟုတ်၊ `/` ဖြင့် စမစ၊ `:name` အလွတ်/ထပ်နေမနေ၊ (method, shape)
  ထပ်နေမနေ၊ capacity ကို registration run သည့်အခါ interpreter ၏ `E130`
  စာကြောင်းများဖြင့် စစ်သည်။ Literal path ကို `routes::collect` က build time
  တွင် ဆဲ စစ်သည်။ Handler အမည်က literal ဖြစ်ရမည် (မ ဟုတ်လျှင် `E177`);
  `routes::handlers` က handler အားလုံးကို first-seen order ဖြင့် ပေးသည်
  (analyzer ၏ `request_params` နှင့် dispatch အတွက်)။
- `native_match`/`native_dispatch` (`dispatch.rs`) သည် run-time table ပေါ်တွင်
  literal route → pattern route အစဉ်အတိုင်း ရှာ၍ table entry ၏ handler
  အမည်ကို compiled function နှင့် ချိတ်သည်။ `Allow` buffer ကို
  `MAX_ROUTES + 2` slot ချဲ့သည်။
- စစ်: `server_dynamic_route_ok.akk` (build); `probe_dynamic.akk` (5 request);
  `nativecheck.py` တွင် run-time bad path / duplicate / non-text → exit 1 +
  `E130`; `routes::table_check` unit test ၇ ခု။
- မှတ်ချက်: run-time table သည် route ၂၅၆ ခုအထိ; path ကို percent-decode
  မ လုပ် (interpreter အတိုင်း)။ `Allow` ၏ pattern စစ်ချက်တွင် `:` byte ကို
  ယခင် interned descriptor ဖြင့် ပေးခဲ့သဖြင့် pattern မ မှန်ခဲ့သည်ကို raw
  blob ဖြင့် ပြင်သည်။

### 8J-2 — `App` ဒုတိယ window

- `App` တွင် window တစ်ခုထက်ပို ခွင့်ပြု (လက်ရှိ single-window ငြင်းချက်ကို
  ဖယ်၍ handle တစ်ခုစီ၏ hwnd ကို သုံး)။
- စစ်: `tests/app/appcheck.py` တွင် probe အသစ်။

### 8K — `App` widget များ

- `number`၊ `color`၊ `font`၊ `choice`/`listbox`/`items`၊ `table`/`cell`၊ `image`၊
  `canvas`၊ `on_key`၊ `every`၊ `dialog` ကို Win32 control + message ဖြင့်
  တစ်ခုချင်း ထည့်။ Linux တွင် ငြင်းဆဲ။
- စစ်: `tests/app/appcheck.py` တွင် probe အသစ်။

### 8L — Linux run စစ်

- CI သို့မဟုတ် Linux host တွင် `cargo test --test native` ကို အပြည့် run။
