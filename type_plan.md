# Type Plan — type safety, pattern matching, tooling

Akkhara သည် native code generation နှင့် language feature အများစုတွင်
လုံလောက်နေပြီ။ နောက်တစ်ဆင့်အတွက် **type safety**, **pattern matching**
နှင့် **tooling** ကို ဦးစားပေးမည်။ ဤစာရွက်သည် အဆိုပါ အပိုင်း ၃ ခုကို
အဆင့်လိုက် အကောင်အထည်ဖော်ရန် အစီအစဉ် ဖြစ်သည်။

အလုပ်တိုင်းသည် `plan.md` ၏ နည်းလမ်းအတိုင်း — `Step.md` တွင် check ကို
အရင် ရေး → semantics သတ်မှတ် → parser/AST → type checker/IR → backend →
fixture/test → docs အစဉ်လိုက် လုပ်သည်။ Windows နှင့် Linux နှစ်ဖက်လုံး
အောင်ရမည်။ ယခု ရှိပြီးသား untyped program များ မ ပျက်ရ။

## အကျဉ်းချုပ်

| အပိုင်း | ရည်ရွယ်ချက် | အတိုင်းအတာ | အခြေအနေ |
|---|---|---|---|
| ၁ | Type safety | ကြီး | TS-1..TS-5 အဓိကပြီး |
| ၂ | Pattern matching | ကြီး | PM-1 ပြီး
| ၃ | Tooling (`fmt`, `lint`, `test`, `lsp`) | အလယ် | မစရသေး |

ဤစာရွက်တွင် မ ပါဝင်သေးသည့် အရာများ: class inheritance/interface,
async/task, module visibility, Linux `App` ကျန် widget များ နှင့် Linux TLS။
၎င်းတို့ကို ဤအပိုင်း ၃ ခု ပြီးနောက် သီးခြား စီမံမည်။

## လက်ရှိ ကုဒ်တွင် ချိတ်ရမည့်နေရာများ

| နေရာ | လုပ်ရမည့်အလုပ် |
|---|---|
| `src/frontend/ast/` | type annotation နှင့် pattern node များ ထည့်ရန် |
| `src/frontend/parser/` | မြန်မာ/eng နှစ်မျိုးလုံးအတွက် annotation နှင့် pattern parse ရန် |
| `src/types/` | `Type` တိုးချဲ့ရန်; type checker အသစ် (`types/check.rs`) ရေးရန် |
| `src/ir/hir.rs`, `src/ir/lower.rs` | type နှင့် pattern ကို HIR သို့ သယ်ရန် |
| `src/ir/mir.rs` | pattern decision tree နှင့် type သိန်း instruction များ ထည့်ရန် |
| `src/backend/x86_64/` | checked type ကို ယုံ၍ code ထုတ်ရန်; `E177` ငြင်းမှု လျှော့ရန် |
| `src/sema/warnings.rs` | lint warning များအတွက် warning pass ကို ချဲ့ရန် |
| `src/diagnostics/codes.rs` | `E181`+ နှင့် `W010`+ code များ registry တွင် ထည့်ရန် |
| `src/cli/` | `fmt`, `lint`, `test`, `lsp` command များ ထည့်ရန် |
| `tests/` | error fixture, typed fixture, native fixture, CLI test များ ထည့်ရန် |

Code အသစ်တိုင်းအတွက် `Step.md`၊ `README.md`၊ `CHANGELOG.md`,
`Release.md` နှင့် လိုအပ်လျှင် `KEYWORDS_AND_FUNCTIONS.md` ကို sync လုပ်ရမည်။

---

## အပိုင်း ၁ — Type safety

**ပြဿနာ:** ယခု compiler သည် dynamic value များကို နေရာအများစုတွင်
ကိုင်တွယ်နိုင်သည်။ သို့သော် function parameter တစ်ခုကို collection shape
နှစ်မျိုးပေးခြင်း၊ fixed-kind binding ထဲသို့ dynamic value ရေးခြင်း၊
function value နှစ်ခု သိမ်းထားသော variable ကဲ့သို့ ကိစ္စများတွင် `E177`
ဖြင့် ငြင်းနေသည်။ type ကို ကြိုသိထားလျှင် ထို ငြင်းဆိုမှုများကို
ဖြေရှင်းနိုင်ပြီး အမှားကို build အချိန်တွင် ပိုစောစွာ တွေ့နိုင်မည်။

### TS-1 — Type model နှင့် annotation

- `Type` ကို အောက်ပါအတိုင်း ချဲ့ရမည်: primitive (`Int`, `Uint`, `Float`,
  `Bool`, `Str`, `Null`), collection (`List<T>`, `Tuple<...>`, `Set<T>`,
  `Dict<K, V>`, `Table`), `Dynamic`, `Option<T>`, `Result<T, E>`, function type,
  user-defined type (class/enum)။
- Variable, function parameter, function return နှင့် class field များတွင်
  optional type annotation ရေးနိုင်ရမည်။ မြန်မာ syntax နှင့် `eng` syntax
  နှစ်မျိုးလုံး တူညီသော `Type` ကို ရပေးရမည်။
- Annotation မပါလျှင် ယခုလို inference ကို ဆက်ထားမည်။ type မ ရှိသော
  program များ မ ပျက်ရ။
- Function return type ကို explicit ရေးထားလျှင် body ၏ return path အားလုံး
  ကို စစ်ရမည်။

**အခြေအနေ: ပြီး (TS-1).**

- `src/types/mod.rs`: `Type` ကို recursive model ဖြစ်အောင် ချဲ့ပြီး
  `List<T>`, `Tuple<...>`, `Dict<K,V>`, `Set<T>`, `Table`, `Func(params) -> ret`,
  `Option<T>`, `Result<T,E>`, `Dynamic`, `Named(String)` ထည့်သည်။
  `Type::parse` နှင့် `name_mm`/`name_en` က generic type ကို နှစ်ဘာသာလုံး
  ဖတ်/ပြန်ရေးနိုင်သည်။
- `src/frontend/parser/ty.rs`: token များမှ type annotation ကို parse လုပ်သည်။
- AST/HIR: variable (`annotation`), function (`param_types`, `return_type`),
  class constructor (`param_types`), lambda (`param_types`) များတွင် optional
  annotation သိမ်းသည်။
- Syntax: `x : list<int> = [1, 2];`, `xs သည် list<int> [1, 2] ဖြစ်၏။`,
  `fn add(a : int, b : int) -> int { ... }`,
  `အလုပ် add(a : ကိန်းပြည့်) -> int သည် ... ပြီး။`,
  `ပုံသေ Point(x : float, y : int) သည် ... ပြီး။`။
- `int`/`float`/`str`/`bool` ၏ ယခင် run-time `E103` စည်းကမ်းကို မ ပြောင်းရ။
  အခြား annotation များကို ယခု မှတ်သားရုံသာ လုပ်ပြီး TS-2 ၌ စစ်မည်။
  `x : number = 1;` သည် ယခင် `E101` အတိုင်း ဆက်ငြင်းသည်။
- စစ်ဆေးမှု: `types::tests` ၇ ခု၊ parser test ၂ ခု (valid/invalid),
  fixture `tests/fixtures/type_annotations.akk` နှင့် CLI case တစ်ခု။
  `cargo test --bin akk` 265 passed; `cargo test --test cli` 9 passed။

### TS-2 — Type checker နှင့် error code

- `src/types/check.rs` တွင် type checker အသစ်တစ်ခု ရေးမည်။ AST/HIR ပေါ်တွင်
  variable type, expression type, operator, builtin argument, function arity,
  return type နှင့် collection element type ကို စစ်မည်။
- Type error များအတွက် code အသစ် သတ်မှတ်မည်: `E181` type mismatch,
  `E182` wrong type/arity for operator or builtin, `E183` return mismatch,
  `E184` non-exhaustive pattern (pattern matching အပိုင်းနှင့် အတူ)။
- စာသားများကို မြန်မာလိုင်းနံပါတ်ဖြင့် `E###: ...` ပုံစံဖြင့် ရေးမည်။
  Code တိုင်းကို `diagnostics::codes::ALL` တွင် မှတ်ရမည်။
- Unannotated code အတွက် ယခု `E177` ငြင်းဆိုမှုနှင့် run-time `E0xx`
  အပြုအမူကို မ ပြောင်းရ။ Type checker သည် annotated code အတွက်သာ
  စည်းကမ်း တင်းမည်။

**အခြေအနေ: ပြီးစီး (TS-2 complete).**

- Builtin signature/arity checks, annotated function calls, and collection
  element checks ထည့်သည်။

- `src/types/check.rs`: permissive AST type checker integrated into
  `build_source_with_libraries`; `E181`–`E183` registered; primitive annotations
  keep runtime `E103`; duplicate match arms removed; builtin calls return
  `Dynamic`.

**စစ်ဆေးမှု:** မှားသော type assignment, operator, builtin, return path တို့အတွက်
error fixture; error မဟုတ်သော dynamic case များ အောင်ခြင်း။

### TS-3 — Generic နှင့် union type

**အခြေအနေ: ပြီးစီး (TS-3 core).**

- `Type::Union` နှင့် `A | B` parse (lexer `|`, `src/frontend/parser/ty.rs`,
  `Type::parse`) ထည့်သည်; `compatible` တွင် union ကို ကိုင်တွယ်သည်။
- Generic function type parameter (`fn id<T>(x : T) -> T`) parse နှင့်
  call site argument type မှ type parameter ကို ရှာပြီး concrete type အဖြစ် သတ်မှတ်သည်။
- Monomorphization: `src/types/check.rs` (`check_and_monomorphize`) သည်
  call site တစ်ခုစီ၏ concrete type အလိုက် generic function ကို မိတ္တူပွား
  (specialized function `name#monoN`) လုပ်ပြီး call name ကို ပြန်ရေးသည်။
  Specialized function များတွင် concrete param/return type ရှိသဖြင့်
  native backend (`src/backend/mod.rs`) က type တစ်မျိုးစီအတွက် သီးခြား
  routine ထုတ်သည်။ Recursive generic call ကိုလည်း ကိုင်တွယ်သည်။
- Union narrowing: `if (x သည် ကိန်း)` သို့မဟုတ် `x is int` type check
  ပြီးနောက် truthy branch တွင် ကိုက်သည့် member များ၊ else branch တွင်
  ကျန်သည့် member များသာ ကျန်သည်။ `x != null` / `x == null` ဖြင့်
  null ပါသော union ကို ကျဉ်းစေသည်။
- `map`/`filter`/`reduce` ကို typed `List<T>` ဖြင့် အထူး element type
  စစ်ဆေးခြင်းကို မ ထည့်ရသေးပါ။

- `List<T>`, `Dict<K, V>`, `Option<T>`, `Result<T, E>` ကို generic type
  အဖြစ် ကိုင်တွယ်မည်။
- Generic function (`fn id<T>(x: T) -> T`) ကို call site ၏ concrete type
  အလိုက် monomorphize လုပ်မည်။ Backend က type တစ်မျိုးစီအတွက် သီးခြား
  routine ထုတ်မည်။
- `A | B` union type ကို ထည့်မည်။ Union ကို စစ်ပြီး pattern/narrowing ဖြင့်
  ကျဉ်းလျှင် ထို branch အတွင်း concrete type ဖြစ်မည်။
- Dynamic collection နှင့် generic collection နှစ်မျိုးလုံး ဆက်အလုပ်လုပ်ရမည်။

**စစ်ဆေးမှု:** `map`/`filter`/`reduce` ကို typed `List<T>` နှင့် ခေါ်ခြင်း;
generic function call site နှစ်မျိုး; union narrowing; native suite တွင်
output တူခြင်း။

### TS-4 — Null safety နှင့် flow narrowing

**အခြေအနေ: ပြီးစီး (TS-4 core).**

- `if` ၏ else branch တွင် null narrowing အပြန်အလှန် လုပ်သည်။
- `T?` nullable shorthand parse လုပ်သည် (`src/frontend/parser/ty.rs`)။
- `src/types/check.rs`: `if`/`while` တွင် null comparison ပြီးနောက် branch အတွင်း
  narrowing; Option value ကို မ စစ်ဘဲ arithmetic/field read/function argument
  အဖြစ် သုံးလျှင် `E181`။
- `&&` truthy branch နှင့် `||` falsy branch တွင် atom တစ်ခုစီကို narrow
  လုပ်သည်။ `if (x == null) { return; }` ကဲ့သို့ branch က ထွက်သွားလျှင်
  နောက်ကျန် block တွင် ပြန်မဖြစ်တော့သည့် condition ကို narrow လုပ်သည်။
- Option/Result ကို မ စစ်ဘဲ function argument အဖြစ် ပေးလျှင် `E181`
  (ယခင် `E182` အစား); unary minus နှင့် arithmetic တွင်လည်း `E181`။
- `Result<T, E>`: `result<T, E>` ပြန်သည့် function တွင် ပုံမှန် return ကို `T`
  နှင့် `E183` စစ်သည်; `throw`/`raise` payload ကို `E` နှင့် `E181` စစ်သည်;
  catch variable ကို `E` (သို့မဟုတ် `str`) အဖြစ် သတ်မှတ်သည်။ Result ကို
  မ စစ်ဘဲ arithmetic/field/argument တွင် သုံးလျှင် `E181`။ `?` operator
  ကို မ ထည့်ရသေးပါ။

- `Option<T>` နှင့် nullable shorthand (`T?`) ကို သတ်မှတ်မည်။
- `x != null`, `x == null`, `x သည် null` စသည့် စစ်ချက်ပြီးနောက် branch
  အတွင်း `x` ကို non-null အဖြစ် narrow လုပ်မည်။
- Nullable value ကို မ စစ်ဘဲ arithmetic/field read/function argument အဖြစ်
  သုံးလျှင် `E181` ဖြင့် build အချိန်တွင် ငြင်းမည်။
- `Result<T, E>` ကို error handling နှင့် ချိတ်မည်; `?` operator ကို
  နောက်အဆင့်တွင် ထည့်နိုင်သည်။

**စစ်ဆေးမှု:** `if (x != null)` narrowing; မ စစ်သော nullable use error;
`null` run-time behavior ယခင်အတိုင်း ဆက်ရှိခြင်း။

### TS-5 — `E177` ငြင်းဆိုမှု လျှော့ချခြင်း

**အခြေအနေ: ပြီးစီး (TS-5 core).**

- `src/backend/x86_64/mod.rs`: binding/temp/parameter တွင် kind နှစ်မျိုး
  တွေ့လျှင် `Kind::Dynamic` သို့ widen လုပ်သည်; dynamic parameter အတွက်
  call site တွင် argument ကို ၎င်း၏ tag ဖြင့် `{ tag, word }` pair ဖြစ်
  box လုပ်သည်။ Function value variable သည် တူညီသော arity/captures/result
  ရှိသော routine နှစ်ခုကို run-time dispatch လုပ်နိုင်သည်။
- `src/backend/x86_64/gen.rs`, `sel.rs`: dynamic dest/binding သို့ static
  value သိမ်းလျှင် `rt_pair_make` ဖြင့် box လုပ်ခြင်း; dynamic return
  box လုပ်ခြင်း; `min`/`max` တွင် dynamic argument ၏ tag ကို run time တွင်
  စစ်၍ မကိန်းဖြစ်လျှင် `E110` ကို ဆက်သုံးခြင်း။
- `tests/fixtures/collections.akk`, `remaining_forms.akk` သည် ယခု
  parity `match` ဖြစ်သည်; native fixtures `dynamic_bindings.akk`,
  `remaining_forms.akk` နှင့် `CASES` entry များ ထည့်သည်။

TS-1 မှ TS-4 ပြီးလျှင် အောက်ပါ ယခင် ငြင်းဆိုမှုများကို ဖြေရှင်းမည်:

1. Function parameter တစ်ခုကို call site နှစ်မျိုးက shape နှစ်မျိုးပေးခြင်း —
   generic/union ဖြင့် လက်ခံမည်။
2. Fixed-kind binding ထဲသို့ dynamic value ရေးခြင်း — binding ၏ type ကို
   `Dynamic`/union ဟု သတ်မှတ်နိုင်လျှင် လက်ခံမည်။
3. Function value နှစ်ခု သိမ်းထားသော variable — function type checking ဖြင့်
   run-time dispatch လုပ်နိုင်မည်။
4. `min`/`max` ကဲ့သို့ builtin များတွင် dynamic argument — type သိလျှင်
   specialized path သုံးမည်; မ သိလျှင် ယခု run-time `E110` ကို ဆက်သုံးမည်။

**စစ်ဆေးမှု:** ယခင် `REFUSED` ထဲမှ ဖယ်ရမည့် case တိုင်းအတွက်
အပြုသဘော fixture နှင့် `tests/native/main.rs` `CASES` entry ထည့်ရမည်။

---

## အပိုင်း ၂ — Pattern matching

**ပြဿနာ:** ယခု `switch` သည် value နှင့် case ကို `==` ဖြင့် နှိုင်းယှဉ်ရုံသာ
လုပ်သည်။ Enum/tagged union, destructuring, guard နှင့် exhaustiveness စစ်ခြင်း
မ ရှိသေးပါ။ type safety နှင့် တွဲသုံးရန် pattern matching လိုသည်။

### PM-1 — Enum / tagged union

**အခြေအနေ: ပြီးစီး (PM-1 core).**

- မြန်မာ keyword နှင့် `eng` keyword နှစ်မျိုးဖြင့် enum/tagged union
  ကြေညာနိုင်ရမည်။ variant တစ်ခုစီတွင် payload type များ ရှိနိုင်မည်။
  Syntax: `enum Shape { Circle(float), Rect(float, float) }` နှင့်
  `အမျိုးအစားခွဲ Color သည် Red, Green ပြီး။`။
- Enum value သည် type checker တွင် concrete type ဖြစ်မည်။ Variant ကို
  field/constructor အနေနှင့် ခေါ်နိုင်မည် — `Color.Red`, `Shape.Circle(2.5)`။
- `Option<T>` နှင့် `Result<T, E>` ကို built-in enum အဖြစ် တည်ဆောက်မည် —
  `Option.Some(v)`, `Option.None`, `Result.Ok(v)`, `Result.Err(e)`။
- Class နှင့် enum ကို သီးခြား ထားမည်; class inheritance ကို ဤအဆင့်တွင်
  မ လုပ်ပါ။
- `src/frontend/ast/stmt.rs`: `Stmt::EnumDef`, `EnumVariant`။
- `src/frontend/parser/class.rs`, `ty.rs`: enum declaration parser နှစ်မျိုး၊
  class/enum အမည်ကို type annotation တွင် သိရန် prepass။
- `src/types/check.rs`: enum table; variant payload arity/type စစ်ခြင်း
  (`E182`/`E181`); `Option`/`Result` constructor type inference။
- `src/ir/hir.rs`, `lower.rs`, `dump.rs`: `HirExpr::EnumCtor`; enum value ကို
  class = enum အမည်၊ field `variant` = variant အမည်၊ `arg0`, `arg1`, ... =
  payload များအဖြစ် object ဖြင့် ကိုင်တွယ်သည်။ Existing object runtime
  ကို ပြန်သုံးသဖြင့် print/field/store/parameter အားလုံး အလုပ်လုပ်သည်။
- Tests: `enum_payload_types_are_checked`, `option_and_result_constructors_are_typed`,
  `enums_parse_in_eng_and_myanmar_spellings`; native fixture `enums.akk`။
  `cargo test --bin akk` 301 passed; `--test cli` 11; `--test build` 42;
  `--test parity` 3; native `built_programs_match_the_interpreter` 1 passed။

**စစ်ဆေးမှု:** enum declaration, variant construction, type error (မှားသော
payload), native output fixture များ။

### PM-2 — Match syntax နှင့် pattern များ (ပြီးစီး)

- ယခု `ရွေးရန်` (switch) ကို တိုးချဲ့၍ pattern matching ကို ထောက်ပံ့မည်။
  `eng` တွင် `match` ကို အသုံးပြုမည်။ ယခင် equality switch များ
  မ ပျက်ရ။
- Pattern များ: literal, wildcard `_`, variable binding, enum variant
  (`Result.Ok(v)`), tuple/list destructuring (`[a, b]`), or-pattern (`a | b`),
  နှင့် guard (`if <condition>` / `(<condition>) ဖြစ်ရင်`)။
- Match ကို statement နှင့် expression နှစ်မျိုးလုံး သုံးနိုင်မည်။ Expression
  ဖြစ်လျှင် arm အားလုံး၏ result type တူညီရမည်။
- Value ကို တစ်ကြိမ်သာ evaluate လုပ်မည်။ Arm များကို အပေါ်မှ အောက်သို့
  စစ်ပြီး ပထမ ကိုက်သည့် arm ကိုသာ run မည်။

**စစ်ဆေးမှု:** literal/enum/destructure/guard/or-pattern fixture များ;
side effect များသော subject ကို တစ်ကြိမ်သာ ခေါ်ကြောင်း စစ်ခြင်း။

### PM-3 — Exhaustiveness နှင့် reachability (ပြီးစီး)

- Enum, bool, `Option<T>` အတွက် arm များ အားလုံး ပြည့်စုံမှုကို စစ်မည်။
  မ ပြည့်စုံလျှင် `E184` ဖြင့် build အချိန်တွင် ငြင်းမည်။
- Guard ပါသော arm သည် exhaustiveness အတွက် အားမကိုးရ။ ထို့ကြောင့်
  နောက်တွင် မ ကိုက်နိုင်သည့် wildcard/arm လိုနိုင်သည်။
- ပထမ arm က ဖမ်းပြီးသား pattern ကို နောက်က ထပ်စစ်လျှင် `W010`
  (unreachable pattern) warning ထုတ်မည်။
- Warning သည် ယခု `W009` ကဲ့သို့ program မ run မီ ပြပြီး ဆက်လက် run မည်။

**စစ်ဆေးမှု:** missing arm error, exhaustive enum/bool/Option, guard case,
unreachable warning pair။

### PM-4 — Lowering နှင့် native codegen (ပြီးစီး)

- Parser က pattern ကို AST node အဖြစ် သိမ်းမည်။ Lowering က decision tree
  (tag/variant compare -> payload extract -> guard -> body) အဖြစ် MIR သို့
  ချမည်။
- Destructuring သည် value ကို တစ်ကြိမ်သာ evaluate လုပ်မည်။ မ ကိုက်လျှင်
  နောက် arm သို့ ဆက်သွားမည်။
- Native backend သည် enum value ကို tag + payload object/word အဖြစ်
  ကိုင်တွယ်မည်။ Dynamic fallback လိုအပ်လျှင် run-time type check လုပ်မည်။
- Pattern match အတွင်း fail ဖြစ်လျှင် ရှိပြီးသား `raise`/`try` လမ်းကြောင်း
  နှင့် ကိုက်ညီအောင် `E176`/`E177` မ ထုတ်ရ။

**စစ်ဆေးမှု:** optimized/unoptimized native fixture များ; `--test native`,
`--test parity`, `--bin akk` အောင်ခြင်း။

---

## အပိုင်း ၃ — Tooling

**ပြဿနာ:** ဘာသာစကား feature ရှိသော်လည်း formatter, linter, test runner,
editor support မ ရှိသေးပါ။ ဤအပိုင်းသည် အသုံးပြုသူ နေ့စဉ်ရေးသားမှုကို
မြန်ဆန်စေမည်။

### T-1 — `akk fmt`

**အခြေအနေ: စတင်ပြီး (initial T-1).**

- `akk fmt <file> [--check]` command ထည့်သည် (`src/cli/fmt.rs`); parse မ ရလျှင် error; file ကို normalize လုပ်ပြီး ပြန်ရေးသည်; `--check` ဖြင့် exit 1။

- Style ကို တစ်မျိုးတည်း သတ်မှတ်မည်: indent အရေအတွက်, statement တစ်ကြောင်း
  နေရာ, block `ပြီး။` နှင့် terminator နေရာ, comment ထိန်းသိမ်းခြင်း။
- Formatter သည် parse လုပ်နိုင်သော code ကိုသာ ပြင်မည်; parse မ ရလျှင်
  error ပြမည်။
- `--check` ဖြင့် မပြင်ဘဲ မ ကိုက်သည့် file ရှိလျှင် exit 1 ဖြင့် အဆုံးသတ်မည်။
- Format လုပ်ပြီး ပြန် format လုပ်လျှင် ထပ်မ ပြောင်းရ (idempotent)။
- Formatter သည် semantics ကို မ ပြောင်းရ; fixture များ run ရလျှင် output
  တူရမည်။

**စစ်ဆေးမှု:** snapshot fixture များ; idempotence test; `--check` test;
format လုပ်ပြီး ယခင် test suite အောင်ခြင်း။

### T-2 — `akk lint`

**အခြေအနေ: ပြီးစီး (T-2 complete).**

- `src/cli/lint.rs`: import များကို `LibraryLoader` ဖြင့် ဖြေရှင်းပြီး
  imported script/package များကိုလည်း စစ်သည်; library warning များကို
  မိမိ file prefix ဖြင့် ပြသည်; program warning ကို `file:` prefix ဖြင့်
  ပြသည်; `--deny` ဖြင့် exit 1။

- `akk lint <file> [--deny]` command ထည့်သည် (`src/cli/lint.rs`);
  `file:line: Wxxx message` ပုံစံ ပြသည်; `--deny` ဖြင့် exit 1။

- `sema::warnings` ၏ `W001`–`W009` ကို ဆက်သုံးမည်။ အသစ် `W010`+
  warning များအတွက် pass ကို ချဲ့မည်။
- Output သည် `file:line: Wxxx message` ပုံစံဖြင့် ဖတ်ရလွယ်ရမည်။
- `akk lint` သည် default တွင် warning ကို ပြပြီး exit 0 ဖြင့် ဆုံးမည်။
  `--deny` ပေးလျှင် warning ကို exit 1 အဖြစ် သတ်မှတ်မည်။
- Warning များသည် compile/run ရလဒ်ကို မ ပြောင်းရ။

**စစ်ဆေးမှု:** unused variable/import/function/empty branch warning
fixture; `--deny` exit code; library file prefix (`Tools.akk: W001 ...`)။

### T-3 — `akk test`

**အခြေအနေ: ပြီးစီး (T-3).**

- `akk test [dir] [--filter <name>]` command ထည့်သည် (`src/cli/test.rs`);
  `*.test.akk` ဖိုင်များကို ဖွင့်ပြီး pass/fail ပြသည်။

- Test file convention ကို သတ်မှတ်မည်: `*.test.akk` (သို့မဟုတ် `tests/`
  အောက်ရှိ `.test.akk`) ကို ရှာပြီး run မည်။
- `expect_eq(actual, expected)`, `expect_true(cond)`,
  `expect_error(fn, code)` ကဲ့သို့ test helper များကို core သို့မဟုတ်
  test runner ဘက်မှ ပံ့ပိုးမည်။
- Test တစ်ခုချင်းစီ၏ pass/fail ကို ပြပြီး အဆုံးတွင် summary နှင့်
  exit code (pass=0, fail=1) ပေးမည်။
- `--filter <name>` ဖြင့် test အမည်အလိုက် ရွေးနိုင်မည်။
- Test runner သည် `akk build` နှင့် native code ကို အသုံးပြုမည်; interpreter
  မ ရှိသဖြင့် test များသည် compiled program ဖြင့် run မည်။

**စစ်ဆေးမှု:** passing/failing/error test fixture များ; filter; exit code;
summary format။

### T-4 — LSP (`akk lsp`) [initial]

- `akk lsp` command added (`src/cli/lsp.rs`): stdio JSON-RPC, document sync,
  diagnostics from lexer/parser/type checker, hover/definition/completion stubs.

- `akk lsp` command ကို ထည့်မည်။ Transport သည် stdio JSON-RPC ဖြစ်မည်။
- ပထမဆုံး ထောက်ပံ့မည့် feature များ:
  - parse/type/warning diagnostic များ editor သို့ ပို့ခြင်း
  - hover တွင် variable/function ၏ type ပြခြင်း
  - go-to-definition (variable/function/class)
  - completion အခြေခံ (keyword, local symbol, member)
- Parser/type checker/warning pass ကို ပြန်သုံးမည်; editor-specific logic ကို
  `src/cli/lsp.rs` တွင် သီးခြားထားမည်။
- LSP server သည် file များကို မ ပြင်ရ; request များကို အစဉ်လိုက် ဖြေမည်။

**စစ်ဆေးမှု:** JSON-RPC initialize/didOpen/diagnostic/hover/definition
round-trip test; မ မှန်သော JSON အတွက် server မ crash ခြင်း။

### T-5 — Runtime stack trace နှင့် debug info [initial]

- Run-time error တွင် `function <name>` နှင့် လိုင်းနံပါတ်များ ပါသော
  stack trace ကို ရွေးချယ်နိုင်စေမည် (`--stacktrace` သို့မဟုတ် default
  brief format)။
- MIR/HIR instruction တစ်ခုစီတွင် function index နှင့် line ကို သိမ်းမည်။
- Frame unwinding လမ်းကြောင်းကို ရှိပြီးသား `try`/`return`/`break`
  target များနှင့် ကိုက်ညီအောင် လုပ်မည်။
- Stack trace သည် `try/catch` ဖမ်းသည့် error ကို မ ပြောင်းရ။

**စစ်ဆေးမှု:** nested function error fixture; catch လုပ်သော error;
Windows/Linux output format တူခြင်း။

---

## အဆင့်လိုက် လုပ်ရမည့် အစီအစဉ်

| အဆင့် | အလုပ် | အတိုင်းအတာ | မှီခို | ပြီးကြောင်း သတ်မှတ်ချက် |
|---|---|---|---|---|
| 1 | TS-1 type model + annotation | အလယ် | — | typed/untyped fixture အောင် |
| 2 | TS-2 type checker + `E181`–`E183` | ကြီး | TS-1 | error/positive fixture အောင် |
| 3 | TS-4 null/flow narrowing | အလယ် | TS-2 | nullable fixture အောင် |
| 4 | TS-3 generic + union | ကြီး | TS-2 | monomorphized native fixture အောင် |
| 5 | TS-5 `E177` gap ဖြေရှင်းခြင်း | အလယ် | TS-3, TS-4 | `REFUSED` မှ case ဖယ်ပြီး fixture အောင် |
| 6 | PM-1 enum/Option/Result | အလယ် | TS-1 | **ပြီး** — enum native fixture အောင် |
| 7 | PM-2 match + pattern | ကြီး | PM-1 | pattern fixture အောင် |
| 8 | PM-3 exhaustiveness + `W010` | အလယ် | PM-2 | error/warning fixture အောင် |
| 9 | PM-4 lowering/codegen | ကြီး | PM-2 | native/parity suite အောင် |
| 10 | T-1 `akk fmt` | အလယ် | — | idempotence + `--check` အောင် |
| 11 | T-2 `akk lint` | သေး | — | warning fixture + `--deny` အောင် |
| 12 | T-3 `akk test` | အလယ် | — | pass/fail/filter fixture အောင် |
| 13 | T-4 `akk lsp` | ကြီး | TS-2, PM-3 | JSON-RPC round-trip အောင် |
| 14 | T-5 stack trace/debug info | အလယ် | TS-2, PM-4 | nested error fixture အောင် |

## စစ်ဆေးမှု မူဝါဒ

- Step တစ်ခုစီအတွက် `cargo test --bin akk` နှင့် သက်ဆိုင်ရာ
  `--test cli`, `--test build`, `--test parity` ကို run မည်။
- Native codegen ပြောင်းလျှင် `cargo test --test native` ကို run မည်
  (အချိန်ကြာသဖြင့် background ဖြင့် run ၍ log ကို စောင့်ကြည့်မည်)။
- Error code အသစ်တိုင်း `diagnostics::codes::ALL` တွင် ထည့်ပြီး registry
  test အောင်ရမည်။
- ယခု 260 unit tests နှင့် 9 CLI tests ကို မ ချိုးရ။
- Feature တစ်ခုပြီးတိုင်း `Step.md` တွင် ရလဒ်ကို မှတ်ပြီး `README.md`,
  `CHANGELOG.md` ကို sync လုပ်မည်။

## ဆုံးဖြတ်ရန် ကျန်သော မေးခွန်းများ

1. ~~မြန်မာ type annotation ၏ တိကျသော syntax~~ — TS-1 တွင် ဆုံးဖြတ်ပြီး:
   `x : ကိန်းပြည့် = 10;` နှင့် `x သည် ကိန်းပြည့် 10 ဖြစ်၏။` နှစ်မျိုးလုံး
   လက်ခံသည်။ Function/class parameter များတွင် `: <type>` သုံးသည်။
2. Enum နှင့် match အတွက် မြန်မာ keyword များ; `ရွေးရန်` ကို တိုးချဲ့မညလား
   သို့မဟုတ် keyword အသစ် ထည့်မညလား။
3. Type annotation မ ပါသော code တွင် type checker က မည်မျှ တင်းကျပ်မည်နည်း
   — ယခု dynamic အပြုအမူကို မ ချိုးရန် default ကို permissive ထားမည်။
4. `Result<T, E>` ကို built-in enum ဖြစ်စေ၊ library type ဖြစ်စေ ရွေးချယ်ခြင်း။
