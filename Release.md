# Akkhara `v3.1.18` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၃၀
**အထူးအဆင့် (tag):** `v3.1.18`

ဤဗားရှင်းသည် native backend ၏ dynamic collection, class method နှင့်
wrong-kind builtin/comparison/arity လမ်းများကို ဆက်လက်ပြီးစီးသည်။
Program များသည် compile refusal `E177` အစား value model ၏ canonical
`E0xx` ကို run time တွင် ပစ်၍ `try`/`catch` ဖြင့် ဖမ်းနိုင်သည်။

## ၁။ ဗားရှင်း

| နေရာ | ယခင် | အခု |
| --- | --- | --- |
| `Cargo.toml` / `Cargo.lock` | `3.1.17` | `3.1.18` |
| `akk --version` | `akk 3.1.17` | `akk 3.1.18` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ Dynamic collection နှင့် class method

- Dynamic base နှင့် dynamic key ပါသော store (nested write အပါအဝင်) သည်
  key ကို tag ဖြင့် ကိုင်တွယ်သည် — text key သည် dict ထဲ သိမ်းသည်၊
  int နှင့် အပြည့် float သည် sequence/set နေရာ ဖြစ်သည်၊ အခြား tag သည်
  dict အတွက် `E185`၊ sequence/set အတွက် `E048` ကို ပစ်သည်။ Error ကို
  ဖမ်းပြီးနောက် base သည် မ ပြောင်းပါ။
- `self` parameter မ ပါသော class method သည် dynamic receiver (ဥပမာ
  list element) မှတစ်ဆင့် compile ဖြစ်သည်; dispatcher က class အမည်ဖြင့်
  call ၏ argument များကို ပို့သည်။ Argument အရေအတွက် မှားလျှင် `E033`
  (ပို့သည့် count ပါ)၊ method မ ရှိသော class အတွက် `E031` ကို ပစ်သည်။

## ၃။ Run-time errors နှင့် catch

- Settled kind မ တူသော value နှစ်ခုကို နှိုင်းယှဉ်လျှင် compile ဖြစ်သည်;
  equality သည် false (`!=` အတွက် true) ဖြေသည်၊ ordering သည် statement
  line နှင့် kind အမည် နှစ်ခုပါ `E042` ကို ပစ်သည်။
- `min`/`max` တွင် settled non-number candidate ပါလျှင် `E110` ကို call
  line နှင့် candidate ၏ kind အမည်ဖြင့် ပစ်သည်; argument အားလုံးကို
  အရင် eval လုပ်သည်။
- `abs`, `floor`, `ceil`, `round` နှင့် `sqrt` တွင် settled non-number
  argument ပါလျှင် `E110` ကို call line နှင့် kind အမည်ဖြင့် ပစ်သည်
  (`null` သည် line မ ပါသော form ကို ဆက်ထားသည်)။
- User function ကို argument အရေအတွက် မှားခေါ်လျှင် `E033` ကို call
  line၊ routine အမည်နှင့် count နှစ်ခုဖြင့် ပစ်သည်; argument များကို
  အရင် eval လုပ်ပြီး default parameter များသည် မှန်သော call ကို ဆက်ဖြည့်သည်။

## ၄။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
| --- | --- | --- |
| `cargo build --bin akk` | အောင် | Windows |
| `cargo test --bin akk` | 304 အောင်၊ 0 ကျ | Windows |
| fixture (`akk`, `akk build`, `--no-opt`) | အောင် | နမူနာ fixture အသစ် ၆ ခု |

## ၅။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- `sum`, `keys`/`values`/`entries`, `reverse`, `trim`/`upper`/`lower`, `join`,
  `contains`, `enumerate`, `find`/`index_of`, `split`, `starts_with`/`ends_with`,
  `replace` နှင့် `input` တို့၏ wrong-kind settled argument များသည် build
  error အဖြစ် ဆက်ရှိပြီး run-time catchable `E110` မဖြစ်သေးပါ။
- Native dict များတွင် non-text key များကို အမှန်တကယ် မ သိမ်းသေးပါ;
  non-text key သည် run-time error ကိုသာ ပစ်သည်။
- Classes/objects ၏ ကျန် path များနှင့် အခြား platform ကန့်သတ်ချက်များ
  ဆက်ကျန်ရှိသည်။

---

# Akkhara `v3.1.17` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၃၀
**အထူးအဆင့် (tag):** `v3.1.17`

ဤဗားရှင်းသည် native backend ၏ wrong-kind run-time errors နှင့် dynamic
collection/operation များကို ဆက်လက်ပြီးစီးသည်။ Program များသည် compile
refusal `E177` အစား value model ၏ canonical `E0xx` ကို run time တွင်
ပစ်၍ `try`/`catch` ဖြင့် ဖမ်းနိုင်သည်။

## ၁။ ဗားရှင်း

| နေရာ | ယခင် | အခု |
| --- | --- | --- |
| `Cargo.toml` / `Cargo.lock` | `3.1.16` | `3.1.17` |
| `akk --version` | `akk 3.1.16` | `akk 3.1.17` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ Run-time errors နှင့် catch

- Settled non-bool condition များ (`int`, `float`, `text`, `list`, `tuple`,
  `set`, `dict`, `function`) သည် `E043` ကို condition လိုင်းနှင့် kind
  အမည်ဖြင့် ပစ်သည်။ `!` နှင့် unary `-` သည် non-bool/non-number အတွက်
  `E043`/`E040` ကို ပစ်သည်။
- Function value နှင့် class constructor/method ကို argument အရေအတွက်
  မှားခေါ်လျှင် `E033` ကို call line၊ routine အမည်နှင့် count နှစ်ခုဖြင့်
  ပစ်သည်; argument များကို မ eval ပါ။
- `push`/`append`, `pop`, `insert`, `remove`, `sort` ၏ ပထမ argument သည်
  variable မ ဟုတ်လျှင် `E110` ကို call line ဖြင့် ပစ်သည်။
- `sort` သည် list element shape အားလုံးကို လက်ခံသည်; စဉ်ရန် မ ရသော
  element များ (bool, object, collection, null, function) အတွက် `E110` ကို
  call line ဖြင့် ပစ်သည်။
- `file.write`/`file.append` သည် value အားလုံးကို display rules ဖြင့်
  ရေးသည်; non-text path သည် `E144`၊ `json.parse` non-text သည် `E129`၊
  route path non-text သည် `E130`၊ `request` URL non-text သည် `E079` ကို
  run time တွင် ပစ်သည်။

## ၃။ Dict နှင့် dynamic collection

- Non-text dict literal key သည် `E185` ကို literal line ဖြင့် ပစ်သည်;
  dict ကို မ တည်ဆောက်ပါ။
- Dict index read/write တွင် non-text key သည် compile ဖြစ်သည်; read သည်
  `E053` (key ၏ `repr` ပါ)၊ write သည် `E185` (key kind အမည်ပါ) ကို
  statement line ဖြင့် ပစ်ပြီး dict ကို မ ပြောင်းပါ။ Run-time key ကို
  tag ဖြင့် ကိုင်တွယ်သည် — text key သည် ပုံမှန် ဖတ်/ရေးသည်, non-text key
  သည် အထက်ပါ error များကို ပစ်သည်။
- `json.get` တွင် non-text key သည် default ကို ပြန်သည်; run-time key ကို
  tag သည် text ဖြစ်မှ ရှာသည်။ `contains`/`in` သည် non-text key အတွက်
  `False` ပြန်သည်။
- Run-time kind သိရသော value ကို list/tuple/set/dict ထဲသို့ သိမ်းလျှင်
  compile ဖြစ်သည်; element သည် value ၏ tag ကို ထိန်းပြီး settled shape
  သည် mixed ဖြစ်သွားသည်။

## ၄။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု | ရလဒ် | မှတ်ချက် |
| --- | --- | --- |
| `cargo build --bin akk` | အောင် | Windows |
| `cargo test --bin akk` | 304 အောင်၊ 0 ကျ | Windows |
| fixture (`akk`, `akk build`, `--no-opt`) | အောင် | နမူနာ fixture အသစ်များ |

## ၅။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- Native dict များတွင် non-text key များကို အမှန်တကယ် မသိမ်းသေးပါ;
  non-text key သည် run-time error ကိုသာ ပစ်သည်။
- Dynamic base နှင့် dynamic key ပါသော nested store သည် ယခင် integer-index
  စစ်ဆေးမှုကို ဆက်တွေ့နိုင်သည်။
- Full non-text dict key storage, classes/objects ၏ ကျန် path များနှင့်
  အခြား platform ကန့်သတ်ချက်များ ဆက်ကျန်ရှိသည်။

---

# Akkhara `v3.1.15` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂၂
**အထူးအဆင့် (tag):** `v3.1.15`

ဤဗားရှင်းသည် `Backend.md` ၏ B-10 (cross-compilation `--target`) နှင့်
B-11 (macOS / Mach-O) ကို ပြီးစီးသည်။ ထို့အပြင် Windows console တွင်
မြန်မာစာ (နှင့် ASCII မ ဟုတ်သော စာသား) ပေါ်ရန် console codepage ကို
UTF-8 သတ်မှတ်ပေးသည်။ Program ၏ run-time အပြုအမူ မ ပြောင်းပါ။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်         | အခု          |
| --------------------------- | ------------ | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.14`     | `3.1.15`     |
| `akk --version`             | `akk 3.1.14` | `akk 3.1.15` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ Cross-compilation `--target` (B-10)

- `akk build` (file နှင့် project နှစ်မျိုးလုံး) တွင် `--target <triple>` နှင့်
  `--target=<triple>` ကို လက်ခံသည်။
- `backend_for(triple)` က triple အလိုက် backend ကို ရွေးသည်; မသိသော triple ကို
  `E177` ဖြင့် ငြင်းပြီး ရနိုင်သော target များကို ပြသည်။
- target မ ကိုက်လျှင် stderr တွင် `Cross-compiled for <triple>; this host
  (<host>) cannot run the result.` ရေးသည်; ဖိုင်ကို ဆက် ရေးသည်။
- executable suffix က target အလိုက် ဖြစ်သည် (`.exe` / မရှိ)။
- Test များ: `tests/cli.rs` တွင် cross-target ELF/MZ test နှင့် unknown-target
  `E177` test ၂ ခု။

## ၃။ macOS / Mach-O (B-11)

- `src/backend/object/macho.rs`: complete `MH_EXECUTE` Mach-O writer
  (`__PAGEZERO`, `__TEXT`, `__DATA`, `LC_LOAD_DYLINKER`, `LC_VERSION_MIN_MACOSX`,
  `LC_MAIN`)။
- `x86_64-apple-darwin` target ကို `backends()` တွင် မှတ်ပုံတင်သည်။
- runtime က Darwin syscall များ (read/write/exit/mmap/gettimeofday/select) ကို
  သုံးသည်။
- Mac တွင် မထောက်ပံ့သေးသော construct များ (`App`, `file`, `request`,
  `server`, HTTP get) ကို `E177` ဖြင့် ငြင်းသည်။
- Windows host တွင် cross-build လုပ်လျှင် valid Mach-O ဖိုင် ထုတ်သည်။
  macOS ပေါ်တွင် run စစ်ခြင်းကို မ လုပ်နိုင်သေးပါ။

## ၄။ Windows console UTF-8

- Windows target တွင် `main` စတင်သည့်အခါ `SetConsoleOutputCP`/`SetConsoleCP`
  ကို 65001 (UTF-8) သတ်မှတ်သည်။
- Linux target တွင် ထို ခေါ်ဆိုမှု မ ပါပါ။
- Output bytes (pipe/file) မ ပြောင်းပါ။

## ၅။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                        | ရလဒ်              | မှတ်ချက် |
| --------------------------------- | ------------------ | -------- |
| `cargo build --bin akk`           | အောင်              | Windows  |
| `cargo test --bin akk`            | 285 အောင်၊ 0 ကျ   | Windows (serial) |
| `cargo test --test cli`           | 11 အောင်၊ 0 ကျ    | Windows  |
| `cargo test --test build`         | 42 အောင်၊ 0 ကျ   | Windows  |
| `akk --version`                   | `akk 3.1.15`       | version test |

## ၆။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- macOS ပေါ်တွင် run စစ်ခြင်း မ လုပ်နိုင်သေးပါ (macOS host/cross tooling လိုသည်)။
- aarch64 backend သည် skeleton သာ ဖြစ်သည်။
- CP-1..CP-6 (FFI, export, embedding) ကို မ စရသေးပါ။

---

# Akkhara `v3.1.14` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂၂
**အထူးအဆင့် (tag):** `v3.1.14`

ဤဗားရှင်းသည် `type_plan.md` ၏ TS-1 (type model နှင့် annotation) နှင့်
`Backend.md` ၏ B-1..B-9 (backend pipeline အသစ်နှင့် target skeleton) ကို
ပြီးစီးသည်။ Program ၏ run-time အပြုအမူ မ ပြောင်းပါ။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်         | အခု          |
| --------------------------- | ------------ | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.13`     | `3.1.14`     |
| `akk --version`             | `akk 3.1.13` | `akk 3.1.14` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ Type model နှင့် annotation (TS-1)

- `src/types/mod.rs`: `Type` ကို recursive model ဖြစ်အောင် ချဲ့သည် —
  primitive (`Int`, `Uint`, `Float`, `Bool`, `Str`, `Null`), `List<T>`,
  `Tuple<...>`, `Set<T>`, `Dict<K,V>`, `Table`, `Func(params) -> ret`,
  `Option<T>`, `Result<T,E>`, `Dynamic`, `Named(String)`။ `Type::parse` နှင့်
  `name_mm`/`name_en` က generic type ကို မြန်မာ/eng နှစ်ဘာသာလုံး ဖတ်/ပြန်ရသည်။
- `src/frontend/parser/ty.rs`: type annotation ကို token များမှ parse လုပ်သည်။
- AST/HIR: variable (`annotation`), function (`param_types`, `return_type`),
  class constructor (`param_types`), lambda (`param_types`) တွင် optional
  annotation သိမ်းသည်။
- Syntax ဥပမာ: `x : list<int> = [1, 2];`,
  `xs သည် list<int> [1, 2] ဖြစ်၏။`,
  `fn add(a : int, b : int) -> int { ... }`,
  `အလုပ် add(a : ကိန်းပြည့်) -> int သည် ... ပြီး။`,
  `ပုံသေ Point(x : float, y : int) သည် ... ပြီး။`။
- `int`/`float`/`str`/`bool` ၏ ယခင် run-time `E103` စည်းကမ်းကို မ ပြောင်းပါ။
  အခြား annotation များကို ယခု မှတ်သားရုံသာ လုပ်ပြီး TS-2 ၌ စစ်မည်။
  `x : number = 1;` သည် ယခင် `E101` အတိုင်း ဆက်ငြင်းသည်။ Type မ ပါသော
  program များ ယခင်အတိုင်း အလုပ်လုပ်သည်။
- Test များ: `types::tests` ၇ ခု၊ parser test ၂ ခု,
  `tests/fixtures/type_annotations.akk` နှင့် CLI case ၁ ခု။

## ၃။ Backend pipeline (B-1..B-9)

Backend ကို module အလိုက် ခွဲပြီး target အလိုက် ရွေးနိုင်အောင် ပြင်သည်။
MIR, raw machine-code encoder နှင့် တိုက်ရိုက် PE/ELF writers ကို ဆက်သုံးသည်;
LLVM သို့မဟုတ် အပြင် assembler/linker မ သုံးပါ။

- **Target triple (B-2):** `TargetTriple { arch, vendor, os, abi }`
  (`src/runtime/mod.rs`)။ Linux x86-64 → `x86_64-unknown-linux-gnu`,
  Windows x86-64 → `x86_64-pc-windows-msvc`။
- **`Backend` trait (B-3):** `name()`, `triple()`, `image()`, `executable()`;
  `backends()` factory နှင့် `host()` ရွေးချယ်မှု။
- **Pass pipeline (B-4):** `Pass` trait (`src/opt/mod.rs`); `finish()` က
  `LowerStrings` → `Analyze` → `Optimize` (`--no-opt` ဖြင့် ကျော်) ကို
  အစဉ်လိုက် run သည်။
- **Instruction selection နှင့် encoding ခွဲခြင်း (B-5):**
  `src/backend/x86_64/inst.rs` တွင် `Inst`/`Code`; `sel.rs` တွင် `compile`;
  `encode.rs` တစ်ခုတည်းသာ byte ရေးသည်။
- **Register allocation ခွဲခြင်း (B-6):** `regalloc.rs` တွင် `RegAlloc`,
  `ARGS` (RDI, RSI, RDX, RCX, R8, R9), `RESULT` (RAX)။ လက်ရှိ fixed-register
  နည်းဗျူဟာကြောင့် `RegAlloc::run` က identity pass ဖြစ်သည်။
- **`ObjectWriter` trait (B-7):** `src/backend/object/mod.rs`;
  `Elf` နှင့် `Pe` က trait ကို အကောင်အထည်ဖော်သည်; `writer(target)`
  factory နှင့် `Backend::executable()` က ၎င်းကို သုံးသည်။
- **`Linker` trait (B-8):** `src/backend/link/mod.rs`; `LinuxLinker`
  (executable bit ပါ) နှင့် `WindowsLinker`; `linker(target)` factory။
- **aarch64 skeleton (B-9):** `src/backend/aarch64/` တွင် `mod.rs`,
  `analyze.rs`, `sel.rs`, `encode.rs` stub များ; `backends()` တွင်
  `aarch64-unknown-linux-gnu` အဖြစ် မှတ်ပုံတင်သည်။ ယခုအချိန်တွင် target ကို
  run မရသေးဘဲ ပရိုဂရမ်တိုင်းကို `E177` ဖြင့် ငြင်းသည်။
- Document: `Backend.md`, `type_plan.md`, `Step.md`, `knowledge.md` တွင်
  အခြေအနေနှင့် နောက်အဆင့် (B-10, TS-2) ကို မှတ်ထားသည်။

## ၄။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                        | ရလဒ်              | မှတ်ချက် |
| --------------------------------- | ------------------ | -------- |
| `cargo build --bin akk`           | အောင်              | Windows  |
| `cargo test --bin akk`            | 279 အောင်၊ 0 ကျ  | Windows; serve socket test သည် တစ်ခါတစ်ရံ parallel run တွင် ကျသည် |
| `cargo test --test cli`           | 9 အောင်၊ 0 ကျ    | Windows  |
| `cargo test --test build`         | 42 အောင်၊ 0 ကျ   | Windows  |
| `cargo test --test native`        | 31 အောင်၊ 0 ကျ   | Windows; B-8 code ဖြင့် run (1031.33 s) |
| `akk --version`                   | `akk 3.1.14`       | version test |

မ ပြန်စစ်သေးသည့် အရာ: WSL Kali tests။

## ၅။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- aarch64 backend သည် skeleton သာ ဖြစ်သည်; ယခု run မ ရပါ။ Cross-compilation
  (`--target`) ကို B-10 တွင် လုပ်မည်။
- Type annotation များကို မှတ်သားရုံသာ လုပ်ပြီး စစ်ဆေးမှုကို TS-2 တွင် လုပ်မည်။
- CP-1..CP-6 (FFI, export, embedding) ကို မ စရသေးပါ။
- Linux `App` ၏ N4-2b widget များနှင့် Linux `https://` ကန့်သတ်ချက်များ
  ယခင်အတိုင်း ကျန်ရှိသည်။

---

# Akkhara `v3.1.13` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂၁
**အထူးအဆင့် (tag):** `v3.1.13`

ဤဗားရှင်းသည် Myanmar if-chain ၏ နောက်ဆက်တွဲ branch များကို `အခြား` /
`သို့မဟုတ်` မလိုဘဲ else-if အဖြစ် လက်ခံသည်။ if ဖွဲ့စည်းပုံ မှားများကို
ပရိုဂရမ် မ run မီ စစ်ပြီး `E097`–`E099` နှင့် `W009` ဖြင့် တင်ပြသည်။
arguments-first ခေါ်ပုံကို library နှင့် class method များအတွက်ပါ
တိုးချဲ့ထားသည်။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်         | အခု          |
| --------------------------- | ------------ | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.12`     | `3.1.13`     |
| `akk --version`             | `akk 3.1.12` | `akk 3.1.13` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ Myanmar if-chain

- `parser::normalize_bare_elif` က ပထမ branch နောက်မှ လာသော
  `(condition) ဖြစ်ရင်` / `(condition) မဖြစ်ရင်` header ကို `အခြား` မလိုဘဲ
  else-if အဖြစ် parse ဖို့ ပြင်ဆင်သည်; `အခြား` / `သို့မဟုတ်` ရှိသော
  ပုံစံလည်း ဆက်အလုပ်လုပ်သည်။
- `မဖြစ်ရင်` တစ်ကြောင်းတည်း (စာကြောင်းတစ်ခုလုံး) သည် else branch ဖြစ်သည်။
  `ပြီး။` က chain ကို ပိတ်သည်။ conditional-value chain, one-line guard,
  switch arm, bracket နှင့် nested block များကို မထိပါ။
- Fixture အသစ်: `tests/fixtures/age_if_chain.akk`,
  `tests/fixtures/age_if_chain_negated.akk`; parity golden files နှင့်
  `tests/parity/expectations.txt` ထဲတွင် `match` အဖြစ် ထည့်သည်။

## ၃။ If-structure စစ်ဆေးမှု (`E097`–`E099`, `W009`)

`parser::check_if_statements` က normalized tokens ပေါ်တွင် `parse` မလုပ်မီ
စစ်သည်။ ပြဿနာအားလုံးကို လိုင်းနံပါတ် အစဉ်အတိုင်း တစ်ကြောင်းလျှင် တစ်ခု
တင်ပြသည်။ လိုင်းနံပါတ်များကို မြန်မာဂဏန်းဖြင့် ရေးသည်။

| ကုဒ် | အခြေအနေ | လိုင်းနံပါတ် |
| --- | --- | --- |
| `E097` | `ဖြစ်ရင်` ရှေ့တွင် condition မရှိပါ | `ဖြစ်ရင်` လိုင်း |
| `E098` | `မဖြစ်ရင်` (else) ရှေ့တွင် condition branch မရှိပါ | else လိုင်း |
| `E099` | `မဖြစ်ရင်` (else) နောက်တွင် branch ထပ်ရှိနေပါသည် | else လိုင်း |
| `W009` | if statement ၏ branch တွင် လုပ်ဆောင်ရန် command မရှိပါ | branch header လိုင်း |

- `E097`–`E099` တွေ့လျှင် ပရိုဂရမ် လုံးဝ မ run ပါ (exit 1)။
- `W009` ကို `sema::warnings` က `IfBranch.line` မှ ထုတ်သည်; warning ကို
  ပြပြီး ပရိုဂရမ် ဆက်လက် run သည် (exit 0)။
- စာသားများကို `src/frontend/parser/error.rs` တွင် `E###: ...` ပုံစံဖြင့်
  ဆောက်သည်။ `diagnostics::codes` registry တွင် `E097`, `E098`, `E099`,
  `W009` ထည့်ထားသည်။
- Test များ: parser unit tests, `sema::warnings` test, codes registry test,
  CLI `if_structure_problems_report_and_control_execution`။

## ၄။ Arguments-first library/class call

ယခင် arguments-first ခေါ်ပုံ `<arg> ကို <fn>။` နှင့်
`<var> အတွက် <arg> ကို <fn>။` အပြင် အောက်ပါ နှစ်ခုကို ထည့်သည်:

- `<arg> ကို <lib or class> ၏ <fn>။`
- `<var> အတွက် <arg> ကို <lib or class> ၏ <fn>။`

၎င်းတို့သည် `<lib or class> ၏ <arg> ကို <fn>။` နှင့် တူသော
`LibCall` / `LibCallAssign` node များကို `lib_call_stmt` ဖြင့် ဆောက်သည်။
ထို့ကြောင့် class method, script library နှင့် built-in library များသည်
ရှိပြီးသား လမ်းကြောင်းအတိုင်း အလုပ်လုပ်သည်။ `ဖော်ပြပါ`၊ `ပြပါ`၊
`မေးပါ`၊ `ရပ်ပါ`၊ `ဆက်ပါ`၊ `လုပ်ပါ`၊ `လုပ်ရန်`, `ပစ်ပါ` ဖြင့် ဆုံးသော
စာကြောင်းများသည် မူလ statement များအဖြစ် ဆက်ရှိသည်။

## ၅။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                        | ရလဒ်              | မှတ်ချက် |
| --------------------------------- | ------------------ | -------- |
| `cargo build --bin akk`           | အောင်              | Windows  |
| `cargo test --bin akk`            | 260 အောင်၊ 0 ကျ  | Windows  |
| `cargo test --test cli`           | 9 အောင်၊ 0 ကျ    | Windows  |
| `cargo test --test parity`        | 3 အောင်၊ 0 ကျ    | Windows  |
| `akk --version`                   | `akk 3.1.13`       | version test |

မ ပြန်စစ်သေးသည့် အရာ: WSL Kali tests နှင့် `cargo test --test native`။

## ၆။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- Linux `App` ၏ N4-2b (`input`, `textarea`, `checkbox`) နှင့် N4-3..N4-5
  widgets များကို Linux တွင် `E177` ဖြင့် ဆဲ ငြင်းသည်။
- Linux တွင် `https://` ကို TLS stack မ ချိတ်သဖြင့် `E177`/`E080`/`E081`
  ဖြင့် ငြင်းသည်။

---

# Akkhara `v3.1.12` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂၀
**အထူးအဆင့် (tag):** `v3.1.12`

ဤဗားရှင်းသည် `plan[NEXT].md` ၏ N4-2 ကို ပြီးစီးသည်။ Linux `App` library သည်
X11 window ပေါ်တွင် label နှင့် button ကို တကယ် ဆွဲသည်။ button ကို click
လုပ်လျှင် callback run သည်။ `App.set` က label စာသားကို ချက်ချင်း ပြောင်းသည်။
N4-1 (window ဖွင့်/ပိတ်) နှင့် N4-2 သာ ပါသည်; `input`/`textarea`/`checkbox` နှင့်
ကျန် `App.*` ကို Linux တွင် `E177` ဖြင့် ဆဲ ငြင်းသည်။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်         | အခု          |
| --------------------------- | ------------ | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.11`     | `3.1.12`     |
| `akk --version`             | `akk 3.1.11` | `akk 3.1.12` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မ ပြောင်းပါ။

## ၂။ `App` (Linux) — N4-2

`src/runtime/app_x11.rs` သည် raw X11 protocol (syscall သာ; libc/libX11 မ ချိတ်)
ဖြင့် အောက်ပါအရာများကို ယခု လုပ်သည်:

- **widget မှတ်တမ်း:** `App.label` နှင့် `App.button` တစ်ခုစီကို record
  (kind, caption, x, y, w, h, callback id, handle) အဖြစ် table တွင် သိမ်းသည်
  (အများဆုံး record ၆၄ ခု)။ width/height ကို 0 ပေးလျှင် label က စာလုံး
  ၈ pixel + 4 (အမြင့် 20)၊ button က 28 pixel အမြင့်ကို ယူသည်။
- **ဆွဲခြင်း:** `App.run` က core font `fixed` နှင့် GC သုံးခု (စာသား အနက်ရောင်၊
  button ကိုယ်ထည် မီးခိုးရောင် `#C8C8C8`၊ နောက်ခံ အဖြူ) ကို ဖွင့်သည်။
  label က ကိုယ့်နေရာကို နောက်ခံဖြင့် ရှင်းပြီး စာသားကို ဆွဲသည်။ button က
  မီးခိုးရောင် ကိုယ်ထည်၊ အနက်ရောင် အနားသတ်နှင့် စာသားကို ဆွဲသည်။
  `Expose` event တိုင်း အားလုံးကို ပြန်ဆွဲသည်။
- **click event:** window က `ExposureMask | ButtonReleaseMask` ကို တောင်းသည်။
  `ButtonRelease` ရောက်လျှင် pointer နေရာကို button များ၏ စတုဂံနှင့် စစ်သည်။
  ကိုက်လျှင် ထို button ၏ build-time callback id ဖြင့် `native_app_click` ကို
  ခေါ်သည်; callback က error တင်လျှင် event loop ရပ်ပြီး `App.run` ပြန်သည်။
  စတုဂံအပြင်ဘက် click က ဘာ callback မ လုပ်ပါ။
- **`App.set`:** label ၏ caption ကို အသစ်ထည့်ပြီး window ပွင့်နေလျှင် ချက်ချင်း
  ပြန်ဆွဲသည် (စာသားအဟောင်း မ ကျန်)။ `App.title` ကို window ပွင့်နေစဉ်
  ခေါ်လျှင် `WM_NAME` ကို အသစ် ပြန်ပို့သည်။
- **`App.close`/`App.run`:** ပိတ်ထားသော window အတွက် `App.run` က X server ကို
  မ ဆက်ဘဲ ချက်ချင်း ပြန်သည် (N4-1 အတိုင်း)။ window မပိတ်လျှင်
  `ClientMessage` (type 33 — `WM_DELETE_WINDOW`) ရောက်သည်အထိ ဖတ်သည်။

Linux တွင် compile သည့် `App` call များ: `screen`, `title`, `label`, `button`,
`set`, `close`, `run`။ `input`, `textarea`, `checkbox`, `get`, `move`, `size`,
`show`, `hide`, `enable`, `disable`, `choice`, `listbox`, `table`, `canvas`,
`image`, `style`, `number`, `color`, `font`, `on_key`, `every`, `message`,
`ask`, `pick_file` တို့ကို `E177` (အမည် + N4-2 ကို ဖော်ပြသော စာသား) ဖြင့်
ငြင်းသည်။

## ၃။ ပြင်ဆင်မှုများ (N4-2 လမ်းတွင် တွေ့ခဲ့သည်)

- `rt_x11_connect` က screen ၏ width/height ကို window ၏ `App.screen` size ပေါ်
  ပြန်ရေးသဖြင့် window သည် 320x200 အစား 800x600 ဖြစ်နေခဲ့သည်; ထို ရေးမှုကို
  ဖယ်သည်။
- GC နှင့် font id များကို `1, 2, 3, 4` ပေးသဖြင့် client ၏ X resource range
  အပြင်တွင် ရှိခဲ့သည်; X server က `BadIDChoice`/`BadGC` ပြန်၍ ဘာ မ ပေါ်ခဲ့ပါ။
  ယခု `rt_x11_new_id` က `base + n*4` (window က `base | 1`) ပေးသည်။
- `ImageText8` က font ကို GC မှ ဖတ်သဖြင့် စာသား GC တွင် `GCFont` ထည့်သည်။
- `tests/app/x11check.py` ၏ `app_click` က button ၏ pixel ကို `XGetImage` ဖြင့်
  စစ်သည် (button `0xC8C8C8`၊ နောက်ခံ `0xFFFFFF`); နောက်အဆင့်များ၏ check များကို
  `skip` ဟု ပြသည်။

## ၄။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                                       | ရလဒ်              | မှတ်ချက်                         |
| ----------------------------------------------- | ------------------ | -------------------------------- |
| `cargo build --bin akk`                         | အောင်              | Windows                          |
| `cargo test --bin akk`                          | 253 အောင်၊ 0 ကျ   | WSL Kali (43.70 s)               |
| `python tests/app/x11check.py`                  | 2/2 အောင်          | WSL Kali + Xvfb :99              |
| `Cargo.toml` / `Cargo.lock`                     | `3.1.12`           | `akk --version` စစ်ချက် ပါသည်  |

`x11check.py` ၏ `window_close` (N4-1) နှင့် `app_click` (N4-2) နှစ်ခုလုံး အောင်သည်။
`app_click` တွင် button pixel က နောက်ခံနှင့် မ တူခြင်း၊ callback က `clicked`
ရိုက်ခြင်း၊ title က `Akkhara App clicked` သို့ ပြောင်းခြင်းကို စစ်သည်။
window တွင် label ၏ စာသား (non-background pixel 321) နှင့် button ၏ စာသား
(pixel 124) ပေါ်ကြောင်းကို pixel ရေတွက်၍ စစ်ခဲ့သည်။

မ ပြန်စစ်ရသေးသည့် အရာ: Windows `cargo test --bin akk`၊ Linux
`cargo test --test native`၊ Windows `tests/app/appcheck.py` (Windows `App`
ကုဒ် မ ပြင်ခဲ့ပါ)။

## ၅။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- Linux `App` တွင် `input`, `textarea`, `checkbox` (နှင့် `get`, `move`, `size`,
  `show`, `hide`, `enable`, `disable`) ကို N4-2b အဖြစ် ကျန်သေးသည်; ယခု
  `E177` ဖြင့် ငြင်းသည်။
- core X font က 8-bit ဖြစ်သဖြင့် စာသားသည် Latin သာ ပေါ်သည်။ မြန်မာစာ
  ပြရန် font လမ်းကြောင်းကို N4-5 တွင် လုပ်ရမည်။
- window တစ်ခုသာ; `DISPLAY` က `:N` (local Unix socket) သာ။
- N4-3 (choice/listbox/table), N4-4 (dialog), N4-5 (canvas/image/style/events)
  ကျန်သည်။

---

# Akkhara `v3.1.11` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂၀
**အထူးအဆင့် (tag):** `v3.1.11`

ဤဗားရှင်းသည် `plan.md` ၏ အဆင့် ၁ မှ ၇D အထိ ပြီးစီးသည်။ Native backend က
ယခင် `E177`/`E176` ဖြင့် ငြင်းခဲ့သည့် အပိုင်းများကို compile လုပ်ပြီး၊
constructor၊ function နှင့် class method တို့၏ argument အရေအတွက်ကို build
အချိန်တွင် စစ်သည်။ ထို့အပြင် `plan[NEXT].md` ၏ N1 (null ကိုင်တွယ်မှု)၊
N2 (App callback capture)၊ N3 (Linux DNS)၊ N4-1 (Linux `App` X11 window
spike) နှင့် N5 (Windows `https` — WinHTTP) တို့ ပါဝင်သည်။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်         | အခု          |
| --------------------------- | ------------ | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.10`     | `3.1.11`     |
| `akk --version`             | `akk 3.1.10` | `akk 3.1.11` |

`src/cli/mod.rs` က `env!("CARGO_PKG_VERSION")` ကို ဖတ်သဖြင့် ကုဒ် မပြောင်းပါ။

## ၂။ Native backend တွင် အသစ် ပံ့ပိုးချက်များ

**တန်ဖိုးပိုင်း:**

- `str` က mixed collection မှ ဖတ်ထားသော dynamic တန်ဖိုးကို လက်ခံသည်
  (`str(xs[0])`)။
- `pin` ကို ပြန်ရေးလျှင် run time တွင် `E104` ကို ပစ်သည် — `catch`
  ဖြင့် ဖမ်းနိုင်ပြီး တန်ဖိုး မပြောင်းပါ။
- `print`/`str` က function value ကို ရေးသည် — အမည်ရှိ function က ၎င်း
  အမည်၊ lambda က `<fn>`။
- mixed collection ကို iterate၊ ဒြပ်စင်များကို `==`/`!=`၊ `pop`/`remove`
  လုပ်နိုင်သည်။
- mixed ဒြပ်စင်များအပေါ် arithmetic၊ ordering၊ `sum`၊ `sort` ကို လက်ခံပြီး
  မ ကိုက်လျှင် value model ၏ `E040`/`E042`/`E110` ကို run time တွင် ပစ်သည်
  (လိုင်း နံပါတ် ပါသည်၊ `catch` ဖြင့် ဖမ်းနိုင်သည်)။
- `null` ပါ arithmetic၊ ordering နှင့် `len(null)` ကို build အချိန် မ ငြင်းတော့ဘဲ
  run time တွင် `E040`/`E042`/`E110` ဖြင့် ပစ်သည်။
- `null` ကို condition အဖြစ် သုံးလျှင် (`if (x)`) build အချိန် မ ငြင်းတော့ဘဲ
  run time တွင် လိုင်း ပါသော `E043` ပစ်သည်; `abs`/`sqrt`/`floor`/`ceil`/
  `round`/`sum` ၏ argument ဖြစ်လျှင် (လိုင်း မ ပါ) `E110` ပစ်သည် —
  နှစ်မျိုးလုံး `catch` ဖမ်းနိုင် (`null_more.akk`, `null_builtin.akk`)။
- `min`/`max` တွင် int နှင့် float ရောနိုင်ပြီ — double အဖြစ် နှိုင်းယှဉ်၍
  အနိုင်ရ argument ၏ မူလ kind အတိုင်း ပြန်သည် (`min(2.0, 2)` က `2.0`)။
- `min(null)`/`max(null)` (literal `null` သို့မဟုတ် `x = null`) ကို build
  အချိန် မ ငြင်းတော့ဘဲ run time တွင် လိုင်း မ ပါသော `E110`
  `<name>() ကိန်း လိုအပ်ပါသည်၊ null ရပါသည်` ပစ်သည်; `catch E110` ဖမ်းနိုင်
  (`null_minmax.akk`, N1-1)။
- mixed collection မှ ဖတ်ထားသော dynamic တန်ဖိုးကို `null` နှင့် `==`/`!=`
  တွင် လက်ခံပြီ — tag `null` ဖြစ်မှ `True`; ordering တွင် `null` ပါလျှင်
  run time ၌ လိုင်း ပါသော `E042` ပစ်သည် (`catch E042` ဖမ်းနိုင်;
  `null_compare_dynamic.akk`, N1-2)။
- `contains` needle၊ `starts_with`၊ `ends_with`၊ `replace` တွင် run-time
  tag သာ ရှိသော တန်ဖိုးကို လက်ခံပြီ — စာသား မ ဖြစ်လျှင် run time တွင်
  `E110` ပစ်သည် (`catch` ဖမ်းနိုင်)။
- `contains` haystack၊ `join` ၏ collection/separator၊ `split` နှင့်
  `enumerate` တွင်လည်း run-time tag သာ ရှိသော တန်ဖိုးကို လက်ခံပြီ — tag
  အလိုက် text/collection/dict ကို ရွေး၍ မ ကိုက်လျှင် `E110`။

**statement နှင့် expression:**

- `<n>[s/m/h] ကို စောင့်ပါ။`၊ function alias၊ HTTP POST statement၊
  `xs[i] += n`။
- `(x သည် <type>)` စစ်ချက်၊ `break <value>` နှင့် loop ကို တန်ဖိုးအဖြစ်
  သုံးခြင်း။
- `map`/`filter`/`reduce` (မြန်မာ `ပြောင်းလဲ`/`စစ်ထုတ်`/`စုစည်း`) — body ကို
  program ထဲ တစ်ကြိမ် ထည့်ပြီး ရှိပြီးသား function-value လမ်းဖြင့် ခေါ်သည်။
- `input`/`မေးပါ။` — stdin မှ တစ်လိုင်း ဖတ်သည်။
- binding ကို ဖမ်းသော lambda — ဖမ်းသည့် တန်ဖိုးကို မိတ္တူ အဖြစ် သိမ်းသည်။
- nested write (`g[0][1] = v`) — index တစ်ခုစီကို တစ်ကြိမ်သာ တွက်သည်။
- constructor အတွင်း `{အတု <field>}` — field မရှိသေးလျှင် `E059`။
- `break`/`continue`/`return` သည် ကျော်မည့် `finally` block များကို အရင်
  လုပ်သည်။

**`request` နှင့် `https`:**

- `request` ၏ URL တွင် ဂဏန်း IPv4 အပြင် host name ကို လက်ခံပြီ —
  Windows runtime က `gethostbyname` ဖြင့် request ပို့သည့်နေရာတွင် resolve သည်
  (`request_name_ok.akk`, `probe_dns.akk`)။ Linux build က host name ကို
  ယခု မ ငြင်းတော့ဘဲ run time တွင် raw syscall resolver ဖြင့် resolve သည် —
  `/etc/hosts` ကို အရင် စစ်၊ `/etc/resolv.conf` မှ ပထမ `nameserver`၊ မ ရှိလျှင်
  `8.8.8.8`/`1.1.1.1`; UDP DNS A query ပို့၍ ပြန်လာသော answer ကို ဖတ်သည်
  (N3)။
- `request.post` ၏ body သည် text မ ဟုတ်လည်း ရပြီ — `str(body)` ၏ စာသား
  (int၊ float၊ bool၊ null၊ dynamic၊ object) အဖြစ် ပို့သည်; collection body က
  `E177` (`request_body_any.akk`, `probe_request.akk`)။
- `request` ၏ URL တွင် `user:pass@` ပါလျှင် `Authorization: Basic …` header
  အဖြစ် ပို့ပြီ — GET/POST နှစ်ခုလုံး (`request_userinfo_ok.akk`)။
- `request` ၏ URL ကို run time တွင် တွက်နိုင်ပြီ (variable၊ `+`) — GET/POST
  နှစ်ခုလုံး; `https://` (run time) က `E080`/`E081`, မ မှန်သော scheme က
  `E079` (`request_dynamic_ok.akk`, `probe_dynamic.akk`)။
- `https://` ကို Windows တွင် ထောက်ပံ့ပြီ — constant နှင့် run-time URL
  နှစ်ခုလုံးကို `winhttp.dll` (WinHTTP) ဖြင့် ပို့သည်။ WinHTTP က server
  certificate ကို system trust store ဖြင့် စစ်သည်; cert-ignore option မ ပါ။
  Linux build က TLS stack မ ချိတ်သဖြင့် constant `https://` ကို `E177`
  (TLS)၊ run-time `https://` ကို `E080`/`E081` ဖြင့် ဆဲ ငြင်းသည်
  (`requestcheck.py`, `request_https`; N5)။

**`server`:**

- `server` ၏ route path ကို run time တွင် တွက်နိုင်ပြီ (variable၊ `+`) — route
  table ကို ပရိုဂရမ်ကိုယ်တိုင် `rt_route_add` ဖြင့် ဆောက်သည်; မ မှန်သော path၊
  ထပ်သော route၊ စာသား မ ဟုတ်သော path ကို registration run သည့်အခါ `E130`
  ပစ်သည် (`server_dynamic_route_ok.akk`, `probe_dynamic.akk`)။

**`App` (Windows):**

- `App` တွင် window တစ်ခုထက်ပို ဖွင့်နိုင်ပြီ — window တစ်ခုစီတွင် ကိုယ်ပိုင်
  handle နှင့် title/widget များ ရှိသည်; `App.run(w)` သည် ပွင့်နေသော window
  အားလုံးကို ပြ၍ `w` ပိတ်သည့်အခါ ပြန်သည်; button callback သည် active
  window ၏ click ကိုသာ run သည် (`probe_windows.akk`, `appcheck.py`)။
- `App.message`၊ `App.ask` နှင့် `App.pick_file` သည် system ၏ dialog များ
  (`MessageBoxW`, `GetOpenFileNameW`) ကို သုံးပြီ (`probe_dialogs.akk`,
  `appcheck.py`); `App.pick_file` သည် cancel တွင် `""` ပြန်သည်။
- `App.choice` (ComboBox)၊ `App.listbox` (ListBox)၊ `App.items` နှင့်
  `App.set_items` ကို ထောက်ပံ့ပြီ — item များသည် စာသား; `get`/`set` က
  ရွေးထားသော item ကို ဖတ်/ရွေးသည်; `set_items` က item များ အစားထိုးပြီး
  ရှိနေသော ရွေးမှုကို ဆက်ထားသည် (`probe_lists.akk`, `appcheck.py`)။
- `App.table`၊ `App.cell` နှင့် `App.set_cell` ကို ထောက်ပံ့ပြီ — table ကို
  `ListBox` လိုင်းများအဖြစ် (header လိုင်း + အတန်းတစ်ခုစီ၊ cell များကို
  ` | ` ဖြင့် ဆက်) ပြသည်; `get(t)`/`set(t, index)` က ရွေးထားသော အတန်းကို
  ဖတ်/ရွေးသည်; `items(t)`/`set_items(t, list)` က အတန်းများကို ဖတ်/အစားထိုးသည်
  (`probe_table.akk`, `appcheck.py`)။
- `App.canvas` (rect/circle/line/text/clear; GDI) နှင့် `App.image` (GDI+
  ဖြင့် ပုံဖတ်/ဆွဲ) ကို ထောက်ပံ့ပြီ — canvas သည် shape ၂၅၆ ခုအထိ မှတ်ပြီး
  `WM_PAINT` တွင် ဆွဲသည်; color သည် နာမည် သို့မဟုတ် `#RGB`/`#RRGGBB` (မ မှန် →
  `E125`); `get(image)`/`set(image, path)` က path စာသားကို ဖတ်/ပြောင်းသည်
  (`probe_canvas.akk`, `probe_canvas_clear.akk`, `probe_image.akk`, `appcheck.py`)။
- `App.number` (widget/text → int/float), `App.color` (fg/bg; `WM_CTLCOLOR*`)
  နှင့် `App.font` (`CreateFontW` + `WM_SETFONT`) ကို ထောက်ပံ့ပြီ
  (`probe_number.akk`, `probe_style.akk`, `appcheck.py`)။
- `App.on_key` (key binding; `WM_KEYDOWN`) နှင့် `App.every` (`SetTimer` +
  `WM_TIMER`) ကို ထောက်ပံ့ပြီ — callback ကို build time တွင် function အတိုင်း
  ချိတ်သည်; key အမည် မ မှန်/ms 0 → `E124` (`probe_events.akk`, `appcheck.py`)။
- App callback function (button၊ `on_key`၊ `every`) များသည် top-level binding
  ကို ဖတ်နိုင်ပြီ — `App.run` က callback တစ်ခုစီ၏ capture descriptor ကို
  လက်ရှိ frame မှ ဆောက်၍ `.data` slot တွင် သိမ်း၊ `native_app_click` က
  `r11` ဖြင့် ပို့သည် (`probe_app.akk`, `probe_events.akk`; N2)။

**`App` (Linux — N4-1 spike):**

- Linux build တွင် `App` ကို ယခု လက်ခံပြီ — raw X11 protocol (syscall သာ;
  libc/libX11 မ ချိတ်) ဖြင့် `src/runtime/app_x11.rs` က ကိုင်တွယ်သည်။
  `App.screen` က size ကို သိမ်း၍ handle သာ လုပ်သည် (X server ကို မ ဆက်သေး);
  `App.title` က title ကို သိမ်း; `App.close` က window ကို ပိတ်ဟု မှတ်သည်။
  `App.run` သည် ပိတ်ထားသော window အတွက် ချက်ချင်း ပြန်သည်; မ ပိတ်လျှင်
  `DISPLAY` (`/proc/self/environ`) မှ `/tmp/.X11-unix/X<n>` သို့ ဆက်၊ setup
  handshake လုပ်၊ `CreateWindow`၊ `ChangeProperty` (`WM_NAME`)၊ `MapWindow`
  ပို့၍ 32-byte event များကို `ClientMessage` (type 33 —
  `WM_DELETE_WINDOW`) မရောက်မချင်း ဖတ်သည်။
- Linux တွင် `App.screen`, `App.title`, `App.label`, `App.button`, `App.set`,
  `App.close` နှင့် `App.run` သာ compile သည်; အခြား `App.*` ကို `E177`
  (အမည် + N4-1 spike) ဖြင့် ငြင်းသည်။ label/button သည် handle သာ လုပ်ပြီး
  မ ဆွဲရ; window တစ်ခုသာ; click/key event မ ရ (N4-2…N4-5 ကျန်)။
  `tests/app/x11check.py window_close` က Xvfb အောက်တွင် အောင်။

## ၃။ Argument အရေအတွက်ကို build အချိန်တွင် စစ်ခြင်း

| ခေါ်ပုံ                 | မှားလျှင် စာသား                                                                         |
| ----------------------- | --------------------------------------------------------------------------------------- |
| `P(1, 2)` (constructor) | ``a call to the constructor `P` with 2 argument(s) (it takes 1)``                       |
| `add(1)` (function)     | ``a call to `add` with 1 argument(s) (it takes 2)``                                     |
| `Point.twice(p, 9)`     | ``a call to `Point.twice` with 2 argument(s) (it takes 1)``                             |
| `p.twice(9)` (object)   | ``a call to `Point.twice` with 2 argument(s) (it takes 1)``                             |
| class မသိ (`q.twice()`) | ``the class of `q` is not known at build time; call the method through its class name`` |
| method မရှိ             | ``the class `Point`has no method`area```                                                |

- အားလုံးသည် `E177` ဖြစ်ပြီး executable မ ရေးပါ။
- default parameter ရှိသော function ကို လိုအပ်သည့် အရေအတွက် အောက် ခေါ်လျှင်
  `at least R, at most N` ဖြင့် ငြင်းသည်။
- default တန်ဖိုးကို named call တွင် callee frame ထဲ ဖြည့်သဖြင့်
  `fn f(a, b = a + 1, c = b * 2)` က `f(1)` တွင် `[1, 2, 4]` ပြန်သည်။

## ၄။ ပြင်ဆင်မှုများ

- App callback (button၊ `on_key`၊ `every`) ထဲက top-level binding ဖတ်လျှင်
  capture descriptor မ ပါသဖြင့် access violation ဖြစ်ခဲ့သည်; `App.run` က
  capture descriptor ဆောက်၍ `r11` ဖြင့် ပို့သည် (N2)။
- Linux `f += xs[i]` compound assignment တွင် dynamic float ကို မှားသော
  helper (`movq_gpr_xmm`) ဖြင့် ကူးသဖြင့် stale XMM1 ရခဲ့သည်; `movq_xmm_gpr`
  ဟု ပြင် (`5.5`)။
- `build_is_current` က input နှင့် output ၏ modification time တူလျှင် current
  ဟု ယူခဲ့သဖြင့် clock tick တစ်ခုတည်းအတွင်း ပြင်သော source ကို မ ပြန်
  build ဘဲ exe ဟောင်း run နိုင်ခဲ့သည်; ယခု `out_time > newest` ဖြစ်သည်။
- `tests/build.rs` ၏ `legacy_bundle` က Unix တွင် executable bit မ ပေးသဖြင့်
  Linux ၌ `Permission denied` ဖြစ်ခဲ့သည်; mode 755 ပေးသည်။
- Linux `file.read` သည် buffer ကို မ ခွဲဝေဘဲ address 8 သို့ read လုပ်သဖြင့်
  `E140 ... Unknown error 14 (os error 14)` (EFAULT) ဖြစ်ခဲ့သည်; ယခု 8200
  byte ကို အရင် `rt_alloc` လုပ်သည်။
- `docs/COLLECTIONS.md` sample 15/16/20 ၏ ရလဒ်/အမှား marker နှင့်
  `tests/docs_collections.rs` ၏ `akk-build` စစ်ဆေးမှုကို ပြင်သည်။

## ၅။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                                      | ရလဒ်                | မှတ်ချက်                                  |
| ---------------------------------------------- | ------------------- | ----------------------------------------- |
| `cargo build --bin akk`                        | အောင်               | Windows နှင့် WSL Kali; error ၀            |
| `Cargo.toml` / `Cargo.lock`                    | `3.1.11`            | `akk --version` စစ်ချက် ပါသည်             |
| `cargo test --bin akk`                         | **၂၅၃ အောင်၊ ၀ ကျ** | Windows ၆၃.၅၂ s / Linux ၄၄.၆၇ s         |
| `cargo test --test build`                      | **၄၂ အောင်၊ ၀ ကျ**  | Windows ၄၅.၂၇ s / Linux ၃၂.၂၆ s         |
| `cargo test --test parity`                     | **၃ အောင်၊ ၀ ကျ**   | Windows ၁၁၃.၉၆ s / Linux ၆၉.၁၈ s        |
| `cargo test --test cli`                        | **၇ အောင်၊ ၀ ကျ**   | Windows ၉.၅၇ s / Linux ၂.၂၆ s            |
| `cargo test --test cli_project`                | **အားလုံး အောင်**     | Windows ၁၃/၀ / Linux ၁၄/၀                |
| `cargo test --test docs_collections`           | **၂ အောင်၊ ၀ ကျ**   | Windows ၅၈.၉၂ s / Linux ၂၂.၀၃ s         |
| `cargo test --test native`                     | **၃၁ အောင်၊ ၀ ကျ**  | Linux ၆၂၇.၃၄ s; Windows သည် N5-3 run အတိုင်း |
| `python tests/app/x11check.py window_close`    | **၁ အောင်၊ ၀ ကျ**   | WSL Kali + Xvfb :99                        |
| `python tests/request/requestcheck.py`         | အောင်               | Windows; N5-3                                |

## ၆။ ကန့်သတ်ချက်များ (ကျန်ရှိ)

- Object သည် constructor မဟုတ်ဘဲ function ရလဒ် (`q = make()`) သို့မဟုတ်
  parameter မှ ရောက်လာလျှင်လည်း class ကို build အချိန်တွင် သိနိုင်ပြီ —
  function ၏ `return` အားလုံး နှင့် call site အားလုံး တူညီသော class ဖြစ်ရသည်
  (အဆင့် 8G-2)။ မ တူညီလျှင် (class နှစ်ခု ရောက်နိုင်) `p.method(...)` ကို
  `E177` ဖြင့် ဆဲ ငြင်းသည်; run-time dynamic dispatch မ လုပ်ပါ။
- function value ဖြင့် ခေါ်လျှင် default ကို ယခု ဖြည့်ပြီ — binding ထဲတည်ရှိ၍
  build အချိန်တွင် သိသော routine ဖြစ်လျှင် (`f = greet;`၊ `d = fn(x, k = 3)`၊
  `g = f` ကဲ့သို့ တစ်ဆင့်ခံ)။ parameter ဖြင့် ရောက်လာသော value မှန်လျှင်
  argument အားလုံး ပေးရသည် (အဆင့် 8G-1)။
- `(x သည် ကိန်း)` (broad numeric check) ကို ယခု ထောက်ပံ့ပြီ — int/float၊
  numeric-looking text (trim + Rust parse grammar) နှင့် dynamic tag အလိုက်။
  (`grid[row, column]` ကော်မာ index ကိုလည်း ထောက်ပံ့ပြီ — `Step.md` အဆင့် 8A။)
- mixed dynamic တန်ဖိုးကို typed binding သို့ `+=` ကို ယခု ထောက်ပံ့ပြီ — tag
  ကိုက်လျှင် ပေါင်း၊ မ ကိုက်လျှင် run-time `E040` (လိုင်း ပါ၊ catch ဖမ်းနိုင်);
  plain assignment (`t = xs[0]`) မူ ငြင်းဆဲဆဲ။
- function parameter တစ်ခုကို list of text၊ list of int၊ list of float စသည့်
  element shape အမျိုးမျိုးဖြင့် ခေါ်နိုင်ပြီ — shape များ `Mixed` သို့ ချဲ့ပြီး
  ဒြပ်စင် ဖတ်ချက်ကို run-time tag အလိုက် ဖြေသည် (`collection_param.akk`)။
  ဒြပ်စင်ကို arithmetic စသည့် static kind လိုသော နေရာတွင် သုံးလျှင်
  `E177` ငြင်းဆဲသည်။ dynamic element ကို `min`/`max` တွင် သုံးခြင်း
  (`min(ys[0], 1)`) က `E177` ဆဲ။
- အလွတ် list ကို `map`/`filter`/`reduce` သို့ ပေးလျှင်၊ `filter` ၏ callback က
  bool မ ပြန်လျှင် `E177`။
- `x :float = 3;` ကို လက်ခံသော်လည်း int ကို float အဖြစ် မ ပြောင်းသေးပါ
  (`3` ဟု ရေးသည်); typed declaration ၏ `E103` ကိုမူ run time တွင် ပစ်ပြီ။
- typed declaration ၏ `E103` နှင့် `pin` ထပ်ကြေညာမှု၏ `E105` ကို
  run time တွင် ပစ်ပြီ — `catch` ဖြင့် ဖမ်းနိုင်သည်။ program မ ထုတ်သော
  code အတွက် `catch` clause ကို build အချိန် မ ငြင်းတော့ဘဲ clause က
  မ ကိုက်ဘဲ ကျော်သည်။
- `request` ၏ host name (DNS) ကို Windows တွင် `gethostbyname` ဖြင့်၊ Linux
  တွင် raw syscall resolver (`/etc/hosts`၊ `/etc/resolv.conf` သို့မဟုတ်
  `8.8.8.8`/`1.1.1.1`၊ UDP A query) ဖြင့် run time ၌ resolve သည်။ IPv6
  (AAAA) မ ရပါ။ `https://` က Windows တွင်သာ ရသည် (WinHTTP; response body
  ကို 32768 byte အထိ ဖတ်သည်၊ ကျော်လျှင် request ကျသည်)။ Linux build တွင်
  TLS stack မ ရှိသဖြင့် constant `https://` က `E177` (TLS)၊ run-time `https://`
  က `E080`/`E081`။
- `server` route table သည် run time တွင် ဆောက်ပြီး route ၂၅၆ ခုအထိ ထည့်နိုင်သည်;
  handler အမည်ကို route မှတ်သည့်နေရာတွင် literal ရေးရမည် (`E177`)။
- Windows `App` သည် window ၁၆ ခုအထိ ဖွင့်နိုင်သည်; ၁၇ ခုမြောက်က run time
  စာကြောင်းနှင့် exit 1။ active window မဟုတ်သော window ၏ button click က
  callback မ run။ `on_key` key binding ၃၂ ခုအထိ, `every` timer ၃၂ ခုအထိ
  (ms ကို 1..86,400,000 clamp); `on_key` သည် `WM_KEYDOWN` သာ ဖမ်းပြီး text box
  တွင် Enter/Escape/Tab/arrows ၄ ခုသာ ရောက်သည်; window ပိတ်လျှင် timer ကို
  `KillTimer` မ ခေါ်ဘဲ active မ ဟုတ်သဖြင့် လျစ်လျူရှုသည်။ App callback
  function များသည် top-level binding ကို ဖတ်နိုင်ပြီ (N2)။
- Linux `App` သည် N4-1 spike သာ ဖြစ်သည် — `screen`, `title`, `label`,
  `button`, `set`, `close`, `run` သာ; အခြား `App.*` ကို `E177`။ widget မ
  ဆွဲရ၊ click/key event မ ရ၊ window တစ်ခုသာ၊ `DISPLAY` က `:N` (local Unix
  socket) သာ။ N4-2…N4-5 (widgets, events, dialogs, canvas/image/style) ကျန်။
- canvas သည် shape ၂၅၆ ခုအထိ သိမ်းသည်; `set(image, path)`
  က path စာသားကိုသာ ပြောင်းပြီး ပုံကို ပြန် မ load; `image`/GDI+ သည်
  Windows တွင်သာ (Linux build တွင် `E177`)။ `App.color` ၏ button/checkbox
  အရောင်သည် Windows theme ကြောင့် မ ပြောင်းနိုင်ပါ; canvas text သည်
  `App.font` မ သုံး; font size သည် ၆–၉၆ pixel အထိ; `App.number` ရလဒ်သည်
  run-time dynamic ၍ decimal point မ ပါလျှင် int၊ ပါလျှင် float ဖြစ်သည်။
  `choice`/`listbox` ၏ item နှင့် table ၏ cell များသည် စာသား (int/float/bool
  ကို စာသားအဖြစ် ပြောင်း); table ကို grid မဟုတ်ဘဲ `ListBox` လိုင်းများအဖြစ်
  ပြသည်; `set(table, value)` က ကိန်းပြည့် (`TAG_INT`) သာ လက်ခံသည်;
  မ ပါသော item/အတန်း/ကော်လံ၏ `E122` စာသားသည် interpreter စာသားနှင့်
  အတိအကျ မ တူပါ။

---

# Akkhara `v3.1.10` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၈
**အထူးအဆင့် (tag):** `v3.1.10`

ဤဗားရှင်းမှစ၍ Akkhara သည် **native compiler** ဖြစ်သည်။ ဗားရှင်းအမည်မှ
`alpha` အမှတ်အသားကို ဖြုတ်လိုက်ပြီး `3.1.10` ဖြစ်သည်။ ယခင်ဗားရှင်း
(`3.1.9-alpha.16`) ၌ bytecode VM ကို ဖြုတ်ပြီးသားဖြစ်သဖြင့် `akk build` နှင့်
`akk <file>` နှစ်ခုစလုံးသည် native machine code (Windows PE) ကို တိုက်ရိုက်
ထုတ်သည်။

## ၁။ ဗားရှင်း

| နေရာ                        | ယခင်                 | အခု          |
| --------------------------- | -------------------- | ------------ |
| `Cargo.toml` / `Cargo.lock` | `3.1.9-alpha.16`     | `3.1.10`     |
| `akk --version`             | `akk 3.1.9-alpha.16` | `akk 3.1.10` |

- `alpha`/`beta`/`rc` ကဲ့သို့ ကြိုတင်-အမှတ်အသား မပါတော့ပါ။
- `3.1.9-alpha.16` ၏ ထွက်ရှိမှု မှတ်တမ်းများနှင့် `CHANGELOG.md` ရှိ ယခင်
  အပိုင်းများသည် သမိုင်း မှတ်တမ်းအနေဖြင့် မပြောင်းဘဲ ကျန်သည်။

## ၂။ Import စာကြောင်း ပုံစံအသစ်

`နည်းပညာများ` keyword နှင့် `သုံးမည်။`/`အသုံးပြုပါ။` နောက်ဆုံးသုံးစကားလုံးတို့ကို
ဖြုတ်ပြီး `သုံးပါ။` တစ်ခုတည်းဖြင့် import လုပ်သည်။

```text
<lib>[, <lib>, ...] ကို သုံးပါ။
<lib> အဖြစ် <alias> ကို သုံးပါ။
<lib> အဖြစ် (<alias1>, <alias2>) ကို သုံးပါ။
```

```akk
json ကို သုံးပါ။
ကျပန်း အဖြစ် r ကို သုံးပါ။

ပုံသေ main သည်
    print(r ၏ ကိန်း(1, 5)) ကို ပြပါ။
ပြီး။
```

- English `use <lib> [as <a>];` ကို မပြောင်းပါ။
- ဟောင်းပုံစံ (`နည်းပညာများ … ကို သုံးမည်။`, `… ကို အသုံးပြုပါ။`) ရေးလျှင်
  `E180` ဖြင့် ငြင်းပြီး ပုံစံအသစ်ကို ညွှန်ပြသည်။ ထို စကားလုံးသုံးလုံးကို
  reserved မလုပ်ထားသဖြင့် သာမန် identifier အဖြစ် ဆက်သုံးနိုင်သည်။

## ၃။ json library ၏ runtime အမှား နှစ်ခု ပြင်ခြင်း

Native ကုဒ်တွင် `ဂျေဆန် ၏ ဖတ်` ဖြင့် run time ၌ ဖတ်ထားသော JSON မှ `json.get`
ခေါ်လျှင် key ရှိသော အခြေအနေတွင် default တန်ဖိုးကို stack ပေါ် ချန်ထားခဲ့သဖြင့်
ပရိုဂရမ် ပြီးဆုံးချိန်တွင် segfault (exit 139) ဖြစ်သည်။ ခေါ်သုံးပြီးနောက်
stack ကို ပြန်ညှိပြီး ပြင်သည်။ ဒုတိယအချက်မှာ `json` ကို import ပြီး
`ဂျေဆန် ၏ …` အမည်ဖြင့် ခေါ်လျှင် native က "import မလုပ်ရသေး" ဟု `E177` ဖြင့်
လွဲမှားစွာ ငြင်းခဲ့သည်; ယခု နာမည်နှစ်မျိုးစလုံး တူညီသော library အဖြစ်
သတ်မှတ်သည်။

ထို အမှားနှစ်ခုအတွက် `tests/native/fixtures/json_runtime_get.akk` နှင့်
`a_runtime_parsed_json_tree_is_read_at_run_time` regression test ကို ထည့်ထားသည်
(ထွက်ရှိသည့် စာသားနှင့် exit status ကို တိုက်ရိုက် စစ်သည်)။

## ၄။ စစ်ဆေးမှု အခြေအနေ

| စစ်ဆေးမှု                        | ရလဒ်               | မှတ်ချက်                        |
| -------------------------------- | ------------------ | ------------------------------- |
| `cargo build --bin akk`          | အောင်              | error ၀ (warning ၃၅၁)           |
| `target/debug/akk.exe --version` | `akk 3.1.10`       | exit 0                          |
| `cargo test --test cli`          | **၇ အောင်၊ ၀ ကျ**  | `--version` စစ်ချက် ပါဝင်သည်    |
| `cargo test --test cli_project`  | **၁၃ အောင်၊ ၀ ကျ** | project build → run             |
| `cargo test --test native`       | **၂၉ အောင်၊ ၀ ကျ** | json regression test အသစ် ပါသည် |

`cargo test --bin akk` (၂၄၀)၊ `--test build` (၃၉)၊ `tests/app/appcheck.py` နှင့်
`tests/request/requestcheck.py` တို့သည် ဗားရှင်း မပြောင်းမီ (`3.1.9-alpha.16`) တွင်
အောင်ခဲ့ပြီး ကုဒ် မပြောင်းသည့်အတွက် ဤဗားရှင်းတွင် ပြန် run မထားပါ။

ကန့်သတ်ချက်များ (ကျန်ရှိ):

- Native build ကို Windows PE အတွက်သာ ထောက်ပံ့သည်; macOS/Linux အတွက်
  host မဟုတ်သည့် target ကို `E165` ဖြင့် ဆက်လက် ငြင်းသည်။
- App library တွင် `table`, `image`, `canvas`, `choice`, `listbox`, `items`,
  `cell`, `number`, `color`, `font`, `on_key`, `every`, `dialog` တို့ကို
  မထောက်ပံ့သေးဘဲ `E177` ဖြင့် ငြင်းသည်။
- Collection စာရွက်စာတမ်း စမ်းသပ်မှုတွင် ယခင်ကတည်းက ရှိသော ရလဒ်မကိုက်ညီမှု
  ၆ ခု ကျန်ရှိသည်။

---

# Akkhara `v3.1.9-alpha.16` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၆
**အထူးအဆင့် (tag):** `v3.1.9-alpha.16`

ဤဗားရှင်းတွင် **class နှင့် library တို့မှ function ခေါ်သုံးရန် အတိုကောက်
ပုံစံအသစ် နှစ်မျိုး** ကို ထည့်သွင်းထားပါသည်။ Argument ပါလျှင် function အမည်၏
ရှေ့တွင် ရေးနိုင်ပြီး၊ argument မပါလျှင် function အမည်နောက်၌ `။` ဖြင့်
တိုက်ရိုက် အဆုံးသတ်နိုင်ပါပြီ။

## ၁။ Argument ပါသော ခေါ်သုံးပုံ

```text
<class_name သို့မဟုတ် lib> ၏ <arg> ကို <fn>။
```

```akk
ပုံသေ main သည်
    အလုပ် print(name) သည်
        name ကို ပြပါ။
    ပြီး။
ပြီး။

main ၏ "Xhazlan" ကို print။
```

အထက်ပါ ပရိုဂရမ်သည် `Xhazlan` ကို ဖော်ပြပါသည်။ Argument တစ်ခုထက်ပိုလျှင်
ကော်မာဖြင့် ခွဲရေးနိုင်ပြီး၊ `(<arg1>, <arg2>)` ပုံစံဖြင့်လည်း ရေးနိုင်သည်။

## ၂။ Argument မပါသော ခေါ်သုံးပုံ

```text
<class_name သို့မဟုတ် lib> ၏ <fn>။
```

```akk
ပုံသေ main သည်
    အလုပ် print သည်
        "Hello, world" ကို ပြပါ။
    ပြီး။
ပြီး။

main ၏ print။
```

ဤပရိုဂရမ်သည် `Hello, world` ကို ဖော်ပြပါသည်။ Argument မပါသည့်အခါ `ကို`
ထည့်ရန် မလိုပါ။

## ၃။ Library နှင့် class လုပ်ဆောင်ပုံ

- Library ကို ယခင်အတိုင်း import လုပ်ပြီး ပုံစံအသစ်ဖြင့် ခေါ်နိုင်သည်။
  ဥပမာ `ကျပန်း ၏ 5, 6 ကို ကိန်း။` ဖြစ်သည်။
- ပြန်တန်ဖိုး သိမ်းရန် `<var> အတွက် <lib> ၏ <args> ကို <fn>။` သို့မဟုတ်
  `<var> အတွက် <lib> ၏ <fn>။` ကို သုံးနိုင်သည်။
- Class အမည်မှ ခေါ်သော method သည် ၎င်း၏ သတ်မှတ်ထားသော parameter များဖြင့်
  အလုပ်လုပ်သည်။ Object အသစ် မတည်ဆောက်သဖြင့် constructor ကို မခေါ်ပါ။
  `အတု` (`self`) ကိုလည်း အလိုအလျောက် မပေးပါ။
- Class မတူလျှင် method အမည်တူများကို ခွဲခြား ခေါ်နိုင်သည်။ ဥပမာ
  `main ၏ print။` နှင့် `hello ၏ print။` တို့သည် သီးခြား method များ ဖြစ်သည်။
- Method ခေါ်ရန်သာ သုံးထားသော class အတွက် မလိုအပ်သည့် constructor ကို
  compile လုပ်မိခြင်းကြောင့် parameter အမျိုးအစား မသိနိုင်သော ပြဿနာကို
  ရှောင်ရှားရန် constructor ကို ခေါ်သုံးသည့်အခါမှသာ compile လုပ်သည်။
- ယခင် function/library ခေါ်သုံးပုံများနှင့် object တည်ဆောက်ပုံများကို
  ဆက်လက် အသုံးပြုနိုင်သည်။

## ၄။ စစ်ဆေးမှု အခြေအနေ

- လုပ်ဆောင်ချက် ပြောင်းလဲမှုအတွက် unit test ၂၄၁ ခု၊ build/bundle test ၃၉ ခု၊
  native test ၂၈ ခု၊ CLI test ၇ ခုနှင့် project CLI test ၁၃ ခု အောင်မြင်ခဲ့သည်။
- ပုံစံအသစ်နှစ်မျိုး၊ class အလိုက် method ခွဲခြားမှု၊ built-in နှင့် script
  library ခေါ်သုံးမှု၊ argument စာရင်းနှင့် မပြည့်စုံသော syntax များအတွက်
  regression test များ ထည့်ထားသည်။ README တွင်လည်း ဥပမာများ ထည့်ထားသည်။
- Test အားလုံး အောင်မြင်သေးခြင်း မရှိပါ။ Collection စာရွက်စာတမ်း စမ်းသပ်မှုတွင်
  ယခင်ကတည်းက ရှိသော ရလဒ်မကိုက်ညီမှု ၆ ခု ကျန်ရှိပြီး၊ ပြင်ဆင်မှုမတိုင်မီ
  source နှင့် နှိုင်းယှဉ်၍ တူညီကြောင်း အတည်ပြုထားသည်။
- Parity စမ်းသပ်မှု၏ စာရင်းတွင် ယခင်ကတည်းက `self_field_short` မပါသဖြင့်
  fixture များကို မစစ်ဆေးမီ ရပ်တန့်နေသည်။

---

# Akkhara `v3.1.9-alpha.15` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၆
**အထူးအဆင့် (tag):** `v3.1.9-alpha.15`

ဤဗားရှင်းတွင် **bytecode VM ကို ဖယ်ရှားပြီး native backend တစ်ခုတည်းဖြင့်
ပရိုဂရမ်များကို build လုပ်၊ ဖွင့်နိုင်အောင် ပြောင်းလဲထားပါသည်**။ script library
များကိုလည်း executable ထဲသို့ တိုက်ရိုက် ထည့်သွင်း compile လုပ်နိုင်ပါပြီ။

## ၁။ Native build နှင့် run

- **`akk run <file>`** သည် source ဖိုင်ဘေးရှိ `build/` ဖိုဒါတွင် native executable
  ကို ဖန်တီးပြီး ဖွင့်သည်။ source နှင့် သက်ဆိုင်ရာ library ဖိုင်များ မပြောင်းလဲလျှင်
  ရှိပြီးသား build ကို ပြန်သုံးသည်။
- **Project `akk build`** သည် `akk.toml` ၏ `out_dir` နှင့် `output` အတိုင်း native
  executable ကို ရေးသည်။ Windows တွင် `.exe` ဖိုင် ဖြစ်သည်။
- **Script library များ** ကို `use` ဖြင့် ခေါ်သုံးနိုင်ပြီး ၎င်းတို့၏ function
  များကို native executable ထဲသို့ ထည့်သွင်း compile လုပ်သည်။ project ၏ path
  dependency များကိုလည်း build တွင် ထည့်သွင်းသည်။
- Library ၏ ထိပ်ဆုံးအဆင့် statement များသည် main program ၏ ပထမ statement
  မတိုင်မီ အလုပ်လုပ်သည်။ ယခင် engine များတွင် import သို့မဟုတ် ပထမဆုံးခေါ်သုံးသည့်
  အချိန်၌ အလုပ်လုပ်ခဲ့သဖြင့် output အစီအစဉ် ကွာနိုင်သည်။

## ၂။ မြန်မာ စာရေးပုံ ပြင်ဆင်မှု

- **Class အတွင်း field သတ်မှတ်ရန် အတိုကောက်** `အတု <field> က <value>။` ကို
  သုံးနိုင်ပါပြီ။ ယခင် `အတု <field> သည် <value> ဖြစ်၏။` ပုံစံကိုလည်း ဆက်သုံးနိုင်သည်။
- **`။` နောက်တွင် နေရာလွတ် မခြားဘဲ statement ဆက်ရေးနိုင်သည်**။ ဥပမာ
  constructor အတွင်း `အတု x က x။အတု y က y။` ကို statement နှစ်ခုအဖြစ် ဖတ်သည်။
- `tests/fixtures/self_field_short.akk` တွင် အတိုကောက်ပုံစံဖြင့် object နှစ်ခု
  တည်ဆောက်ပြီး တစ်ခုချင်းစီ၏ field တန်ဖိုးများကို ပြန်ဖတ်သည့် ဥပမာ ပါသည်။

## ၃။ ယခင်ဗားရှင်းမှ ပြောင်းရွှေ့ရန်

- **`--vm` ကို ဖယ်ရှားထားသည်**။ `akk --vm <file>` အစား `akk <file>` သို့မဟုတ်
  `akk run <file>` ကို သုံးပါ။ `--vm` ပါလျှင် ရှင်းလင်းချက်နှင့်အတူ exit 1 ပြန်သည်။
- **`akk.toml` ၏ `[build] mode` စာကြောင်းကို ဖယ်ပါ**။ `bytecode`, `bundle`,
  `interpreter` အပါအဝင် မည်သည့် mode တန်ဖိုးကိုမဆို `E147` ဖြင့် ငြင်းသည်။
  `output`, `out_dir`, `optimize` သတ်မှတ်ချက်များကို ဆက်သုံးနိုင်သည်။
- **ယခင် bytecode သို့မဟုတ် interpreter bundle ဖိုင်များကို ပြန် build လုပ်ပါ**။
  အဟောင်း built ဖိုင်ကို ဖွင့်ရန် ကြိုးစားလျှင် `E179` ဖြင့် ငြင်းပြီး
  `akk build` ဖြင့် ပြန် build လုပ်ရန် အသိပေးသည်။

## ၄။ လက်ရှိ ကန့်သတ်ချက်များ

- VM ကို ဖယ်ရှားလိုက်ခြင်းသည် ယခင် VM ၏ လုပ်ဆောင်ချက်အားလုံးကို native backend
  က ပံ့ပိုးပြီဟု မဆိုလိုပါ။ မပံ့ပိုးသေးသော construct များကို `E177` ဖြင့် ငြင်းသည်။
- Closure၊ console input၊ loop ကို value အဖြစ် သုံးခြင်းနှင့် object field ကို
  `p.px` ကဲ့သို့ dot ပုံစံဖြင့် ဖတ်ခြင်းတို့တွင် ကန့်သတ်ချက်များ ရှိနေဆဲဖြစ်သည်။
  Field ဖတ်ရန် `p ၏ px` ပုံစံကို သုံးပါ။
- `pin` စည်းကမ်းနှင့် constructor argument အရေအတွက် စစ်ဆေးမှုတို့သည် native
  backend တွင် မပြည့်စုံသေးပါ။

---

# Akkhara `v3.1.9-alpha.14` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၅
**အထူးအဆင့် (tag):** `v3.1.9-alpha.14`

ဤဗားရှင်းတွင် **App (GUI) library** ကို native backend (`akk build <file>` /
`akk <file>`) တွင် အသုံးပြုနိုင်အောင် တိုးချဲ့ပါသည်။ ယခင်က `screen`, `title`,
`label`, `button`, `run`, `close` သာ ရှိခဲ့သည်။

## ၁။ Widget အသစ်များ

- **`input` နှင့် `textarea`**: Win32 `EDIT` control ဖန်တီးသည်။ `textarea` တွင်
  `ES_MULTILINE` ပါသည်။ စာသားကို UTF-8 အဖြစ် သိမ်းပြီး `SetWindowTextW` သို့
  `MultiByteToWideChar`, ပြန်ဖတ်ရန် `GetWindowTextW` နှင့်
  `WideCharToMultiByte` ကို သုံးသည်။
- **`checkbox`**: Win32 `BUTTON` control (`BS_AUTOCHECKBOX`) ဖန်တီးသည်။ အတွင်းတန်ဖိုး
  ကို `BM_GETCHECK`/`BM_SETCHECK` ဖြင့် ဖတ်/ရေးပြီး မြန်မာ `မှန်`/`မှား`
  (`True`/`False`) အဖြစ် ပြန်သည်။
- widget routine အသစ် များအစား **`rt_app_widget(kind, ...)` တစ်ခုတည်း** (kind ၁–၅)
  ဖြင့် control ဖန်တီးသည်; handle တစ်ခုချင်းစီကို ၅၆-byte record × ၆၄ slot
  ဇယားတွင် သိမ်းသည်။

## ၂။ တန်ဖိုးနှင့် အရွယ်အစား

- **`App.get`** သည် `{tag, word}` pair ပြန်သည် — text widgets အတွက် စာသား၊
  checkbox အတွက် မှန်/မှား။ result ကို dynamic value အဖြစ် ပေးသဖြင့် print
  နှင့် `ရေးပါ` တို့သည် ရှိပြီးသား dynamic လမ်းကြောင်းအတိုင်း အလုပ်လုပ်သည်။
- **`App.set`** သည် စာသား၊ ကိန်း၊ မှန်/မှား သုံးမျိုးလုံးကို လက်ခံသည်။
- **`move`, `size`, `show`, `hide`, `enable`, `disable`** သည် `SetWindowPos`
  နှင့် `EnableWindow` ကို သုံးသည် (`size` ကို native function အမည် `resize`
  ဖြင့် မှတ်ထားသည် — `file.size` နှင့် မတိုက်မိနိုင်ရန်)။

## ၃။ စစ်ဆေးမှု ရလဒ်

| စစ်ဆေးမှု                      | ရလဒ်                             |
| ------------------------------ | -------------------------------- |
| `cargo check --bin akk`        | အောင် (error ၀)                  |
| `cargo build --bin akk`        | အောင် (`target/debug/akk.exe`)   |
| `akk --version`                | `3.1.9-alpha.14`                 |
| `cargo test --bin akk`         | ၃၄၀ အောင်                        |
| `python tests/app/appcheck.py` | အောင် (exit 0) — value probe အပါ |

value probe (`tests/app/probe_values.akk`) သည် window ဖွင့်၊ input/textarea/checkbox
ရေး/ဖတ်၊ move/size/hide/show/disable/enable လုပ်၊ `close` ပြီး `run` သည်
`Aung`, `42`, `False`, `done` ကို ပုံနှိပ်ပြီး exit 0 ဖြင့် ဆုံးသည်။

## ၄။ ရိုးသားသော ကန့်သတ်ချက်

- **မထည့်ရသေးသည်**: `table`, `image`, `canvas`, `choice`, `listbox`, `items`,
  `cell`, `number`, `color`, `font`, `on_key`, `every`, `dialog` — ခေါ်လျှင်
  ယခင်အတိုင်း `E177` ဖြင့် ငြင်းသည်။
- GUI စစ်ဆေးမှုသည် **Windows desktop session** လိုသည်; headless တွင် window
  မဖွင့်နိုင်၍ `tests/app/appcheck.py` မအောင်နိုင်။
- `cargo test --test native` ၏ `closure` refusal case သည် ယခင်ကတည်းက မအောင်
  (App နှင့် မဆိုင်ပါ)။

# Akkhara `v3.1.9-alpha.13` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၄
**အထူးအဆင့် (tag):** `v3.1.9-alpha.13`

ဤဗားရှင်းတွင် **statement နှစ်ခုကို တစ်ခုတည်းအဖြစ် ဖတ်မိသော bug** ကို
ပြင်ပါသည်။ `<name> အတွက် <statement>။` ပြီးနောက် `အကယ်၍ ... ပြီး။`
လာလျှင်၊ အတွင်း body သည် မြန်မာ statement (`"ge" ကို ဖော်ပြပါ။`) ဖြင့်
ဆုံးလျှင် parser သည် ထို if block ကို conditional-value chain အဖြစ်
မှားယွင်း သိမ်းယူပြီး `E012` ကို ယခင် လိုင်းတွင် ပြခဲ့သည်။

## ၁။ ပြင်ဆင်မှု

- **အကြောင်းရင်း** (`src/frontend/parser/stmt.rs` ၏ `scan_var_if_chain`):
  conditional value ၏ condition သည် expression တစ်ခုသာ ဖြစ်ရမည်၊
  သို့သော် scan သည် နောက်လာမည့် `ဖြစ်လျှင်` ကို ရှာရုံဖြင့် လက်ခံခဲ့သည်။
- **ပြင်ဆိုမှု**: condition တွင် `။` (statement အဆုံး) ပါလျှင် ထို chain ကို
  ငြင်းသည်။ ထို့ကြောင့် `<name> အတွက် <statement>။` နှင့် နောက်လာသော
  `အကယ်၍ ... ပြီး။` သည် ယခင်အတိုင်း statement နှစ်ခု ဖြစ်သည်။
- **ရလဒ်**: `ကျပန်း` ၏ case များနှင့် `အချိန်`/`ဂျေဆန်` case များ
  `cargo test --test native` တွင် ပြန် အောင်သည်။
- **စမ်းသပ်မှု reference**: interpreter မရှိတော့သဖြင့် `tests/native/main.rs`
  တွင် `run_vm` (`akk --vm <file>`) ကို ထည့်ပြီး၊ unsupported-construct
  ငြင်းဆိုမှုနှင့် run-time `ဂျေဆန် ၏ ဖတ်` case နှစ်ခုကို bytecode VM ကို
  reference အဖြစ် ပြောင်းသည်။

## ၂။ စစ်ဆေးမှု ရလဒ်

| suite                      | ရလဒ်               |
| -------------------------- | ------------------ |
| `cargo test --bin akk`     | ၃၃၇ အောင်          |
| `cargo test --test bundle` | ၃၈ အောင်           |
| `cargo test --test cli`    | ၆ အောင်            |
| `cargo test --test parity` | ၃ အောင်            |
| `cargo test --test native` | ၂၆ အောင်၊ ၁ မအောင် |

## ၃။ ရိုးသားသော ကန့်သတ်ချက်

- **မအောင်သေးသည်**: `--test native` ၏
  `unsupported_constructs_are_refused_by_name` — `closure` case တွင်
  bytecode VM ကိုယ်တိုင် `E032 ... "inner" ဆိုသော ပုံသေကို ရှာမတွေ့ပါ`
  ဖြင့် ငြင်းသဖြင့် reference program မအောင်ပါ။ ထို case ကို native
  backend ၏ ငြင်းဆိုမှုအဖြစ် သတ်မှတ်ရန် ကျန်သည်။
- `src/value/mod.rs`၊ `stdlib/app`၊ `stdlib/server`၊ `stdlib/request` တွင်
  interpreter-only helper များအတွက် dead-code သတိပေးချက် ~၂၀၀ ကျန်သည်။
- `akk build` သည် bytecode သာ ရေးသည်; `bundle`/`interpreter` ကို `E147`
  ဖြင့် ဆက်လက် ငြင်းသည်။

---

# Akkhara `v3.1.9-alpha.12` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၄
**အထူးအဆင့် (tag):** `v3.1.9-alpha.12`

ဤဗားရှင်းတွင် **function ကို argument များ ရှေ့ထား၍ ခေါ်နိုင်ပါပြီ** —
`<arg1>, <arg2> ကို <fn>။` ပုံစံ၊ eng ၏ `<fn>(<arg1>, <arg2>);` အတိုင်း။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **ပုံစံ** (`src/frontend/parser/stmt.rs`):
  - `<arg1>, <arg2> ကို <fn>။` — statement အဖြစ် ခေါ်သည်။
  - `<var> အတွက် <arg1>, <arg2> ကို <fn>။` — ပြန်တန်ဖိုးကို `<var>` တွင် သိမ်းသည်။
  - တစ်ခုတည်းသော argument လည်း ရသည်: `<arg> ကို <fn>။`
- **အဓိပ္ပာယ် တူညီမှု**: ရလဒ် AST သည် ရှိပြီးသား `<fn> ကို လုပ်ရန် <args> ဖြင့်။`
  နှင့် တစ်ထပ်တည်း (`Stmt::FuncCall` / `Stmt::FuncCallAssign`) ဖြစ်သဖြင့်
  native backend နှင့် bytecode VM နှစ်ခုလုံး ပြောင်းစရာ မလိုပါ။
- **auto return**: function body ၏ နောက်ဆုံး expression သည် ၎င်း၏ တန်ဖိုး
  ဖြစ်သည်။ ဥပမာ၏ `add` တွင် `return` မလိုပါ။
- **ဥပမာ** (`num က [10, 20]။`): native run နှင့် `--vm` နှစ်ခုလုံးတွင် `30`
  ကို ပြသည်။
- **စမ်းသပ်မှု**: `cargo test --bin akk` ၏
  `arguments_before_the_particle_call_a_function`,
  `an_argument_first_call_stands_on_its_own` နှင့်
  `the_argument_first_sentence_leaves_print_and_input_alone`။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

- callee သည် အမည်တစ်ခုသာ ဖြစ်ရသည်: `<arg>, <arg> ကို <lib> ၏ <fn>။`
  မရသေးပါ; library function အတွက် ယခင်
  `<lib> ၏ <fn>(<args>) ကို လုပ်ပါ။` ကို သုံးပါ။
- `ဖော်ပြပါ`, `ပြပါ`, `မေးပါ`, `ရပ်ပါ`, `ဆက်ပါ`, `လုပ်ပါ`, `လုပ်ရန်`, `ပစ်ပါ`
  တို့သည် ဤနေရာတွင် function အမည် မဟုတ်ပါ; ထို စကားလုံးများဖြင့်
  ဆုံးသော စာကြောင်းများသည် ယခင် အဓိပ္ပာယ်အတိုင်း ရှိနေသည်။
- arguments များကို comma ဖြင့် ခွဲရသည်; `num[0]`, `num[1]` ကဲ့သို့
  index expression များ ရသည်။ expression တစ်ခုတည်းလည်း ရသည်။

## ၃။ ပြောင်းလဲမှု (`akk build`)

- ယခု `akk build` သည် **bytecode** ကို အမြဲ ရေးသည်; `[build] mode` တွင်
  `"bytecode"` တစ်ခုတည်း ရသည်။ `bundle` / `interpreter` ကို `E147` ဖြင့်
  ငြင်းသည် — source ကို run နိုင်သော tree-walking interpreter မရှိတော့ပါ။
- `akk run` နှင့် `akk build <file>` သည် native backend အတိုင်း ရှိနေသည်။

---

# Akkhara `v3.1.9-alpha.11` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၄
**အထူးအဆင့် (tag):** `v3.1.9-alpha.11`

ဤဗားရှင်းတွင် **if/else chain ကို variable တွင် တိုက်ရိုက် သတ်မှတ်နိုင်ပါပြီ** —
`var အတွက် (<cond>) ဖြစ်ရင် <value>။` ပုံစံ၊ eng ၏
`var = if (<cond>) { <value> } else { <value> };`။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **ပုံစံ ၆ မျိုး** (`src/frontend/parser/stmt.rs` ၏ `scan_var_if_chain`):
  - `var အတွက် (<cond>) ဖြစ်ရင် <value>။`
  - `var အတွက် (<cond>) မဖြစ်ရင် <value>။`
  - `var အတွက် (<cond>) ဖြစ်ရင် <value>။ မဖြစ်ရင် <value>။`
  - `var အတွက် (<cond>) မဖြစ်ရင် <value>။ မဖြစ်ရင် <value>။`
  - `var အတွက် (<cond>) မဖြစ်ရင် <value>။ (<cond>) ဖြစ်ရင် <value>။`
  - `var အတွက် (<cond>) ဖြစ်ရင် <value>။(<cond>) ဖြစ်ရင် <value>။`
- **တစ်ကြောင်းတည်း အဖြစ် ဖတ်သည်** (`split_statements`): ကြားရှိ `။` သည်
  statement ကို မဆုံးစေပါ; နောက်လာသော statement သည် ကိုယ်ပိုင် statement ဖြစ်နေဆဲ။
- **ရွေးသည့် အကိုင်းသာ အလုပ်လုပ်သည်**: chain သည် `Stmt::If` တစ်ခု ဖြစ်လာသဖြင့်
  `var အတွက် (y != 0) ဖြစ်ရင် 100 / y။ မဖြစ်ရင် 0။` တွင် y သုည ဖြစ်လျှင်
  division မ run ပါ။
- **စမ်းသပ်မှု**: `cargo test --bin akk` — ပုံစံ ၆ မျိုးလုံး၊ နောက် statement ကို
  မမျိုခြင်း၊ `မဖြစ်ရင်` အကိုင်း၏ negation အပါ။ `--test cli` (6) နှင့်
  `--test parity` (3) လည်း အောင်။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

- `else` မပါသော chain သည် **conditional assignment** ဖြစ်သည်: မည်သည့်
  condition မှ မမှန်လျှင် `<name>` သည် ယခင် တန်ဖိုးအတိုင်း နေသည် —
  eng ၏ `if (<cond>) { <name> = <value>; }` အတိုင်း။
- ထို့ကြောင့် `<name>` ကို chain မတိုင်မီ ကြေညာထားရမည်။ အကိုင်းတစ်ခုမှ
  မသတ်မှတ်ခဲ့သော name ကို သုံးလျှင် native backend က `E177`
  ("မထောက်ပံ့သေးပါ") ဖြင့် ငြင်းသည် — binding တစ်ခုတွင် လမ်းကြောင်း
  တိုင်း kind ရှိရမည် ဖြစ်သောကြောင့်။
- ဤနေရာတွင် `ဗလာ` (null) ကို အသုံးမပြုပါ: native backend သည် string နှင့်
  null ကို binding တစ်ခုတွင် မထားနိုင်ပါ (`(1 > 0 ဖြစ်ရင် "a" မဟုတ်ရင် ဗလာ)` ကို
  ယခင်ကတည်းက `E177` ဖြင့် ငြင်းသည်)။
- အကိုင်း၏ တန်ဖိုးသည် expression တစ်ခု ဖြစ်ရမည်; statement များ
  (`"x" ကို ဖော်ပြပါ။` စသည်) ကို အကိုင်းအဖြစ် မရေးပါ။
- `မဖြစ်ရင်` သည် နောက်လိုင်းမှ စနိုင်သည်; `(<cond>) ဖြစ်ရင်` ဖြင့် စသော
  else-if သည် ယခင် `။` နှင့် လိုင်းတူရမည် (မဟုတ်လျှင် ကိုယ်ပိုင် block `if`
  အဖြစ် ဖတ်သည်)။ `ပြီး` ပါသော block `if` ကို အကိုင်းအဖြစ် မမျိုပါ။
- မှတ်တမ်း: `KEYWORDS_AND_FUNCTIONS.md` §4 ၏ "Conditional value in a
  variable" နှင့် `CHANGELOG.md` 3.1.9-alpha.11။

---

# Akkhara `v3.1.9-alpha.10` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၃
**အထူးအဆင့် (tag):** `v3.1.9-alpha.10`

ဤဗားရှင်းတွင် compiled ပရိုဂရမ်သည် **ကိုယ်တိုင် window ဖွင့်နိုင်ပါပြီ** —
အဆင့် ၆ ၏ `App` library (Windows သာ)။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **window နှင့် loop** (`runtime/app.rs`): `rt_app_screen` က `user32` ၏
  `RegisterClassExW`/`CreateWindowExW` ဖြင့် window ဖန်တီး၊ `rt_app_run` က
  `ShowWindow` ပြီး `GetMessageW` loop ကို run၊ `rt_app_close` က `WM_CLOSE` ပို့။
- **widget**: `rt_app_label`/`rt_app_button` က `STATIC`/`BUTTON` control ဖန်တီးပြီး
  interpreter ၏ handle object (`App-window`/`App-widget`) ပြန်သည်။
- **callback** (`backend/app.rs`): `native_app_click` — button id `100 + index`၊
  build time တွင် function အမည်ဖြင့် ချိတ်သည်။ callback က raise ခဲ့လျှင် loop
  ရပ်ပြီး `App.run` ၏ `CheckError` က ဖမ်းသည်။
- **စမ်းသပ်မှု**: `tests/app/appcheck.py` — headless: `PostMessageW` ဖြင့် click၊
  stdout `clicked`၊ `WM_CLOSE`၊ exit 0 နှင့် `done`။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

- Linux တွင် `App` ကို `E177` ဖြင့် ငြင်းသည်။
- ပရိုဂရမ်တစ်ခုလျှင် window တစ်ခုသာ; ဒုတိယ `screen` က စာကြောင်း ရေးပြီး exit 1။
- ပန်ချက်ကို Windows ကိုယ်တိုင် ဆွဲသဖြင့် `gdi32` မ import (interpreter က
  `egui` ဖြင့် ဆွဲသည်)။
- `get`/`set`/`number`၊ အခြား widget များ၊ `on_key`/`every`၊ အရောင်/font၊
  canvas နှင့် dialog များကို function တစ်ခုချင်း `E177` ဖြင့် ဆက်လက် ငြင်းသည်။

---

# Akkhara `v3.1.9-alpha.9` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၃
**အထူးအဆင့် (tag):** `v3.1.9-alpha.9`

ဤဗားရှင်းတွင် compiled ပရိုဂရမ်သည် **HTTP client ကို ကိုယ်တိုင် ပို့နိုင်ပါပြီ**။
`request` library ၏ `get` ကို native backend က ထောက်ပံ့သည် — socket အလွှာပေါ်
TCP၊ `http://` သာ၊ ဂဏန်း IPv4 လိပ်စာ သာ။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **endpoint ကို compile-time တွင်** (`backend/request_url.rs`): URL မှ
  `GET <target> HTTP/1.1`၊ `Host:`၊ `Connection: close` နှင့် `sockaddr_in`
  ၁၆ ဘိုက်ကို ကြိုတင် တည်ဆောက်သည်။ URL သည် ခေါ်သည့်နေရာတွင် ရေးထားရမည်။
- **client** (`runtime/request_client.rs`): `rt_http_get` သည် connect၊ send၊
  connection ပိတ်သည်အထိ ဖတ်၊ status နှင့် body ကို ခွဲ၍ interpreter ၏
  `request-response` object ကို တည်ဆောက်သည်။ `အောင်မြင်မှု` သည် 400 အောက်။
- **connect** (`runtime/net.rs`): `rt_net_connect` — Windows `ws2_32` ၏
  `connect` နှင့် Linux ၏ `connect` syscall နှစ်ခုလုံး။
- **စမ်းသပ်မှု**: `tests/request/requestcheck.py` — interpreter နှင့် native
  နှစ်ဖက်လုံး `probe_request.akk` ကို run သည်; `200`/`404` ၏ status၊ body၊
  `အောင်မြင်မှု` နှင့် ကွန်ရက် ကျရှုံးမှု၏ `E080`/exit 1 တို့ တူညီသည်။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

- `https://` မရပါ (TLS stack မရှိ; 8I က "ရိုးသားစွာ ငြင်းဆဲ" ဟု
  အပြီးသတ် ဆုံးဖြတ်) → constant URL အတွက် build-time `E177`, run-time URL
  အတွက် `E080`/`E081`။
- DNS resolver မရှိပါ; `localhost` သို့မဟုတ် အမည် → `E177`၊ ဂဏန်း IPv4
  လိပ်စာ ရေးပါ။
- URL ကို run-time တွင် တည်ဆောက်လျှင် → `E177` (address ကို ကြိုတည်ဆောက်သည်)။
- `Content-Length`/chunked ကို မခွဲပါ; ဖြေချက် ၃၂ KiB ထက် ကြီးလျှင် `E080`;
  timeout မရှိပါ။
- `post` ကို ဆက်လက် ငြင်းသည်။
- ကွန်ရက် ကျရှုံးမှု စာသားတွင် `ureq` ၏ transport အသေးစိတ် မပါပါ (ကုဒ်
  `E080`၊ URL နှင့် လိုင်း နံပါတ် ပါသည်)။

---

# Akkhara `v3.1.9-alpha.8` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂
**အထူးအဆင့် (tag):** `v3.1.9-alpha.8`

ဤဗားရှင်းတွင် compiled handler သည် **request object ကို ဖတ်နိုင်ပါပြီ**။
အဆင့် ၄ တွင် `serve` က အလုပ်လုပ်ခဲ့သော်လည်း handler က `req ၏ လမ်း`
စသည်ဖြင့် ဖတ်လျှင် `E177` ဖြင့် ငြင်းဆဲခံရသည် — request object ၏
အကွက်များကို compile-time တွင် အမျိုးအစား မသတ်ရသေးခြင်းကြောင့်။
ယခု route table က handler ကို အမည်ဖြင့် သိသဖြင့် ထို function ၏ ပထမ
parameter ကို request object အဖြစ် သတ်မှတ်ပြီး၊ အကွက် ၇ ခု၏
အမျိုးအစားကို သိသည်။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **အကွက် အမျိုးအစား** (`backend/x86_64/mod.rs`): `method`/`path`/`query`/
  `body` (နှင့် `နည်းလမ်း`/`လမ်း`/`မေးခွန်း`/`ကိုယ်ထည်`) က `Str`၊
  `headers`/`path_params`/`query_params` (နှင့် `ခေါင်းစီး`/`လမ်းအပိုင်း`/
  `မေးခွန်းအပိုင်း`) က `Str` တန်ဖိုးများပါသော `Dict`။ ထို့ကြောင့်
  `"မင်္ဂလာပါ " + req ၏ လမ်း`၊ `req ၏ လမ်းအပိုင်း["id"]`၊
  `"a=" + req ၏ မေးခွန်းအပိုင်း["a"]`၊ `"echo: " + req ၏ ကိုယ်ထည်` တို့
  ကွန်ပိုင်းပြီး interpreter နှင့် တူညီသော အဖြေ ပြန်သည်။
- **ကုဒ်ထုတ်မှု** (`backend/x86_64/gen.rs`): အမျိုးအစား သတ်မှတ်ပြီးသား
  အကွက် ဖတ်မှုသည် `rt_obj_get` ပြန်သည့် pair မှ word ကို ယူသည်
  (dynamic အကွက် များတွင် pair ကို ဆက်ထိန်း)။
- **စမ်းသပ်မှု**: `nativecheck.py` သည် `servercheck.py` ၏ `SHAPES` နှင့်
  `LOG_LINES` ကို တိုက်ရိုက် import လုပ်ပြီး compiled probe နှစ်ခုကို
  request ၂၁ မျိုး × ၂ = ၄၂ ခု ပို့သည် — path param၊ param နှစ်ခု၊
  literal-vs-param၊ query၊ body၊ `405`+`Allow`၊ redirect၊ JSON၊ `HEAD`၊
  `500` အားလုံး အောင်။ `probe_native.akk`/`probe_native_eng.akk` သည်
  `probe_my.akk`/`probe_eng.akk` ၏ compiled အမွှာများ ဖြစ်သည်။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

object တွင် **မပါသော** အကွက် အမည်ကို ဖတ်လျှင် (`req ၏ မရှိသောအကွက်`)
အမျိုးအစား မသိသဖြင့် `E177` ဖြင့် ဆက်လက် ငြင်းဆဲသည်။
`tests/native/fixtures/server_field_refused.akk` က ထို ငြင်းဆိုမှုကို
စမ်းသည်။

---

# Akkhara `v3.1.9-alpha.7` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂
**အထူးအဆင့် (tag):** `v3.1.9-alpha.7`

ဤဗားရှင်းတွင် native backend သည် **`ဆာဗာ` ၏ နောက်ဆုံး အပိုင်း** ကို
ပြီးစီးပါသည် — `ဆောင်ရွက်`/`serve` (အဆင့် ၄)။ `akk build` ဖြင့် ကွန်ပိုင်းထားသော
ပရိုဂရမ်သည် တကယ့် TCP listener တစ်ခု ဖွင့်ပြီး request များကို **interpreter
မပါဘဲ** ဖြေပါသည်။ ယခင်ဗားရှင်းများတွင် `serve` ကို `E177` ဖြင့်
ငြင်းဆဲခဲ့သည်; ယခု ငြင်းဆိုမှု ဖယ်ရှိပြီး အလုပ်လုပ်သော server ဖြစ်သည်။

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **serving loop** (`src/runtime/serve.rs`): `rt_serve(port, table, allow)` သည်
  listen → accept → `rt_http_request` (အဆင့် ၂) → route match →
  `rt_server_request` (အဆင့် ၃) → dispatch → အဖြေ → log လိုင်း → ပိတ် → ပြန်
  loop။ တစ်ကြိမ်လျှင် connection တစ်ခု — interpreter နှင့် တူသည်။
- **dispatch** (`src/backend/x86_64/dispatch.rs`): `native_match` သည် literal
  route များကို အရင်၊ pattern များကို နောက် (မှတ်ထားသည့် အစဉ်အတိုင်း) စစ်၍
  route index နှင့် `path_params` block ပြန်သည်။ `native_dispatch` သည် ထို
  index ၏ compiled function ကို တိုက်ရိုက် ခေါ်သည်။
- **အဖြေ ရေးသားမှု**: status line (interpreter ၏ reason phrase များ)၊
  `Content-Type` (အလွတ် မဟုတ်မှ)၊ `Content-Length` (`204`/`304` တွင် မပါ)၊
  program ၏ headers အစဉ်အတိုင်း၊ `Connection: close`၊ body။ `HEAD` တွင် body
  မပါဘဲ length ထိန်း။ `404` = `no route: METHOD PATH`၊ `405` = sorted `Allow`
  ပါသော `method not allowed: …`၊ handler ကျရှုံးလျှင် `500` နှင့် ဆက်
  နားထောင်၊ `204`/`304` တွင် length မပါ။ log လိုင်းများ interpreter အတိုင်း။
- **စမ်းသပ်မှု**: `tests/server/nativecheck.py` က probe နှစ်ခု (မြန်မာ/
  english) ကို ကွန်ပိုင်းပြီး request ၂၁ မျိုး × ၂ = ၄၂ ခု ပို့ကာ status၊
  body၊ header၊ `Allow`၊ `Location`၊ `Content-Length` နှင့် log လိုင်း ၂၃
  လိုင်း စစ်သည် — အားလုံး အောင်။ interpreter ဘက်လည်း ၄၂ ခု အောင်။
  `runtime::serve::writer_check` (၃ test) က writer ကို တိုက်ရိုက် စစ်သည်။

## ၂။ ရိုးသားသော ကန့်သတ်ချက်

handler က `req` ကို **ဖတ်လျှင်** (`req ၏ လမ်း`၊ `req ၏ လမ်းအပိုင်း`၊
`req ၏ ကိုယ်ထည်`၊ query pair) `akk build` က `E177` ဖြင့် ငြင်းဆဲသည် —
request object ကို run time တွင် တည်ဆောက်ပြီး ၎င်း၏ အကွက်များကို
compile-time တွင် အမျိုးအစား မသတ်ရသေးပါ။ Route တိုက်ဆိုင်မှုနှင့် dispatch က
အလုပ်လုပ်သည် (`/users/42` က `/users/:id` handler သို့ ရောက်သည်)၊ သို့သော်
ထို handler က ဖမ်းမိသည့် တန်ဖိုးကို မဖတ်နိုင်သေးပါ။ Literal အဖြေ၊
`အဖြေ`/`ခေါင်းစီးထည့်`/`ပြန်ညွှန်း` နှင့် raise တို့ ကွန်ပိုင်းသည်။
ဤကန့်သတ်ချက်ကို ဖျောက်ရန် အကွက် အမျိုးအစား သတ်မှတ်မှု (နောက်
အဆင့်များ) လိုသည်; မှန်းဆပြီး မှားသော server မ run စေရန် ငြင်းဆဲသည်။

---

# Akkhara `v3.1.9-alpha.6` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၂
**အထူးအဆင့် (tag):** `v3.1.9-alpha.6`

ဤဗားရှင်းတွင် native backend သည် **HTTP server ၏ အခြေခံ နှစ်ဆင့်** ကို
ပြီးစီးပါသည် — HTTP/1.1 request parser (အဆင့် ၂) နှင့် `server-request`
object နှင့် build-time route table (အဆင့် ၃)။ `ဆာဗာ ၏ ရယူ`/`ပို့`/
`အစားထိုး`/`ဖျက်`/`ပြင်ဆင်`/`လမ်းကြောင်း` ကို `akk build` က ယခု လက်ခံပြီး
interpreter ၏ စည်းမျဉ်းအတိုင်း build time တွင် စစ်ဆေးပါသည်။
`ဆောင်ရွက်`/`serve` ကို ယခုတိုင် `E177` ဖြင့် ရိုးသားစွာ ငြင်းဆဲ ဖြစ်သည် —
dispatch နှင့် response writer သည် နောက်အဆင့် (အဆင့် ၄) ဖြစ်သည်။
ထို့ကြောင့် ဤဗားရှင်းသည် server တစ်ခု မဖွင့်နိုင်သေးပါ; ဖွင့်သည့်ဟန်
မဆောင်ပါ။

ယခင်ဗားရှင်း (alpha.5) တွင် native backend သည် `ဆာဗာ` library ၏ တန်ဖိုးပိုင်း
(`အဖြေ`၊ `ခေါင်းစီးထည့်`၊ `ပြန်ညွှန်း`)၊ class/object၊ destructuring၊
`အချိန်`၊ `ဂျေဆန်` နှင့် `ဖိုင်` တို့ကို ပံ့ပိုးခဲ့သည်။ ဤဗားရှင်းက ထို
အပေါ်တွင် OS I/O လမ်းကြောင်း (socket → HTTP → route table → request object)
ကို ဆက်လက် တည်ဆောက်သည်။

---

## ၁။ ယခု အလုပ်လုပ်သော အရာ

- **HTTP/1.1 request parser** (`src/runtime/http.rs`): `rt_http_request` သည်
  connection တစ်ခုမှ request တစ်ခုကို ဖတ်ပြီး စကားလုံး ၆ လုံးပါ record
  ပြန်သည် — `method`၊ `path`၊ `query`၊ `body`၊ `headers` နှင့် status
  (`0`၊ `400` သို့ `413`)။ head ကို `\r\n\r\n` တွင် ရပ်၊ method သည်
  စာလုံးကြီး ASCII၊ target သည် `/` ဖြင့် စ၊ query ကို ပထမ `?` တွင် ခွဲ၊
  body သည် `Content-Length` ဘိုက်အတိအကျ (အမည်ကို case မခွဲ)။ head မဆံ့လျှင်
  `400`၊ body buffer ထဲ မဆံ့လျှင် `413`။ header ဘလောက်ကို `CR` ဖယ်၍
  `Name: value\n` အဖြစ် ပြောင်းသည် — interpreter ၏ request object က
  ထိုပုံစံအတိုင်း သယ်သည်။
- **Route registration** (`src/backend/routes.rs`): `ရယူ`/`ပို့`/`အစားထိုး`/
  `ဖျက်`/`ပြင်ဆင်`/`လမ်းကြောင်း` ကို MIR မှ ဖတ်၍ build-time ဇယား တည်ဆောက်သည်။
  Method စာလုံးကြီး၊ path က `/` ဖြင့် စ၊ handler သည် program ထဲတွင် ရှိရမည်၊
  `:name` တစ်ခုတည်း တစ်ခါ၊ shape တူ route နှစ်ခု မဖြစ်ရ — ချိုးဖောက်လျှင်
  interpreter ၏ `E130` စာကြောင်း (လိုင်းနံပါတ်နှင့်တကွ)။ Argument များ
  literal မဟုတ်လျှင် `E177`။ Registration ကိုယ်တိုင် run-time တွင် ဘာမှ
  မလုပ်သဖြင့် code တစ်လုံး မထုတ်ပါ။
- **`server-request` object** (`src/runtime/request.rs`): `rt_server_request`
  သည် အကွက် ၇ ခု (`method`/`နည်းလမ်း`၊ `path`/`လမ်း`၊ `query`/`မေးခွန်း`၊
  `query_params`/`မေးခွန်းအပိုင်း`၊ `path_params`/`လမ်းအပိုင်း`၊
  `body`/`ကိုယ်ထည်`၊ `headers`/`ခေါင်းစီး`) ကို interpreter ၏ အစီအစဉ်အတိုင်း
  တည်ဆောက်သည်။ `rt_server_decode_range`/`rt_server_decode` က `%XX` ကို
  ပြန်ဖြေပြီး query အတွက် `+` ကို space အဖြစ် ယူသည်။
  `rt_server_query_pairs` က query ကို `&`/`=` ဖြင့် ခွဲ၍ နှစ်ဖက်လုံး decode
  လုပ်သည်။ `rt_server_dict_from_pairs` က pair block ကို dict အဖြစ် ပြောင်း
  သည် (အမည် ထပ်လျှင် နေရာ မပြောင်း၊ တန်ဖိုး အသစ် — `pairs_to_dict` အတိုင်း)။

## ၂။ ဘယ်လို လုပ်ဆောင်သနည်း

Interpreter တွင် route တစ်ခုသည် run-time ဇယား ထဲ ဝင်သည်။ Compiled
program တွင် ဇယား မရှိသေးသဖြင့် route များကို **build time** တွင်
စုစည်းသည်။ `akk build` သည် MIR ကို ဖတ်ပြီး `routes::collect` ကို
မည်သည့် code မဆို မထုတ်မီ ခေါ်သည်; ထို function သည် interpreter ၏
`add_server_route` စစ်ဆေးမှုအားလုံးကို အတိအကျ ပြန်လုပ်သည်။ ထို့ကြောင့်
ငြင်းဆိုမှု စာကြောင်းများသည် interpreter နှင့် စကားလုံးတိုင်း တူသည်။

စစ်ပြီးသော ဇယားကို executable ၏ data အပိုင်းထဲ ထည့်သည် — route အရေအတွက်၊
ပြီးလျှင် route တစ်ခုစီ၏ method၊ path၊ shape၊ handler နှင့် လိုင်းနံပါတ်
(string များကို address အဖြစ်)။ ထို data ကို ယခုတိုင် မည်သည့် code မှ
မဖတ်ရသေးပါ; အဆင့် ၄ ၏ dispatch က ဖတ်မည်။

Route တစ်ခု မှတ်ခြင်းသည် run-time တွင် ဘာမှ မပြောင်းလဲပါ — `serve` သာ
ဇယားကို ဖတ်သည်။ ထို့ကြောင့် route များ မှတ်ပြီး `serve` မခေါ်သော
ပရိုဂရမ်သည် interpreter နှင့် compiled executable နှစ်ခုလုံးတွင် ဘာမှ
မရေးဘဲ အတူတူ ပြီးဆုံးသည်။

`server-request` object ကို ယခုတိုင် မည်သည့် language statement မှ
မခေါ်ရသေးပါ (`serve` မရှိသေးသဖြင့်)။ သို့သော် ၎င်း၏ ပုံစံကို
စမ်းသပ်မှုက တိုက်ရိုက် သက်သေပြသည် — request တစ်ခုကို TCP ဖြင့် ပို့ပြီး
object ၏ `repr` ကို interpreter ၏ `server_request_value` မှ ထွက်သည့်
စာသားနှင့် byte တိုင်း နှိုင်းယှဉ်သည်။

## ၃။ ဥပမာ

```akk
နည်းပညာများ ဆာဗာ ကို သုံးမည်။

fn greeting(req) {
    return "မင်္ဂလာပါ";
}

ဆာဗာ ၏ ရယူ("/hello", "greeting") ကို လုပ်ပါ။
ဆာဗာ ၏ ပို့("/users/:id", "greeting") ကို လုပ်ပါ။
ဆာဗာ ၏ လမ်းကြောင်း("GET", "/users/:id/posts/:post", "greeting") ကို လုပ်ပါ။
```

`akk build` သည် ဤပရိုဂရမ်ကို ယခု လက်ခံသည် (ယခင် `E177`)။ Run
လုပ်လျှင် ဘာမှ မရေးဘဲ ရပ်သည် — `serve` မပါသေးပါ။

Interpreter က ဤ request အတွက် ဆောက်သည့် object (compiled runtime က
ထို byte တိုင်း ထုတ်သည်):

```text
server-request {
  method: "GET", နည်းလမ်း: "GET",
  path: "/a/b", လမ်း: "/a/b",
  query: "x=1&y=2", မေးခွန်း: "x=1&y=2",
  body: "", ကိုယ်ထည်: "",
  headers: "Host: example\n", ခေါင်းစီး: "Host: example\n",
  path_params: {"id": "42"}, လမ်းအပိုင်း: {"id": "42"},
  query_params: {"x": "1", "y": "2"}, မေးခွန်းအပိုင်း: {"x": "1", "y": "2"}
}
```

## ၄။ ငြင်းဆိုမှုများ

| ရေးထားသည့် အရာ                                    | ရလဒ်                                                     |
| ------------------------------------------------- | -------------------------------------------------------- |
| `ဆာဗာ ၏ ဆောင်ရွက်(8080)` / `serve`                | `E177` — dispatch နှင့် listener loop မပါသေးပါ (အဆင့် ၄) |
| path/method/handler ကို run time တွင် တွက်ခြင်း   | `E177` — ဇယားကို build time တွင် ဆောက်သည်                |
| method စာလုံးကြီး မဟုတ်ခြင်း                      | `E130` — interpreter ၏ စာကြောင်းအတိအကျ                   |
| path က `/` ဖြင့် မစခြင်း                          | `E130`                                                   |
| program ထဲ မရှိသော handler                        | `E130`                                                   |
| `:name` တစ်ခုတည်း နှစ်ခါ / အမည် မပါ               | `E130`                                                   |
| shape တူ route နှစ်ခု (`/u/:id` နှင့် `/u/:name`) | `E130`                                                   |

`E130` များကို build time တွင် စစ်သည် — interpreter က ထို registration
_အလုပ်လုပ်သည့်_ အချိန်တွင် ဖြစ်သည်။ ထို့ကြောင့် compiled build သည်
ပိုတင်းကျပ်သည်; မည်သည့်အခါမျှ ကွဲပြားသော အဖြေ မပေးပါ။

## ၅။ parity နှင့် စမ်းသပ်မှု

- `backend::routes::table_check` — ၅ ခု: literal-vs-param၊ shape တူ route
  ငြင်းဆိုမှု (တူညီသော shape ကို method မတူလျှင် လက်ခံ)၊ method/path/
  handler/placeholder ငြင်းဆိုမှုများ၊ run-time path → `E177`၊ server မ
  import လျှင် route မရှိ။
- `runtime::request::request_check` — ၃ ခု: request တစ်ခုကို TCP ဖြင့်
  ပို့၍ object ၏ `repr` ကို interpreter နှင့် နှိုင်းယှဉ် (path param တစ်ခု၊
  query pair နှစ်ခု)၊ query မရှိ/param မရှိ → အလွတ် dict နှစ်ခု၊
  `%E1%80%99` နှင့် `a+b%2Bc` ပါသော query (percent-decode နှင့် `+`)။
- `tests/native`: `the_server_library_refuses_only_serving` — `serve` ကို
  `E177` ဖြင့် ငြင်းဆဲ၊ route fixture (`server_routes_ok.akk`) ကို လက်ခံပြီး
  interpreter နှင့် output/exit status တူ။
- Runtime unit test များ (socket၊ HTTP၊ PE၊ `request`) နှင့် native
  suite အားလုံး အောင်။

## ၆။ သိထားရန် ကန့်သတ်ချက်များ

- ဤဗားရှင်းတွင် server တစ်ခု **မဖွင့်နိုင်ပါ** — `serve` ကို `E177` ဖြင့်
  ငြင်းဆဲသည်။ ထို့ကြောင့် `404`/`405`/`Allow`၊ `HEAD` ကိုင်တွယ်မှု၊
  per-request log နှင့် response writer များ မပါသေးပါ။
- Route များကို build time တွင် စစ်သဖြင့် ဘယ်တော့မှ မ run သည့် function
  ထဲက ထပ်နေသော route တစ်ခုသည် build ကို ရပ်စေသည် (interpreter က မ
  ရပ်ပါ)။ ၎င်းသည် ပိုတင်းကျပ်သော ငြင်းဆိုမှုသာ; မှားသော code မထုတ်ပါ။
- Linux socket/HTTP path ကို ဤ Windows host တွင် compile သာ လုပ်နိုင်သည်၊
  run-test မလုပ်နိုင်ပါ။
- `server-request` object ကို ယခုတိုင် မည်သည့် statement မှ မခေါ်ရသေးပါ;
  ၎င်း၏ စမ်းသပ်မှုသည် runtime ကို တိုက်ရိုက် ခေါ်သည်။

## ၇။ ဖိုင် ပြောင်းလဲမှု

အသစ်:

- `src/runtime/http.rs` — request parser နှင့် helper လေးခု + စမ်းသပ်မှု ၄ ခု
- `src/backend/routes.rs` — build-time route table + စမ်းသပ်မှု ၅ ခု
- `src/runtime/request.rs` — `server-request` object + စမ်းသပ်မှု ၃ ခု
- `tests/native/fixtures/server_routes_ok.akk`

ပြောင်း:

- `src/runtime/mod.rs` — `http`၊ `request` module များ ချိတ်ခြင်း
- `src/backend/mod.rs` — `routes` module
- `src/backend/x86_64/gen.rs` — `routes::collect` ကို code မတိုင်မီ ခေါ်ခြင်း၊
  registration အတွက် code မထုတ်ခြင်း
- `src/backend/x86_64/mod.rs` — registration သည် တန်ဖိုး မပေးကြောင်း
- `src/stdlib/mod.rs` — registration ခြောက်မျိုး လက်ခံခြင်း
- `src/interp/mod.rs` — parity အတွက် `server_request_repr` (test-only)
- `tests/native/main.rs`၊ `src/stdlib/server/README.md`
- `Cargo.toml`၊ `Cargo.lock` — 3.1.9-alpha.6

## ၈။ အဆင့်မြှင့်နည်း

```sh
akk update v3.1.9-alpha.6
akk --version         # akk 3.1.9-alpha.6
```

`serve` ကို ယခုတိုင် မခေါ်ပါနှင့် — `E177` ဖြင့် ငြင်းမည်။ လမ်းကြောင်း
မှတ်ခြင်းများကို ယခု ရေးထားနိုင်ပြီး build လုပ်နိုင်သည်။

---

# Akkhara `v3.1.9-alpha.5` — ထွက်ရှိမှု မှတ်တမ်း

**ထွက်ရှိသည့် ရက်စွဲ:** ၂၀၂၆ ဒီဇင်ဘာ ၁
**အထူးအဆင့် (tag):** `v3.1.9-alpha.5`

ဤဗားရှင်းတွင် native backend သည် **`ဆာဗာ` (server)** library ၏
တန်ဖိုးပိုင်းကို ပံ့ပိုးပါသည် — `အဖြေ`၊ `ခေါင်းစီးထည့်` နှင့် `ပြန်ညွှန်း`
(interpreter နှင့် stdout၊ stderr၊ exit status ဘိုက်တိုင်း တူညီ)။
ယခင်က ဤ import ကို `E176` ဖြင့် ငြင်းခဲ့သည်။ `ဆောင်ရွက်`/`serve`
အပါအဝင် လမ်းကြောင်း မှတ်ခြင်း function များကို ရိုးသားစွာ `E177` ဖြင့်
ငြင်းဆဲ ဖြစ်သည် (socket နှင့် handler dispatch မပါသေးပါ — အပိုင်း ၉)။

ဤဗားရှင်းသည် native `akk build` backend တွင် **destructuring**
(`[a, b] = value` နှင့် `(a, b) = value`) ကို ထည့်သွင်းပါသည်။ ယခင်
အထိ ဤ statement ကို IR က မော်ဒယ်မလုပ်နိုင်သဖြင့် `E176` ဖြင့်
ငြင်းဆိုခဲ့သည်။ ယခု MIR တွင် ကိုယ်ပိုင် instruction အဖြစ် ပါလာပြီး
interpreter နှင့် stdout၊ stderr နှင့် exit status အတိအကျ တူညီပါသည်။
run-time `E155` တွင် error စာကြောင်းကို အတိအကျ ရေးသည် — interpreter က
ထို့နောက် ထပ်ဆောင်း ပြသော source ကိုးကားချက် အကွက်ကို မရေးပါ
(compiled program တွင် run time ၌ source စာသား မပါသဖြင့်)။

ထို့အပြင် ဤဗားရှင်းတွင် native backend သည် **class နှင့် အရာဝတ္ထု**ကို
ပံ့ပိုးပါသည် — `ပုံသေ` class၊ constructor၊ `အတု field သည် value ဖြစ်၏။`၊
`obj ၏ field` ဖတ်ခြင်း၊ `print`/`str`/`{…}` တွင် interpreter ၏ repr အတိအကျ
နှင့် အကွက် မရှိလျှင် `E082`၊ အရာဝတ္ထု မဟုတ်လျှင် `E083`။ အသေးစိတ်ကို
အပိုင်း ၈ တွင် ဖတ်ပါ။

ထို့အပြင် ဤဗားရှင်းတွင် native backend သည် **`အချိန်`** (နာရီနှင့်
စောင့်ခြင်း)၊ **`ဂျေဆန်`** (JSON ဖတ်ခြင်း၊ ရေးခြင်း၊ အလှဆင်ခြင်း၊
member ရယူခြင်း) နှင့် **`ဖိုင်`** (ဖိုင်ဖတ်ခြင်း၊ ရေးခြင်း၊ စာရင်းခြင်း)
library သုံးခုကို ပံ့ပိုးပါသည် — ယခင်က ဤ import များကို `E176` ဖြင့်
ငြင်းခဲ့သည်။ အသေးစိတ်ကို အပိုင်း ၇ တွင် ဖတ်ပါ။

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
  method အမည်ဖြင့် ခေါ်ခြင်း၊ library (`E176`)၊ `input()`၊ parameter ၆ ခုထက် ပို၊ `null`၊
  စာသားထဲ အက္ခရာ ရေးခြင်း၊ အလွတ် ခွဲခြားစာသားဖြင့် `split` စသည် —
  ယခင်အတိုင်း `E177` ဖြင့် ဆက်လက် ငြင်းဆဲ ဖြစ်သည်။

## ၅။ parity နှင့် စမ်းသပ်မှု

- `tests/fixtures/destructure_forms.akk` သည် ယခင် `refuse E176` မှ
  **match** သို့ ပြောင်းလာသည် — ယခု corpus fixture တွင် native build နှင့်
  interpreter ကွာဟမှု မရှိပါ။ `tests/parity/expectations.txt` တွင်
  match ၂၇၊ refuse ၃၂ (fixture ၅၉) — `objects` နှင့် `object_errors`
  နှစ်ခုလည်း match အဖြစ် ပါသည်။ ယခု `server_values` နှင့်
  `server_bad_status` ပါလာသဖြင့် **match ၂၉၊ refuse ၃၂
  (fixture ၆၁)** ဖြစ်သည်။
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
  `tests/native/` ၂၆၊ `tests/parity/` ၃ — စုစုပေါင်း **၄၁၉** အားလုံး
  အောင်မြင်၊ ကျရှုံးမှု မရှိ။
- Native fixture အသစ် ၂ ခု (`destructure.akk`၊ `destructure_count.akk`)
  ဖြင့် စုစုပေါင်း fixture အရေအတွက် ၅၃ မှ **၅၅** သို့ တက်ပြီး၊ ယခု
  `objects.akk` ဖြင့် **၅၆**၊ ယခု `server_values.akk` နှင့်
  `server_bad_status.akk` ဖြင့် **၆၁** ဖြစ်သည်။
  `tests/native/fixtures/` တွင် stray `.exe` သို့မဟုတ် `build/`
  directory မကျန်ပါ။ `akk --version` သည် `akk 3.1.9-alpha.5` ဟု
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

### ၇.၇ `ဖိုင်` (file)

ယခင်က `ဖိုင်` ကို တင်သွင်းလျှင် `E176` ဖြင့် ငြင်းခဲ့သည်။ ယခု function
ရှစ်ခုလုံး native တွင် အလုပ်လုပ်ပြီး interpreter နှင့် stdout၊ stderr၊
exit status တူညီသည်။

- `ဖတ်(လမ်း)` — ဖိုင်တစ်ခုလုံးကို UTF-8 စာသားအဖြစ်။
- `လိုင်းများ(လမ်း)` — စာကြောင်းများ၏ စာရင်း (`\n` နှင့် `\r\n` နှစ်မျိုးလုံး)။
- `ရေး(လမ်း၊ တန်ဖိုး)` — ဖိုင်ကို အသစ်ဖန်တီး သို့မဟုတ် ဖြတ်ပြီး ရေးသည်။
- `ထပ်(လမ်း၊ တန်ဖိုး)` — ရှိပြီးသား ဖိုင်တွင် ဆက်ရေးသည်။
- `ရှိ(လမ်း)` — ရှိ/မရှိ (`True`/`False`)။
- `စာရင်း(ဖိုဒါ)` — ဖိုဒါထဲက အမည်များ၊ အစီအစဉ်တကျ (`.` နှင့် `..` မပါ)။
- `အရွယ်(လမ်း)` — ဘိုက်အရေအတွက်။
- `ဖျက်(လမ်း)` — ဖိုင်ကို ဖျက်သည်။

မြန်မာစာ ဖိုင်အမည်များ တကယ် အလုပ်လုပ်သည် — Windows တွင် လမ်းကြောင်းကို
UTF-16 အဖြစ် ပြောင်းပြီး `CreateFileW`/`FindFirstFileW` ကို ခေါ်သည်။
Linux တွင် `open`၊ `read`၊ `write`၊ `stat`၊ `access`၊ `unlink` နှင့်
`getdents64` syscall များကို တိုက်ရိုက် ခေါ်သည်။ ဖိုင်စာသားကို UTF-8
အဖြစ် တိုက်ရိုက် စစ်ဆေးသည်။

မအောင်မြင်လျှင် interpreter ၏ စာကြောင်းအတိုင်း အတိအကျ ရေးသည် —
`E140` (ဖတ်)၊ `E141` (ရေး/ထပ်)၊ `E142` (ဖျက်၊ အဆုံးတွင် `(လမ်း)` ပါ)၊
`E143` (စာရင်း)၊ `E145` (အရွယ်)။ လိုင်းနံပါတ်၊ ကိုးကားထားသော
လမ်းကြောင်းနှင့် စနစ်၏ အကြောင်းရင်း ပါသည် — Windows တွင်
`FormatMessageW` စာသား (Rust ၏ `std::io::Error` ပြသည့် အတိုင်း)၊
Linux တွင် `strerror` စာသား။ UTF-8 မဟုတ်သော ဖိုင်ကို
`"<လမ်း> is not valid UTF-8 text"` ဖြင့် ငြင်းသည်။ ဤ error များကို
`စမ်းရန်`/`E140 ကို ဖမ်းပါ` ဖြင့် ဖမ်းနိုင်သည်။

ငြင်းဆိုမှုများ — လမ်းကြောင်းသည် စာသား မဟုတ်လျှင်၊ ရေးမည့် တန်ဖိုးသည်
စာရင်း/အစု/အဘိဓာန် ဖြစ်နေလျှင် (interpreter က ၎င်းတို့ကို `display`
ဖြင့် ရေးသည်)၊ သို့မဟုတ် တန်ဖိုး၏ kind ကို build အချိန်တွင် မသိလျှင်
build က `E177` ဖြင့် ရိုးသားစွာ ငြင်းသည်။

`MirInst::LibCall` တွင် ယခု မူရင်း လိုင်းနံပါတ် ပါလာသည် — အထက်ပါ
error စာကြောင်းများတွင် `လိုင်း N` ပါနိုင်ရန်။

စမ်းသပ်မှု — `tests/native/main.rs` ၏
`the_file_library_matches_the_interpreter` (case ၆ ခု × `--opt`/`--no-opt`:
round-trip၊ မြန်မာ အမည်၊ ဖိုဒါစာရင်း၊ `E140`၊ `E142`၊ UTF-8 မမှန်)။
`tests/parity/expectations.txt` တွင် `file_lib` သည် ယခု **match**
(`ဖိုင်` ကို native က ကိုင်တွယ်သည်)။ ဖိုင်အသစ်—
`src/runtime/file.rs`၊ `src/stdlib/mod.rs` နှင့် `src/ir/{hir,mir,lower}.rs`
(လိုင်း slot)။

---

## ၈။ class နှင့် အရာဝတ္ထု (native)

ယခင်က `ပုံသေ` class နှင့် ၎င်း၏ အရာဝတ္ထုကို native build တွင် `E176`/`E177`
ဖြင့် ငြင်းခဲ့သည်။ ယခု အောက်ပါ အရာများ အလုပ်လုပ်ပြီး interpreter နှင့်
stdout၊ stderr နှင့် exit status တိုက်ရိုက် တူညီသည်။

- `ပုံသေ Point(x, y) သည် အလုပ် Point သည် … ပြီး။ ပြီး။` — class နှင့်
  ၎င်း၏ constructor (class ၏ ပထမ method)။
- `p သည် Point(3, 4) ဖြစ်၏။` — constructor ခေါ်ခြင်းသည် အရာဝတ္ထုကို
  ပြန်ပေးသည်။
- `အတု x သည် x ဖြစ်၏။` — constructor အတွင်းမှ အကွက် သတ်မှတ်ခြင်း။
  `အတု` ကို MIR တွင် constructor ၏ ပထမ parameter အဖြစ် ကိုင်တွယ်သည်။
- `x = p ၏ x;`၊ `print(p ၏ y);` — အကွက် ဖတ်ခြင်း။
- `p ကို ဖော်ပြပါ။`၊ `print(p)`၊ `str(p)`၊ `"… {p}"` — interpreter ၏
  repr၊ ဥပမာ `Point {x: 3, y: 4}`။ အကွက်များသည် သတ်မှတ်သည့် အစီအစဉ်
  အတိုင်း ထွက်ပြီး အကွက်ထဲက စာသားကို `"…"` ဖြင့် ရေးသည်။

error နှစ်ခုကို run time တွင် အတိအကျ ရေးသည် (interpreter ၏ စာကြောင်း
ဘိုက်တိုင်း တူညီ၊ `စမ်းရန်`/ဖမ်းပါ ဖြင့်လည်း ဖမ်းနိုင်သည်) —

```
E082 လိုင်း 7 တွင် အရာဝတ္ထု ၌ "z" ဆိုသော အကွက် မရှိပါ။
E083 လိုင်း 2 တွင် ကိန်းပြည့် အပေါ် "၏" / "." ဖြင့် အကွက် ဖတ်၍မရပါ (Object တစ်ခု ဖြစ်ရပါမည်)။
```

### ၈.၁ ဒီဇိုင်း

- **ကိုယ်စားပြုပုံ။** အရာဝတ္ထုတစ်ခုသည် လေးလုံးသော heap block —
  `[tag=TAG_OBJECT][class အမည် descriptor][ပထမ အကွက်][နောက်ဆုံး အကွက်]`။
  အကွက်တစ်ခုသည် နောက်တစ်ခုကို ညွှန်သော လေးလုံး block —
  `[next][အကွက် အမည် descriptor][tag][word]`။ ထို့ကြောင့် အကွက်များ၏
  အစီအစဉ်သည် သတ်မှတ်သည့် အစီအစဉ်အတိုင်း ရှိပြီး repr လည်း ထိုအတိုင်း
  ထွက်သည်။ အမည်သည် သာမန် string descriptor ဖြစ်သဖြင့် မြန်မာ အမည်များကို
  `rt_cmp_str` က ဘိုက်အလိုက် နှိုင်းယှဉ်သည် — သီးခြား ဇယား မလိုပါ။
- **IR။** `src/ir/hir.rs` တွင် `HirExpr::Field` နှင့်
  `HirStmt::NewObject`၊ `src/ir/mir.rs` တွင် `MirInst::NewObject`၊
  `MirInst::Field` နှင့် `MirInst::StoreField`။ `src/ir/lower.rs` က
  class တစ်ခုလျှင် constructor ကို `<Class>` အမည်ရှိ function အဖြစ်
  ချပြီး `အတု` ကို ပထမ parameter အဖြစ် ဖြတ်ပေးသည်။
- **Analyzer။** `Kind::Object` အသစ်။ အကွက် ဖတ်ခြင်း၏ ရလဒ်သည်
  **dynamic pair** ဖြစ်သည် (အကွက်ထဲမှာ ဘာရှိသည်ကို run time မှသာ သိ)။
  ထို pair ကို `print`၊ `str`၊ နှိုင်းယှဉ်ခြင်း မဟုတ်သော နေရာများတွင်
  သုံးသည်။
- **Codegen။** `rt_obj_new`၊ `rt_obj_get`၊ `rt_obj_set`၊ `rt_obj_to_str`။
  အကွက် ဖတ်ပြီးတိုင်း `CheckError` ကို ချသည် — `E082`/`E083` သည်
  ထို နေရာတွင် ဖြစ်ပေါ်သော raise ဖြစ်သဖြင့် `စမ်းရန်`/`ဖမ်းပါ`
  အတိုင်း unwind ဖြစ်သည်။
- **Runtime။** `src/runtime/object.rs` အသစ်။ repr ကို string builder ထဲ
  ရေးပြီး `print`၊ `str(obj)` နှင့် `{obj}` သုံးမျိုးလုံး တူညီသော
  စာသားကို ရသည်။ စုစည်းမှုထဲ ပါနေသော အရာဝတ္ထုကိုလည်း
  `rt_join_repr`/`rt_print_value` က ထို repr ဖြင့် ရေးသည်။

### ၈.၂ ငြင်းဆိုမှုများ

- **အကွက် တန်ဖိုးအပေါ် တွက်ချက်မှု** — အကွက် ဖတ်ခြင်းသည် dynamic
  pair ဖြစ်သဖြင့် `p ၏ x + 1` ကို `E177` ဖြင့် ငြင်းသည် (dynamic
  တန်ဖိုးအပေါ် တွက်ချက်မှုကို ဤ slice တွင် မထည့်ရသေး)။ ဖတ်ပြီး
  `print`/`str`/စာသား အဖြစ် ပြခြင်းသာ ရသည်။
- **method အမည်ဖြင့် ခေါ်ခြင်း** — interpreter ကလည်း class ၏ ပထမ
  method (constructor) ကိုသာ သုံးသည်။ ထို့ကြောင့် native တွင်လည်း
  ထို အတိုင်း ဖြစ်သည်။
- အရာဝတ္ထုကို စာရင်း/အစု/dict ထဲ ထည့်ခြင်းနှင့် `==` ဖြင့်
  နှိုင်းယှဉ်ခြင်းကို ယခင် စည်းမျဉ်းအတိုင်း `E177` ဖြင့် ငြင်းသည်။

### ၈.၃ စမ်းသပ်မှု

- `tests/fixtures/objects.akk` — parity တွင် **match**။ class နှစ်ခု၊
  constructor၊ အကွက်ဖတ်ခြင်း၊ `print`၊ `str` နှင့် `{…}`။
- `tests/fixtures/object_errors.akk` — parity တွင် **match**; အကွက်
  မရှိလျှင် `E082` စာကြောင်းနှင့် exit 1 ကို ဘိုက်တိုင်း တိုက်စစ်သည်။
- `tests/native/main.rs` ၏ `objects` case — `--opt`/`--no-opt` နှစ်မျိုးလုံး
  interpreter output နှင့် တိုက်ရိုက် နှိုင်းယှဉ်သည်။
- `tests/cli.rs` ၏ `objects`/`object_errors` case — interpreter ၏ exit code၊
  stdout နှင့် error code ကို စစ်သည်။

---

## ၉။ `ဆာဗာ` (server) — တန်ဖိုးပိုင်း (native)

ယခင်က `နည်းပညာများ ဆာဗာ ကို သုံးမည်။` ကို native build တွင် `E176`
(import ငြင်းဆိုမှု) ဖြင့် ရပ်ခဲ့သည်။ ယခု import ကို လက်ခံပြီး library ၏
**တန်ဖိုးပိုင်း** — handler တစ်ခု ပြန်ပေးမည့် response တန်ဖိုး — ကို
interpreter နှင့် ဘိုက်တိုင်း တူညီစွာ ဖန်တီးသည်။

- `ဆာဗာ ၏ အဖြေ(status, body[, content_type])` / `server.reply(...)` —
  `server-response` အရာဝတ္ထု။ အကွက်များသည် interpreter ၏ အစီအစဉ်အတိုင်း၊
  အမည် နှစ်မျိုးလုံးဖြင့် — `status`/`အခြေအနေကုဒ်`၊ `body`/`အကြောင်းအရာ`၊
  `content_type`/`အမျိုးအစား`၊ `headers`/`ခေါင်းစီး`။ `body` သည် မည်သည့်
  တန်ဖိုးမဆို ဖြစ်ပြီး `display` စည်းမျဉ်းအတိုင်း စာသား ဖြစ်သည်
  (`42` သည် `"42"`)။ content type မပေးလျှင်
  `text/plain; charset=utf-8`။
- `ဆာဗာ ၏ ခေါင်းစီးထည့်(response, name, value)` — မူလ response ကို
  မပြောင်းဘဲ မိတ္တူ အသစ်တစ်ခု ဖန်တီးပြီး ခေါင်းစီး တစ်ခု ထပ်ထည့်သည်။
  အမည် ထပ်နေလျှင် နေရာ မပြောင်းဘဲ တန်ဖိုး အသစ် ဖြစ်သည် (dict ၏
  စည်းမျဉ်းအတိုင်း)။ ထို့ကြောင့် `ခေါင်းစီး(ရလဒ်, ...)` လုပ်ပြီးနောက်
  မူလ တန်ဖိုးတွင် ခေါင်းစီး အသစ် မပါပါ။
- `ဆာဗာ ၏ ပြန်ညွှန်း(url[, status])` — ၃၀၂ (သို့) ပေးထားသော 3xx၊
  ကိုယ်ထည် မရှိ၊ content type မရှိ၊ `Location` ခေါင်းစီး တစ်ခု။
- မှားသော status (100–599 / 300–399 ပြင်ပ) သို့မဟုတ် response မဟုတ်သော
  တန်ဖိုးကို `E129` ဖြင့် run time တွင် ငြင်းသည် — စာကြောင်းသည်
  interpreter ၏ စာကြောင်းနှင့် ဘိုက်တိုင်း တူညီပြီး `စမ်းရန်`/`ဖမ်းပါ`
  ဖြင့် ဖမ်းနိုင်သည် (uncaught ဖြစ်လျှင် exit 1)။

### ၉.၁ ဒီဇိုင်း

- **Runtime။** `src/runtime/server.rs` အသစ် — `rt_server_reply`၊
  `rt_server_redirect` နှင့် `rt_server_header`။ သုံးခုလုံးသည်
  `rt_obj_new`/`rt_obj_set` ဖြင့်သာ အရာဝတ္ထု တည်ဆောက်သည်
  ဖြစ်သဖြင့် `print`၊ `str`၊ `{…}` နှင့် `r ၏ body` အားလုံး
  ယခင် object အလွှာအတိုင်း အလုပ်လုပ်သည်။
- **`header`။** အကွက်များကို `rt_obj_get` ဖြင့် ဖတ်ပြီး ခေါင်းစီး dict ကို
  အရှည် တစ်ခု ပိုသော dict အသစ်အဖြစ် ကူးကာ အတွဲ တစ်ခု ထည့်သည် —
  မူလ အတွဲများ၏ အစီအစဉ် တိတိကျကျ ကျန်သည်။
- **Codegen။** `src/backend/x86_64/gen.rs` က ကိုယ်ထည် (သို့)
  ခေါင်းစီး တန်ဖိုး၏ `tag` နှင့် `word` ကို အတွဲအနေဖြင့် ပေးသည် —
  တန်ဖိုးသည် dynamic (အကွက် ဖတ်ခြင်း၏ ရလဒ်) ဖြစ်လျှင် tag ကို
  pair ထဲမှ ဖတ်သည်။ content type မပါလျှင်
  `text/plain; charset=utf-8` ကို intern လုပ်ပြီး ပေးသည်။
- **Analyzer။** `reply`/`redirect`/`header` ၏ ရလဒ်သည် `Kind::Object`။
  status နှင့် content type ၏ kind ကို ကြိုတင် သတ်မှတ်သည်။

### ၉.၂ ငြင်းဆိုမှုများ

- `get`၊ `post`၊ `put`၊ `delete`၊ `patch`၊ `route` နှင့် `serve`
  (ရယူ၊ ပို့၊ အစားထိုး၊ ဖျက်၊ ပြင်ဆင်၊ လမ်းကြောင်း၊ ဆောင်ရွက်) ကို
  `E177` ဖြင့် ငြင်းသည်။ ဤ slice တွင် listening socket မရှိသေးပြီး
  runtime loop မှ compiled handler ကို အမည်ဖြင့် ပြန်ခေါ်သည့် လမ်း
  မရှိပါ။ ထို့ကြောင့် route table၊ 404/405/Allow၊ 400/413၊ HEAD
  ကိုင်တွယ်မှုနှင့် တောင်းဆိုမှု တစ်ခုလျှင် log လိုင်း — မပါသေးပါ။
  ထို အပိုင်းကို မလုပ်နိုင်သေးကြောင်း ရိုးသားစွာ ငြင်းခြင်းက
  တိတ်တဆိတ် မှားသော ဆာဗာ မ run စေရန် ကာကွယ်သည်။
- `https://` နှင့် Linux GUI တို့အတွက် ယခင် ငြင်းဆိုမှုများ
  အတိုင်း ဖြစ်သည်။

### ၉.၃ စမ်းသပ်မှု

- `tests/fixtures/server_values.akk` — parity တွင် **match**။ `reply`
  နှစ်မျိုး၊ dynamic ကိုယ်ထည်၊ `header` သုံးခု (အမည် ထပ်ခြင်း အပါ) နှင့်
  `redirect` နှစ်မျိုး။
- `tests/fixtures/server_bad_status.akk` — parity တွင် **match**;
  `E129` စာကြောင်းနှင့် exit 1 ကို ဘိုက်တိုင်း တိုက်စစ်သည်။
- `tests/native/main.rs` ၏ `the_server_library_refuses_serving` — `serve`
  နှင့် လမ်းကြောင်း မှတ်ခြင်း (`ရယူ`) ကို `E177` ဖြင့် ငြင်းကြောင်း
  build-only စစ်သည် (interpreter သည် `serve` တွင် ရပ်စောင့်နေမည်
  ဖြစ်သဖြင့် fixture အဖြစ် မထားပါ)။
- `tests/native/main.rs` ၏ `server_values` case — `--opt`/`--no-opt`
  နှစ်မျိုးလုံး interpreter output နှင့် တိုက်ရိုက် နှိုင်းယှဉ်သည်။
- `tests/server/` — `servercheck.py` နှင့် probe နှစ်ခု (`probe_my.akk`၊
  `probe_eng.akk`)။ အပြင်ဘက် HTTP client မှ တောင်းဆိုမှု ပုံစံ ၂၁ မျိုးကို
  စာလုံးပေါင်း နှစ်မျိုးဖြင့် ပို့ပြီး (စုစုပေါင်း ၄၂ ခု) status၊ ကိုယ်ထည်၊
  `Content-Type`၊ handler ၏ ကိုယ်ပိုင် ခေါင်းစီး၊ `Allow`၊ `Location`၊
  `HEAD` ၏ `Content-Length` နှင့် ဆာဗာ၏ log လိုင်းများကို စစ်သည်။
  စာလုံးပေါင်း နှစ်မျိုး တူညီသော အဖြေ မပေးလျှင် ကျရှုံးသည်။
  `cargo test` ၏ အပြင်တွင် လက်ဖြင့် run သည် —
  `python tests/server/servercheck.py` (သို့) `AKK=<akk> python …`။

---

## အဆင့်မြှင့်နည်း

```bash
akk update            # နောက်ဆုံး ဗားရှင်းသို့
akk update v3.1.9-alpha.5
akk --version         # akk 3.1.9-alpha.5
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
