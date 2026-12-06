# လုပ်ငန်းစဉ် — bytecode VM ကို ဖြုတ်ပြီး native-only လုပ်ခြင်း

**ရည်ရွယ်:** project `akk build` ကို native backend ဖြင့် ထုတ်နိုင်အောင် ပြီးမှ
`src/vm/` (၆,၅၀၇ လိုင်း) နှင့် `akk --vm` ကို ဖြုတ်ခြင်း။ ထိုအခါ `App`,
`request`, `server` ပါသော ပရောဂျက်ကိုလည်း `akk build` ဖြင့် ထုတ်နိုင်မည်
(ယခု `E170` ဖြင့် ငြင်းနေသည်)။

**မဖြုတ်ရမည့်အရာ:** အသုံးပြုသူက ဖြုတ်ခိုင်းသည်အထိ `tests/` ကို မဖျက်ရ၊
assertion ကို အားနည်းအောင် မပြင်ရ။ စမ်းသပ်မှု reference ပျောက်သွားလျှင်
အမှန်ရလဒ်ကို golden အဖြစ် မှတ်ပြီး ရှင်းလင်းစွာ ရေးရမည်။
commit/push/tag ကို အသုံးပြုသူ ခွင့်ပြုမှသာ လုပ်ရမည်။

---

## အခြေခံ အချက်အလက် (စစ်ပြီး)

| အရာ | ယခု အခြေအနေ |
|---|---|
| `akk <file>` | native compile + run (`run_source` → `run_native`) |
| `akk build <file>` | native exe (backend တိုက်ရိုက်) |
| `akk build` (project) | **bytecode bundle** — akk ၏ မိတ္တူ + header + bytecode (`src/cli/build.rs` ~449) |
| `build/<name>` ကို run | `bundle::probe()` → `run_bundle_bytecode` → `Vm::streaming` |
| `akk --vm <file>` | VM ပေါ် တိုက်ရိုက် run (`run_bytecode`) |
| script `use` (`Tools.akk`) | VM တွင်သာ; native တွင် `E177` "libraries are outside the slice" |
| `tests/bundle.rs` | ၁,၅၈၁ လိုင်း၊ `--vm` reference ၃၉ ကြိမ် |

**စစ်ပြီး ရလဒ်:** `akk run <file>` ဖြင့် `App` သုံးသော ဖိုင်ကို run ကြည့်ပြီး —
native build ဖြစ်ပြီး (`Compiled in 1.215s`) output မှန်ကန်စွာ ထွက်သည်။
**သို့သော် bug တစ်ခု တွေ့သည်:** `build/` folder မရှိသေးသော ဖိုဒါတွင်
`akk run <file>` သည် `E168 ".\build\<name>.exe" ကို ရေး၍မရပါ - The system
cannot find the path specified.` ဖြင့် ကျသည် (folder ရှိလျှင် အောင်သည်)။
အဆင့် ၃ တွင် `build/` ကို ဖန်တီးရမည်။

**အဓိက အတားအဆီး:** native backend သည် `use` ဖြင့် ယူသော **script library**
များကို မပံ့ပိုးပါ (`src/backend/x86_64/mod.rs:1645` — "no function with that
name in this file; libraries are outside the slice")။ builtin library (`App`,
`request`, `server`, `ကျပန်း` စသည်) ကို `resolve_library` ဖြင့် ပံ့ပိုးပြီးသား
ဖြစ်သည်။ ထို့ကြောင့် VM မဖြုတ်မီ script library ကို native တွင် ပံ့ပိုးရမည်။

---

## အဆင့် ၀ — baseline မှတ်တမ်း (ကုဒ် မပြောင်)

1. အောက်ပါတို့ကို run ပြီး ရလဒ်ကို `Step.md` ၌ မှတ်ပါ:
   ```
   cargo test --bin akk
   cargo test --test bundle
   cargo test --test cli
   cargo test --test cli_project
   cargo test --test native
   python tests/app/appcheck.py
   ```
2. `akk run <file>` ၏ fallback လမ်းကြောင်းကို စစ်ပါ — `build_single_file` သည်
   bytecode မရလျှင် **source payload** ကို bundle ထဲ ထည့်သည်၊ `run_bundle` က
   source payload ကို `E179` ဖြင့် ငြင်းသည် (interpreter မရှိတော့)။
   `App` ပါသော ဖိုင်သည် ယခု native ဖြင့် အောင်၍ ထို လမ်းကြောင်း မကျပါ;
   script `use` ပါသော ဖိုင်ဖြင့် စစ်ပါ။
3. `build/` folder မရှိသေးလျှင် `akk run <file>` က `E168` ဖြင့် ကျကြောင်း
   စစ်ပြီး မှတ်ပါ (အဆင့် ၃ တွင် ပြင်မည်)။

**check:** အထက်ပါ ရလဒ်များကို နံပါတ်အတိုင်း မှတ်ပြီး၊ မအောင်သော case
(ယခုသိပြီးသား `closure` refusal) ကို သီးခြား စာရင်းချပါ။

---

## အဆင့် ၁ — native backend တွင် script library ပံ့ပိုးခြင်း

**ဖိုင်များ:** `src/backend/mod.rs`, `src/backend/x86_64/mod.rs` (analyze),
`src/project/library.rs` (ရှိပြီးသား loader), `src/cli/run.rs`, `src/cli/build.rs`

1. `build_source(source, out, optimize)` ဘေးတွင်
   `build_source_with_libraries(source, libraries, deps, search_dirs, out, optimize)`
   ကို ထည့်ပါ။ ရှိပြီးသား `build_source` သည် ထို function ကို library ဗလာ
   ဖြင့် ခေါ်ရုံ ဖြစ်စေပါ (ခေါ်သူ အားလုံး မပျက်စေရန်)။
2. `LibraryLoader` ဖြင့် `use` လမ်းကြောင်း (transitive ပါ) ကို ဖတ်၊ parse လုပ်ပါ။
   script တစ်ခုချင်းစီ၏ function များကို **နာမည် ခွဲထားသော** (`<lib>.<fn>`
   ကဲ့သို့ internal name) function အဖြစ် entry ၏ HIR ထဲ ပေါင်းထည့်ပါ။
3. alias (`အဖြစ် r`) ကို call site တွင် ဖြေရှင်းပါ — VM ၏
   `resolve_library` အတိုင်း တူညီသော ရလဒ် ရစေရမည်။
4. builtin library နာမည်နှင့် တိုက်မိလျှင် ယခင်အတိုင်း builtin ကို ဦးစားပေးပါ။
5. script library ကို မတွေ့လျှင် run-time `E119` အတိုင်း မဟုတ်ဘဲ build အချိန်တွင်
   တိကျသော error ပေးပါ (message ကို `E177`/`E163` မူဝါဒနှင့် ညှိပါ)။

**check:**
- `tests/native/fixtures/script_library.akk` အသစ် (helper script + `use`) ကို
  `cargo test --test native` တွင် ထည့်ပြီး stdout ကို တိတိကျကျ စစ်ပါ။
- `akk build tests/native/fixtures/script_library.akk` → exe ကို run ပြီး ရလဒ် တူညီကြောင်း စစ်ပါ။
- ယခင် `E177` "libraries are outside the slice" ကို မျှော်လင့်ထားသော fixture
  များကို အသစ်ရလဒ်နှင့် ကိုက်ညီအောင် ပြင်ပါ (ဖျက်ခြင်း မဟုတ်)။

---

## အဆင့် ၂ — `akk --vm` ကို ဖြုတ်ခြင်း (VM ကုဒ် မဖျက်သေး)

**ဖိုင်များ:** `src/cli/mod.rs`, `src/cli/run.rs`, `README.md`

1. `--vm` flag ကို arg filter နှင့် dispatch မှ ဖြုတ်ပါ; `run_bytecode` ကို ဖျက်ပါ။
2. `tests/bundle.rs` (`--vm` ၃၉ ကြိမ်), `tests/cli.rs` (၄), `tests/native/main.rs`
   (`run_vm` ၂) တို့ကို native/expected-output reference သို့ ပြောင်းပါ။
3. ဤအဆင့်တွင် `src/vm/` ကို **မဖျက်ရသေး** — project build က ဆက်သုံးနေဆဲ။

**check:** `cargo test --test bundle`, `--test cli`, `--test native` အားလုံး အောင်;
`akk --vm x.akk` သည် "unknown" မဟုတ်ဘဲ ရှင်းလင်းသော error/usage ပြကြောင်း စစ်ပါ။

---

## အဆင့် ၃ — single-file `akk run` ၏ source-payload fallback ကို ဖြုတ်ခြင်း

**ဖိုင်များ:** `src/cli/run.rs` (`build_single_file`, `run_program`), `src/project/bundle.rs`

1. `build_single_file` တွင် bytecode မရလျှင် source မထည့်တော့ဘဲ **native build**
   သို့ ပြောင်းပါ (`crate::backend::build_source_with_libraries`)။
2. `build/` folder မရှိလျှင် `create_dir_all` ဖြင့် ဖန်တီးပါ (`E168` bug ပြင်)။
2. `E170` ("library ပါသော ပရောဂျက်") ငြင်းဆိုမှုကို ဖြုတ်ပါ — library ပါလျှင်
   native ဖြင့် ထုတ်မည်။
3. ဖြုတ်လိုက်သော လမ်းကြောင်းကြောင့် ဖြစ်နိုင်သော `.akop` transcript ကွာဟမှုကို
   စစ်ပါ (transcript သည် run အချိန်တွင် ရေးသေးသည်)။

**check:** `App` သုံးသော ဖိုင်နှင့် script `use` ပါသော ဖိုင်ကို `akk run` လုပ်ပြီး
အလုပ်လုပ်ကြောင်း စစ်ပါ; `cargo test --test cli` နှင့် `--test cli_project` အောင်။

---

## အဆင့် ၄ — project `akk build` ကို native သို့ ပြောင်းခြင်း

**ဖိုင်များ:** `src/cli/build.rs` (`cmd_build`), `src/project/bundle.rs`

1. `cmd_build` တွင် `collect_embedded` + `bundle::write_bundle` အစား
   `backend::build_source_with_libraries` ကို ခေါ်ပြီး `build/<output>` ကို
   တိုက်ရိုက် ရေးပါ။
2. ထိန်းသိမ်းရမည့် အပြုအမူများ: `Already compiled <path>`, `Compiled in`,
   `_info.akop` (မအောင်လျှင်), `[build] out_dir`/`output`, `E147` နာမည်စစ်ခြင်း,
   `E164` (`include`), `E165` (ပလက်ဖောင်း)။
3. `[build] mode = "bytecode"` ကို ဖြုတ်ပါ — `mode` ကို `E147` ဖြင့် ငြင်းပါ
   (unknown key/mode)။ README တွင် `mode` အပိုင်း ဖျက်ပါ။
4. macOS/Linux စစ်ဆေးမှု (`E165`) ကို ဆက်ထားပါ — native exe ကတော့
   bundle copy မဟုတ်တော့သဖြင့် `E165` လိုအပ်မှု လျော့သော်လည်း မူဝါဒ မပြောင်းရသေး။

**check:**
- sample project (`akk new` + `App`/`request` သုံး) တွင် `akk build` → `build/<name>.exe`
  ကို run ပြီး `akk run` နှင့် output တူကြောင်း စစ်ပါ။
- `cargo test --test bundle` ကို build အပြုအမူအတိုင်း ပြင်ပြီး အောင်ပါစေ;
  bundle format စမ်းသပ်မှုများ (header/CRC/E159/E160/E161) ကို ဖျက်မည့်အစား
  legacy-run အပိုင်းသို့ ရွှေ့ပါ။

---

## အဆင့် ၅ — VM ကုဒ် ဖျက်ခြင်း

1. `src/vm/` (၄ ဖိုင်၊ ၆,၅၀၇ လိုင်း) ကို ဖျက်ပါ; `src/main.rs` ၏ `mod vm;` ကို ဖြုတ်ပါ။
2. `src/cli/run.rs` ၏ `run_bundle_bytecode`, `src/project/bundle.rs` ၏ bytecode
   payload ဖတ်ခြင်း (`BUNDLE_KIND_BYTECODE`, `Program::decode`) ကို ဖြုတ်ပါ။
3. **ဟောင်းဖိုင်များ:** ယခင် build ထားသော bundle ဖိုင်များကို ဖွင့်လျှင်
   `E179` ("interpreter ပါသော ဗားရှင်းဖြင့် build ထားသည်၊ ပြန် build ပါ") ကို
   ဆက်ပေးပါ — slot magic ကို ဖတ်ရုံသာ ကျန်ထားပါ (probe ကို မဖျက်ပါ)။
4. `E159`/`E160`/`E161`/`E170` ကို error စာရင်းမှ ဖြုတ်ပါ; `E179` ကို ဆက်ထားပါ။

**check:** `cargo check --bin akk` error ၀; `cargo test --bin akk` အားလုံး အောင်
(VM unit test များ ပါခဲ့လျှင် ၎င်းတို့ကို ဖျက်ရမည် — ဖျက်သည့် စာရင်းကို
report တွင် တိတိကျကျ ရေးပါ)။

---

## အဆင့် ၆ — စမ်းသပ်မှု suite ပြန်ညှိခြင်း

| suite | လုပ်ရမည့်အရာ |
|---|---|
| `tests/bundle.rs` (၁,၅၈၁ လိုင်း) | build အပြုအမူအတိုင်း ပြင်ပြီး `tests/build.rs` သို့ အမည်ပြောင်း; `--vm` reference များကို golden output ဖြင့် အစားထိုး |
| `tests/cli.rs` | `--vm` case ၄ ခု ဖြုတ်/ပြောင် |
| `tests/cli_project.rs` | project build ရလဒ် native ဖြစ်ကြောင်း စစ်သည့် case ထည့် |
| `tests/native/main.rs` | `run_vm` helper ဖြုတ်; script library fixture ထည့် |
| `tests/fixtures/*.akop` | `E170`/`E177` မျှော်လင့်ချက်များကို အသစ်ရလဒ်နှင့် ကိုက်ညီအောင် ပြန် မှတ် |

**check:** suite အားလုံး run ပြီး မအောင်သော case တစ်ခုချင်းစီ၏ အကြောင်းရင်းကို
ရေးပါ။ "အားလုံး အောင်" ဟု မစစ်ဘဲ မရေးရ။

---

## အဆင့် ၇ — စာရွက်စာတမ်း ရှင်းလင်းခြင်း

1. **ဟောင်းနွမ်း `crate::interp` comment ၁၀ ခု** (interpreter မရှိတော့):
   `src/backend/routes.rs:119`, `src/runtime/object.rs:68`,
   `src/runtime/request_client.rs:36`, `src/shared/mod.rs:58`,
   `src/stdlib/app/mod.rs:55`, `src/stdlib/file/mod.rs:16`,
   `src/stdlib/json/mod.rs:13`, `src/stdlib/json/README.md:7`,
   `src/stdlib/request/mod.rs:21`, `src/stdlib/server/mod.rs:13`။
2. **README** — `mode = "bytecode"` အပိုင်း (၁၂၇–၁၂၉၊ ၁၅၇၊ ၁၆၆)၊
   "`akk file.akk` ... still interprets the source directly" (၆၅ ဝန်းကျင်) ကို
   အမှန်အတိုင်း ပြင်ပါ။
3. **`docs/ARCHITECTURE.md`** — `vm/` လမ်းညွှန် (၅၂၊ ၇၆) ဖျက်; `backend/` ကို
   အဓိက engine အဖြစ် ရေးပါ။
4. `KEYWORDS_AND_FUNCTIONS.md` တွင် `--vm` ပါလျှင် ဖြုတ်ပါ။
5. `CHANGELOG.md` + `Release.md` (မြန်မာ) တွင် ဗားရှင်း အသစ် (`3.1.9-alpha.15`)
   ဖြင့် — ဖြုတ်လိုက်သည့် အရာ၊ `E179` legacy မူဝါဒ၊ library ပါသော project
   build ကို ယခု ထုတ်နိုင်ကြောင်း ရေးပါ။
6. `Step.md` တွင် အဆင့်တစ်ခုစီ၏ check ကို မှတ်ပါ။

**check:** `cargo doc` မလို; `grep -rn "crate::interp\|--vm\|bytecode" src README.md docs`
တွင် မရည်ရွယ်သော ရည်ညွှန်း မကျန်ကြောင်း စစ်ပါ။

---

## အဆင့် ၈ — အပြီးသတ် gate

```
cargo check --bin akk
cargo build --bin akk
cargo test --bin akk
cargo test --test bundle   # (အမည်ပြောင်းပြီးလျှင် --test build)
cargo test --test cli
cargo test --test cli_project
cargo test --test native
python tests/app/appcheck.py
python tests/request/requestcheck.py
```

ထို့အပြင် လက်ဖြင့် စစ်ရမည်:
- library မပါသော project: `akk build` → run → output တူ
- `App` ပါသော project: `akk build` → window ဖွင့်/ပိတ်
- `request` ပါသော project: `akk build` → HTTP 200
- ဟောင်း bundle ဖိုင်: `E179` ဖြင့် ရှင်းလင်းစွာ ငြင်း

**မအောင်သေးလျှင်** ထို case ကို report တွင် "မအောင်" ဟု တိတိကျကျ ရေးပါ။

---

## အန္တရာယ်နှင့် ဆုံးဖြတ်ချက် လိုအပ်ချက်

| အန္တရာယ် | သက်ရောက်မှု | ဖြေရှင်းနည်း |
|---|---|---|
| script library ကို native မပံ့ပိုးခြင်း | အဆင့် ၁ မပြီးလျှင် VM မဖြုတ်နိုင် | အဆင့် ၁ ကို သီးခြား လုပ်ငန်းအဖြစ် အရင်လုပ် |
| parity reference ပျောက်ခြင်း | VM နှင့် native ကို နှိုင်းယှဉ်နိုင်တော့မည် မဟုတ် | golden output ကို လက်ဖြင့် စစ်ပြီး မှတ်; နောက်ပိုင်း native နှစ်ကြိမ် run နှိုင်းယှဉ် |
| ဟောင်း built ဖိုင် မဖွင့်နိုင်ခြင်း | အသုံးပြုသူ ပြန် build ရမည် | `E179` ဖြင့် ရှင်းလင်းစွာ ပြောပါ |
| `.akop` transcript ကွာဟခြင်း | run အချိန် မှတ်တမ်း မတူ | အဆင့် ၃ တွင် transcript case များ စစ် |
| build အမြန်နှုန်း ပြောင်းခြင်း | native compile သည် VM compile ထက် နှေးနိုင် | တိုင်းတာပြီး မှတ်; ခန့်မှန်း မရေးရ |

**ဆုံးဖြတ်ချက် လိုအပ်သည်:** အဆင့် ၄ တွင် `E165` (ပလက်ဖောင်း ကန့်သတ်) ကို
ဆက်ထားမလား၊ native-only ဖြစ်သဖြင့် ဖြုတ်မလား — ၎င်းကို အသုံးပြုသူက
ဆုံးဖြတ်ရမည်။
