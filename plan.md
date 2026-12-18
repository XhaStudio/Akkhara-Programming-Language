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
| 8I | `request`: `https` (TLS) | အလွန်ကြီး | **ပြီး (ငြင်းဆဲ)** |
| 8J-1 | `server`: run-time route path (route table ကို run time တွင် ဆောက်) | ကြီး | **ပြီး** |
| 8J-2 | `App`: ဒုတိယ window | ကြီး | **ပြီး** |
| 8K-1 | `App`: dialog (`message`၊ `ask`၊ `pick_file`) | အလယ် | **ပြီး** |
| 8K-2 | `App`: `choice`၊ `listbox`၊ `items`၊ `set_items` | ကြီး | **ပြီး** |
| 8K-3 | `App`: `table`၊ `cell`၊ `set_cell` | အလွန်ကြီး | **ပြီး** |
| 8K-4 | `App`: `image`၊ `canvas` (rect/circle/line/text/clear) | အလွန်ကြီး | **ပြီး** |
| 8K-5 | `App`: `number`၊ `color`၊ `font` | အလယ် | **ပြီး** |
| 8K-6 | `App`: `on_key`၊ `every` | ကြီး | **ပြီး** |
| 8L | Linux လမ်းကြောင်းကို တကယ် run စစ်ခြင်း | အလယ် | **ပြီး** |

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
- မှတ်ချက်: `min(null)`/`max(null)` ကို ဤအဆင့်တွင် မ ထည့်ပါ — ယခင်
  `E177` ငြင်းဆိုမှု အတိုင်း ကျန်သည်။ ၎င်းကို `plan[NEXT].md` N1-1 တွင်
  run-time `E110` အဖြစ် ပြောင်းပြီးပြီ (ပြီး)။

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

#### 8I-5 — `https` ငြင်းဆဲခြင်း (ပြီး)

- ဆုံးဖြတ်ချက်: `plan.md` 8I ၏ "TLS stack ကို link လုပ်ခြင်း သို့မဟုတ်
  ရိုးသားစွာ ငြင်းဆဲခြင်း" တွင် **ရိုးသားစွာ ငြင်းဆဲခြင်း** ကို ရွေးသည်။
  Native executable များသည် static PE/ELF ဖြစ်၍ dynamic library (schannel/
  openssl) ကို မ link နိုင်ပါ; raw machine code ဖြင့် TLS 1.2/1.3 stack တစ်ခုလုံး
  ရေးခြင်းသည် အဆင့်၏ အတိုင်းအတာထက် ကျော်လွန်သည်။
- အပြုအမူ: constant `https://` URL → build-time `E177` ("TLS" ပါ); run-time
  URL → `E080`/`E081` (request ပို့မ ဖြစ်)။ Windows/Linux နှစ်ခုလုံး အတူတူ။
  Linux တွင် host name (DNS) ကိုလည်း မ ထောက်ပံ့ (`E177`); Windows တွင်
  `gethostbyname` ဖြင့် ရသည်။
- စစ်: `request_https_refused` (native fixture, `E177` + `TLS`);
  `tests/request/requestcheck.py` (dynamic https → `E080`, 14 lines အားလုံး
  အောင်); `cargo test --test native the_server_library_builds_a_serving_program`
  အောင်; `cargo test --test build` 42 အောင်၊ 0 ကျ (ဒုတိယ run; ပထမ run
  ရှင်းလင်းချက် မ ရသော 1 failure ရှိခဲ့သည်)။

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

#### 8J-2 — `App` ဒုတိယ window (ပြီး)

- လုပ်: `runtime/app.rs` တွင် window record table (`MAX_WINDOWS = 16`,
  `{id, hwnd}`) နှင့် handle id ကို window/widget များအတွက် counter တစ်ခုတည်းမှ
  ပေး; `rt_app_screen` တွင် တစ်ခုတည်းသော ငြင်းချက်ကို ဖယ်၍ ၁၆ ခုထက် ပိုလျှင်
  run-time စာကြောင်းဖြင့် exit 1။ `rt_app_title`/`rt_app_widget`/`rt_app_run`/
  `rt_app_close` က ပေးသည့် window handle ကို `rt_app_window_lookup` ဖြင့်
  ရှာ၍ ၎င်း၏ hwnd ကို သုံးသည် (widget ၏ parent အပါ)။ `rt_app_run` က
  ပွင့်နေသော window အားလုံးကို ပြ၍ မိမိ window ပိတ်သည့်အခါ ပြန်သည်;
  `WM_COMMAND` callback က active window ၏ click ကိုသာ run သည်; `WM_DESTROY`
  က ထို window ကို closed (`hwnd = 0`) မှတ်ပြီး active ဖြစ်မှသာ quit ပို့သည်။
  `rt_app_fail` သည် `rt_print_str` အတွက် descriptor ကို `rax` သို့ ရွှေ့ရန်
  မ ရှိခဲ့သဖြင့် segfault ဖြစ်ခဲ့သည်ကို ပြင်သည်။
- စစ်: `tests/app/probe_windows.akk` (window ၂ ခု၊ run(w1) → run(w2));
  `tests/app/probe_window_limit.akk` (၁၇ ခုမြောက် → exit 1); `appcheck.py`
  တွင် windows_check/limit_check; `tests/native` ၏ `app_windows_ok` build။
- မှတ်ချက်: window ၁၆ ခုအထိ (interpreter တွင် ကန့်သတ်မရှိ); active window
  မဟုတ်သော click ကို မ run (interpreter အတိုင်း); `App.close(w)` နောက် `run(w)`
  က ချက်ချင်း ပြန်သည်။

### 8K — `App` widget များ (အဆင့်ငယ်များအဖြစ် ခွဲ)

- `dialog`၊ `choice`/`listbox`/`items`၊ `table`/`cell`၊ `image`/`canvas`၊
  `number`/`color`/`font`၊ `on_key`/`every` ကို Win32 control + message ဖြင့်
  တစ်ခုချင်း ထည့်။ Linux တွင် ငြင်းဆဲ။
- စစ်: `tests/app/appcheck.py` တွင် probe အသစ်။

#### 8K-1 — dialog များ (ပြီး)

- လုပ်: `App.message(text)` → `MessageBoxW(…, MB_OK)`; `App.ask(text)` →
  `MessageBoxW(…, MB_YESNO)` က IDYES ဖြစ်မှ `True`; `App.pick_file()` →
  `GetOpenFileNameW` (`comdlg32.dll`, `OPENFILENAMEW` 152 bytes, path buffer
  UTF-16 520 units, `lstrlenW` + `WideCharToMultiByte` ဖြင့် UTF-8 descriptor);
  cancel/အလွတ် → `""`။ `stdlib` app table တွင် အမည် ၃ ခု ထည့်; analyzer က
  `message`/`ask` တွင် text, `ask` → Bool, `pick_file` → Str; gen က
  `rt_app_message`/`rt_app_ask`/`rt_app_pick_file` ခေါ်သည်။
- စစ်: `tests/app/probe_dialogs.akk`; `appcheck.py` ၏ `dialogs_check`
  (dialog ၏ button ကို `BM_CLICK` ဖြင့်နှိပ်: message OK၊ ask Yes၊ pick_file
  Cancel); `tests/native` ၏ `app_dialogs_ok` build။
- မှတ်ချက်: Windows ၏ `MessageBoxW` MB_OK button က control id 2 (IDCANCEL
  နှင့် တူ) ရှိသဖြင့် appcheck က message တွင် 1 သို့မဟုတ် 2 လက်ခံသည်။
  `pick_file` ကို file path အပြည့်အစုံ ရွေးသည့် case ကို မ စစ်ပါ
  (cancel case သာ); filter မ ထည့်ပါ (ဖိုင်အားလုံး)။

#### 8K-2 — `choice`/`listbox`/`items`/`set_items` (ပြီး)

- လုပ်: widget kind 6 = `choice` → `ComboBox` (`CBS_DROPDOWNLIST`, 150×26),
  kind 7 = `listbox` → `ListBox` (`LBS_NOTIFY`, width/height ≥ 24); item list
  ကို caption slot (`rdx`) ဖြင့် ပို့; `SendMessageW` (CB_/LB_ADDSTRING,
  GETCOUNT, GETTEXTLEN/GETTEXT, GETCURSEL, SETCURSEL, RESETCONTENT) ဖြင့်
  item များ ထည့်/ဖတ်။ `get` → ရွေးထားသော item စာသား / `""`; `set` →
  စာသားတူ item ရွေး (listbox `""` → ရွေးမှု ဖျက်; မ ပါ → `E122`)
  `items` → list of text; `set_items` → အစားထိုး၍ ရွေးမှုကို စာသားဖြင့်
  ပြန်ရှာပြီး ဆက်/ဖျက်; choice အလွတ် → `E122`။
  `stdlib` app table တွင် `choice`(4), `listbox`(6), `items`(1), `set_items`(2);
  analyzer က item arg သည် List ဖြစ်ရမည်; gen က `rt_app_widget` (kind 6/7),
  `rt_app_items`, `rt_app_set_items` ခေါ်သည်။ Runtime helper: `rt_app_wide_to_str`,
  `rt_app_item_text`, `rt_app_fill_items`, `rt_app_read_item`။
- စစ်: `tests/app/probe_lists.akk`; `appcheck.py` ၏ `lists_check`
  (ComboBox/ListBox control ရှိမရှိ + stdout ၉ ကြောင်း) နှင့်
  `lists_error_check` (`probe_lists_bad_item.akk`, `probe_choice_empty.akk`);
  `tests/native` ၏ `app_lists_ok` build။
- မှတ်ချက်: item များသည် စာသား; `table` က 8K-3; widget ဖန်တီးရာတွင်
  caption/list မရှိသော kind များအတွက် wide-block slot ကို သုည ထည့်ရမည်။

#### 8K-3 — `table`/`cell`/`set_cell` (ပြီး)

- လုပ်: widget kind 8 = `table` → `ListBox` (LISTBOX_STYLE, ≥ 24×24); header ရှိလျှင်
  ပထမလိုင်း၊ အတန်းတစ်ခုစီ လိုင်းတစ်ခု၊ cell များကို `" | "` (`rt_join_seq`) ဖြင့် ဆက်။
  Widget record ကို 56 → 64 bytes (`+56` = table ၏ `{headers, rows}` block);
  rows ကို `rt_app_table_rows` က list of lists / flat list → list of text cells
  အဖြစ် ပြောင်း။ `rt_app_table_refresh` က လိုင်းများ ပြန်ဆွဲ၍ ရွေးထားသော
  လိုင်း ရှိနေက ဆဲ၊ မ ရှိတော့လျှင် ဖျက်။ `cell`/`set_cell` (row/col ကို
  cvttsd2si; မ မှန်/မ ရှိ → `E122`), `get(t)` → ရွေးထားသော အတန်း list (မရွေးရင် `[]`),
  `set(t, i)` → အတန်း ရွေး (`-1` ဖျက်; int သာ; မ ရှိ → `E122`), `items(t)` → rows,
  `set_items(t, list)` → rows အစားထိုး + refresh။ `stdlib` app table တွင်
  `table`(7), `cell`(3), `set_cell`(4); analyzer က headers/rows List,
  `cell` → Str; `items` dest ကို Shape list Unsettled။ gen က `rt_app_table`,
  `rt_app_cell`, `rt_app_set_cell` ခေါ်သည်။
- စစ်: `tests/app/probe_table.akk`; `appcheck.py` ၏ `table_check` (ListBox
  control + stdout ၉ ကြောင်း) နှင့် `table_error_check` (`probe_table_bad_cell.akk`,
  `probe_table_bad_row.akk`, `probe_table_not_table.akk`); `tests/native` ၏
  `app_table_ok` build။
- မှတ်ချက်: table ကို ListBox လိုင်းများအဖြစ် ပြသည် (grid control မ ဟုတ်);
  `set(table, value)` က ကိန်းပြည့် (TAG_INT) သာ လက်ခံသည်။

#### 8K-4 — `image`/`canvas` (ပြီး)

- လုပ်: widget kind 9 = `canvas` (class `AkkharaAppWindow`, `WS_CHILD_VISIBLE`,
  ≥ 16×16), kind 10 = `image` (ထို class အတူတူ, GDI+ ဖြင့် ဆွဲ); widget record ၏
  `+56` (`data`) တွင် canvas → `{count@0, capacity@8, 64-byte shapes +16}`
  (`MAX_SHAPES = 256`; type@0 rect=1/circle=2/line=3/text=4, colorref@8, a@16, b@24,
  c@32, d@40, text desc@48), image → `{bitmap, path}` 16 bytes။ `rt_app_color` က
  color ကို run time တွင် ဖတ် (trim, lowercase, space ဖြုတ်; နာမည် ၂၇ ခု +
  `#RGB`/`#RRGGBB`; မ မှန် → `E125`)။ `rect`/`circle`/`line`/`text`/`clear` က
  `rt_app_shape_slot` ဖြင့် shape ထည့်/ရှင်းပြီး `rt_app_invalidate` ခေါ်သည်။
  `rt_app_paint` ကို wndproc ၏ `WM_PAINT` (`BeginPaint`/`EndPaint`) က ခေါ်သည် —
  canvas ကို GDI (`FillRect`/`CreateSolidBrush`/`Rectangle`/`Ellipse`/`CreatePen`/
  `MoveToEx`/`LineTo`/`SetTextColor`/`SetBkMode`/`TextOutW`) ဖြင့်၊ image ကို GDI+
  (`GdiplusStartup` တစ်ကြိမ်, `GdipCreateBitmapFromFile`, `GdipGetImageWidth`/`Height`,
  `GdipCreateFromHDC`, `GdipDrawImageRectI`, `GdipDeleteGraphics`) ဖြင့် ဆွဲသည်။
  `rt_app_image` က ပုံကို ဖတ်၍ widget ကို ပုံ၏ pixel အရွယ်ဖြင့် ဖန်တီးသည်;
  `get(image)` → path စာသား; `set(image, path)` → path စာသား ပြောင်း;
  `get(canvas)`/`set(canvas)` → `E122`။ `stdlib` app table တွင် `image`(4),
  `canvas`(5), `rect`(6), `circle`(5), `line`(6), `text`(5), `clear`(1); analyzer နှင့်
  gen က `rt_app_image`/`rt_app_canvas`/`rt_app_rect`/`rt_app_circle`/`rt_app_line`/
  `rt_app_text`/`rt_app_clear` ခေါ်သည်။
- စစ်: `tests/app/sample.png` (၆×၄), `probe_canvas.akk`, `probe_canvas_clear.akk`,
  `probe_image.akk`; `appcheck.py` ၏ `canvas_check` (canvas child window + WM_PAINT
  + `clear`) နှင့် `image_check` (image child + `sample.png`; stdout `sample.png`,
  `other.png`, `done`) နှင့် error probe ၅ ခု (`bad_color` → `E125`, `not_canvas`,
  `get`/`set` canvas, `image_missing` → `E122`); `tests/native` ၏ `app_graphics_ok`
  build ၃ ခု။
- မှတ်ချက်: `FillRect` သည် `user32.dll` (gdi32 မ ဟုတ်); GDI+ status ၃၂-bit ၍
  `shl rax, 32` ပြီးမှ စစ်သည်; `set(image, path)` က ပုံကို ပြန် load မ လုပ်ပါ;
  shape များသည် run-time ဖြစ်၍ canvas ၏ `WM_PAINT` ၌သာ ဆွဲသည်။

#### 8K-5 — `number`/`color`/`font` (ပြီး)

- လုပ်: widget record ကို 64 → 96 bytes (`+64` fg၊ `+72` bg၊ `+80` brush၊
  `+88` font; မ သတ်မှတ်ရင် `STYLE_UNSET = -1`)။ `rt_app_number(tag, word)`
  သည် widget handle (label/button/input/textarea/choice/listbox/image) သို့မဟုတ်
  စာသားကို ဖတ်၍ run time တွင် ကိန်းခွဲသည် — ASCII space ကို trim, `+`/`-`,
  ASCII နှင့် မြန်မာဂဏန်း (U+1040–U+1049), `.` တစ်ခုအထိ; အလွတ် → int `0`;
  `.` မ ပါ → int, ပါ → float; မ မှန် → `E128`; checkbox → `E126`; table/canvas
  → `E122`; အခြား tag → `E126`။ `rt_app_color_set(handle, fg, bg)` က colour
  များကို `rt_app_color` ဖြင့် ဖတ် (မ မှန် → `E125`), bg brush
  (`CreateSolidBrush`) ဖန်တီး, `InvalidateRect`; wndproc က `WM_CTLCOLOR*`
  (STATIC/EDIT/BTN/LISTBOX) တွင် `SetTextColor`/`SetBkColor` လုပ်၍ brush
  ပေး; canvas သည် bg ရှိလျှင် ထို colour ဖြင့် ဖြည့်။ `rt_app_font_set(handle,
  name, size)` က `CreateFontW` (height = -size, 6–96 clamp, weight 400,
  DEFAULT_CHARSET) ဖြင့် font လုပ်ပြီး `WM_SETFONT` ပို့။ `stdlib` app table
  တွင် `number`(1), `color`(2; နောက်ဆုံး arg မ ပါဘဲ ရ), `font`(3); analyzer က
  `number` → Dynamic, `color` arg များ Str/Null, `font` name Str + size number;
  gen က `rt_app_number`/`rt_app_color_set`/`rt_app_font_set` ခေါ်သည်။
- စစ်: `tests/app/probe_number.akk` (stdout ၈ ကြောင်း; float `-7.0`),
  `probe_style.akk` (window/child + repaint/WM_CTLCOLOR); error probe ၄ ခု
  (`bad_color` → `E125`, `bad_text` → `E128`, `checkbox` → `E126`, `canvas` →
  `E122`); `appcheck.py` ၏ `number_check`, `style_check`, `style_error_check`;
  `tests/native` ၏ `app_graphics_ok` build ၅ ခု။
- မှတ်ချက်: button/checkbox ၏ အရောင်သည် theme ကြောင့် မ ပြောင်းနိုင်ပါ;
  canvas text သည် font မ သုံး; font အဟောင်း မ ဖျက်; space trim သည် ASCII
  space သာ။

#### 8K-6 — `on_key`/`every` (ပြီး)

- လုပ်: `rt_app_on_key(window, key, callback_id)` က key အမည်ကို ASCII space
  trim + lowercase copy လုပ်၍ `KEY_NAMES` (interpreter ၏ key အမည်/alias ၈၅ ခု →
  Windows virtual-key code) နှင့် `rt_cmp_str` ဖြင့် နှိုင်းသည်; မ မှန် → `E124`;
  binding table `{ hwnd, vk, callback_id }` 24 bytes × `MAX_KEYS = 32`;
  `rt_app_every(window, ms, callback_id)` က ms ကို double မှ truncate, 1..
  86,400,000 clamp (<1 → `E124`), timer table `{ hwnd, timer_id, ms,
  callback_id }` 32 bytes × `MAX_TIMERS = 32` (id 300+index), `SetTimer`။
  `rt_app_run` message loop က `WM_KEYDOWN` ကို စစ်: active window ၏ binding ရှိလျှင်
  `native_app_click(callback_id)` ခေါ်၍ key ကို consume; text box (kind 3/4)
  သည် key ရှိစဉ် Enter/Escape/Tab/arrows ၄ ခုသာ ရောက်သည်။ wndproc က
  `WM_TIMER` တွင် active window ၏ timer ကိုသာ ခေါ်သည်။ `backend::app` ၏
  callback စာရင်းက button အပြင် `on_key`/`every` arg 2 ပါ စုသည်; analyzer က
  callback အမည် literal + ရှိသော function ဖြစ်ရမည် (`E177`), gen က id ပို့သည်။
  `stdlib` app table တွင် `on_key`(3), `every`(3)။
- စစ်: `tests/app/probe_events.akk` (timer `tick`, key `a`, `enter` အစဉ်);
  error probe ၂ ခု (`bad_key`, `zero_ms` → `E124`); `appcheck.py` ၏
  `events_check`/`events_error_check`; `tests/native` ၏ `app_graphics_ok` build
  ခြောက်ခုနှင့် `app_event_callback_refused` (`E177`)။
- မှတ်ချက်: `on_key` သည် `WM_KEYDOWN` သာ; `every` timer များကို window ပိတ်လျှင်
  `KillTimer` မ ခေါ် (active မ ဟုတ်လျှင် လျစ်လျူရှု); App callback များသည်
  top-level binding ကို မ ဖတ်နိုင်ပါ (probe ကို စာသား print ဖြင့် စစ်သည်)။

### 8L — Linux run စစ် (ပြီး)

- လုပ်: Linux (WSL Kali, x86_64; rustc 1.100.1) တွင် `cargo test --test native`
  ကို အပြည့် run။ ပထမ run တွင် `dyn_into_int` (opt/no-opt) ကျ —
  `gen.rs` ၏ compound dynamic float branch က `movq_gpr_xmm(XMM1, R10)` (ဆန့်ကျင်ဘက်
  helper) ခေါ်သဖြင့် XMM1 သည် dynamic element ၏ word ကို မ ရဘဲ အဟောင်း ဂဏန်း
  ကို သုံးခဲ့သည် (Windows `3.0`၊ Linux `5.0`/`1.0`)။ မှန်သည်မှာ
  `movq_xmm_gpr(XMM1, R10)`; `tests/native/main.rs` ၏ `dyn_into_int`
  မျှော်လင့်ချက်ကို `3.0` မှ `5.5` ဟု ပြင်။
- စစ်: Linux `cargo test --test native` — 31 အောင်၊ 0 ကျ (620.6 စက္ကန့်;
  App window test Windows-only ဟု skip)။ Windows `cargo test --bin akk` —
  246 အောင်၊ 0 ကျ; `the_app_library_builds_a_window_program` — 1 အောင်။
- မှတ်ချက်: Linux တွင် `App` library နှင့် DNS အမည် မ ပါ (`E177`); `https`
  ကို ဤအဆင့်တွင် မ ထည့်ပါ; `tests/app/appcheck.py` ကို Linux တွင် မ run ပါ။
