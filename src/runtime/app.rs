//! The `App` GUI library in compiled programs: step 6 of the native plan
//! (`Step.md`).
//!
//! A compiled `App` program opens a real window through `user32.dll` and runs
//! the system's message loop in `rt_app_run`; a button's callback is bound at
//! build time, by name (`crate::backend::app`), and `rt_app_wndproc` calls it
//! through `native_app_click` when the system reports the click. Linux gets
//! none of this: `x86_64::compile` refuses a program that uses the library
//! there, rather than linking a window that cannot exist.
//!
//! Routines, in the runtime convention (`rdi` first, the answer in `rax`). A
//! number travels as the bit pattern of its double, the way `rt_time_wait`
//! takes one, and a text argument is a `{length, bytes}` descriptor:
//!
//! | routine | arguments | answer |
//! |---|---|---|
//! | `rt_app_utf16` | `rdi` = text | `rax` = `{length, utf16...}`, `rdx` = units |
//! | `rt_app_screen` | `rdi`, `rsi` = width, height | the window's handle |
//! | `rt_app_title` | `rdi` = a window, `rsi` = text | -- |
//! | `rt_app_label` | `rdi` = a window, `rsi` = text, `rdx`, `rcx` = x, y | the widget's handle |
//! | `rt_app_button` | as `label`, `r8` = the control's id | the widget's handle |
//! | `rt_app_run` | `rdi` = a window | -- (blocks until it closes) |
//! | `rt_app_close` | `rdi` = a window | -- |
//! | `rt_app_wndproc` | `rcx` = hwnd, `rdx` = message, `r8`, `r9` | `rax` |
//! | `rt_app_fail` | `rdi` = text | -- (prints it and exits 1) |
//!
//! Two differences from the interpreter's GUI belong to the slice, and this
//! file says so rather than hiding them:
//!
//! * **one window per program** -- a second `App.screen` call prints a line
//!   and exits 1; the interpreter opens a second window;
//! * **the system paints the widgets** -- a label and a button are the
//!   `STATIC` and `BUTTON` controls, which Windows draws itself, so `gdi32`
//!   is not imported (the interpreter draws its widgets with `egui`).
//!
//! The handles are ordinary objects, as they are when interpreted:
//! `App-window {id, class: "window"}` and
//! `App-widget {id, class: "widget", kind: "label" | "button"}`.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, Import};
use crate::runtime::print::call_import;
use crate::runtime::serve::TAG_RAISED;
use crate::runtime::value::{TAG_BOOL, TAG_FLOAT, TAG_INT, TAG_OBJECT, TAG_STR};
use crate::runtime::Target;

/// The class `rt_app_screen` registers: a compiled program owns one window
/// class, where the interpreter's windows belong to its GUI thread.
pub(crate) const WINDOW_CLASS: &str = "AkkharaAppWindow";

/// The object classes the handles carry, the interpreter's own names.
const WINDOW_OBJECT: &str = "App-window";
const WIDGET_OBJECT: &str = "App-widget";

/// The title `App.screen` gives a window, as the interpreter does.
const DEFAULT_TITLE: &str = "Akkhara App";

/// What `rt_app_screen` writes when the program already has a window: the
/// slice is one window per program (see the module comment).
const SECOND_WINDOW: &str = "App တွင် ဝင်းဒိုး တစ်ခုသာ ဖွင့်နိုင်ပါသည်။\n";

/// What it writes when the system will not create the window.
const WINDOW_FAILED: &str = "App ၏ ဝင်းဒိုးကို ဖွင့်၍ မရပါ။\n";

/// `WNDCLASSEXW` is 80 bytes and `MSG` 48, both in the image's own data.
const WNDCLASS_SIZE: usize = 80;
const MESSAGE_SIZE: usize = 48;

/// `WS_OVERLAPPEDWINDOW` and `WS_CHILD | WS_VISIBLE`.
const WS_OVERLAPPEDWINDOW: i32 = 0x00CF_0000;
const WS_CHILD_VISIBLE: i32 = 0x5000_0000;
/// `CW_USEDEFAULT` as a 32-bit `int` (`INT_MIN`): Windows picks the place.
const CW_USEDEFAULT: u32 = 0x8000_0000;
/// `COLOR_WINDOW + 1`: the system fills the client area itself.
const COLOR_WINDOW_BACKGROUND: i32 = 6;
const SW_SHOW: i32 = 5;
const WM_COMMAND: i32 = 0x0111;
const WM_DESTROY: i32 = 0x0002;
const WM_CLOSE: i32 = 0x0010;
const CP_UTF8: i32 = 65001;
/// A label is one line of the system's font; a button is the size the
/// interpreter gives one.
const LABEL_HEIGHT: i32 = 22;
const LABEL_PADDING: i32 = 16;
const BUTTON_WIDTH: i32 = 100;
const BUTTON_HEIGHT: i32 = 28;
/// The range `App.screen` keeps a window inside, as the interpreter does.
const MIN_WIDTH: i32 = 120;
const MAX_WIDTH: i32 = 8000;
const MIN_HEIGHT: i32 = 80;
const MAX_HEIGHT: i32 = 8000;

/// How many widgets one program may make: the record table's length.
const MAX_WIDGETS: usize = 64;

/// The edit controls' height, and the checkbox's.
const INPUT_HEIGHT: i32 = 26;
const CHECKBOX_HEIGHT: i32 = 24;

/// `BS_AUTOCHECKBOX`, `WS_BORDER`, `WS_VSCROLL`, `ES_MULTILINE`,
/// `ES_AUTOVSCROLL` and `ES_AUTOHSCROLL`, all as Windows numbers them.
const BS_AUTOCHECKBOX: i32 = 0x0000_0003;
const WS_BORDER: i32 = 0x0080_0000;
const WS_VSCROLL: i32 = 0x0020_0000;
const ES_MULTILINE: i32 = 0x0000_0004;
const ES_AUTOVSCROLL: i32 = 0x0000_0040;
const ES_AUTOHSCROLL: i32 = 0x0000_0080;
/// The style each kind is created with: the same `WS_CHILD | WS_VISIBLE` a
/// label and a button already had, plus what the control itself needs.
const LABEL_STYLE: i32 = WS_CHILD_VISIBLE;
const BUTTON_STYLE: i32 = WS_CHILD_VISIBLE;
const CHECKBOX_STYLE: i32 = WS_CHILD_VISIBLE | BS_AUTOCHECKBOX;
const INPUT_STYLE: i32 = WS_CHILD_VISIBLE | WS_BORDER | ES_AUTOHSCROLL;
const TEXTAREA_STYLE: i32 =
    WS_CHILD_VISIBLE | WS_BORDER | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL;
/// `BM_GETCHECK` / `BM_SETCHECK`, and the `SetWindowPos` flags that move a
/// control without resizing it and resize it without moving it.
const BM_GETCHECK: i32 = 0x00F0;
const BM_SETCHECK: i32 = 0x00F1;
const SWP_NOSIZE: i32 = 0x0001;
const SWP_NOMOVE: i32 = 0x0002;
const SWP_NOZORDER: i32 = 0x0004;
const SWP_NOACTIVATE: i32 = 0x0010;

/// What a handle that no widget owns reports.
const MISSING_HANDLE: &str = "E121 App handle ကို ရှာမတွေ့ပါ။\n";
/// A checkbox's `set` takes `True` or `False` only.
const CHECKBOX_BOOL: &str =
    "E122 \"checkbox\" widget သည် \"set\" ကို မထောက်ပံ့ပါ။ True သို့မဟုတ် False လိုအပ်ပါသည်။\n";

/// The loader-filled slots: `kernel32.dll` contributes the module handle and
/// the text conversion, `user32.dll` the window class, the window, the loop
/// and the messages.
pub(crate) struct AppApi {
    pub(crate) module: u32,
    pub(crate) to_wide: u32,
    pub(crate) from_wide: u32,
    pub(crate) register: u32,
    pub(crate) create: u32,
    pub(crate) show: u32,
    pub(crate) set_text: u32,
    pub(crate) get_text: u32,
    pub(crate) send_message: u32,
    pub(crate) set_position: u32,
    pub(crate) enable_window: u32,
    pub(crate) get_message: u32,
    pub(crate) translate: u32,
    pub(crate) dispatch: u32,
    pub(crate) def_window: u32,
    pub(crate) post_quit: u32,
    pub(crate) post_message: u32,
}

/// Reserve the import slots, or `None` for a target without windows.
///
/// The two `kernel32.dll` slots are taken first and then the ten
/// `user32.dll` ones, so each DLL's slots stay one contiguous `FirstThunk`
/// run (`object::pe`) even though this library is emitted between the file
/// library and the socket one.
pub(crate) fn declare_imports(
    data: &mut Data,
    imports: &mut Vec<Import>,
    target: Target,
) -> Option<AppApi> {
    if target != Target::WindowsX86_64 {
        return None;
    }
    let module = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name: "GetModuleHandleW",
        slot: module,
    });
    let to_wide = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name: "MultiByteToWideChar",
        slot: to_wide,
    });
    let from_wide = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name: "WideCharToMultiByte",
        slot: from_wide,
    });
    let from_wide = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name: "WideCharToMultiByte",
        slot: from_wide,
    });
    let mut user32 = |name: &'static str| {
        let slot = data.reserve_slot();
        imports.push(Import {
            dll: "user32.dll",
            name,
            slot,
        });
        slot
    };
    Some(AppApi {
        module,
        to_wide,
        from_wide,
        register: user32("RegisterClassExW"),
        create: user32("CreateWindowExW"),
        show: user32("ShowWindow"),
        set_text: user32("SetWindowTextW"),
        get_text: user32("GetWindowTextW"),
        send_message: user32("SendMessageW"),
        set_position: user32("SetWindowPos"),
        enable_window: user32("EnableWindow"),
        get_message: user32("GetMessageW"),
        translate: user32("TranslateMessage"),
        dispatch: user32("DispatchMessageW"),
        def_window: user32("DefWindowProcW"),
        post_quit: user32("PostQuitMessage"),
        post_message: user32("PostMessageW"),
    })
}

/// Every string and every piece of writable data the routines name.
struct Ids {
    window_class: u32,
    widget_class: u32,
    id_field: u32,
    class_field: u32,
    kind_field: u32,
    window: u32,
    widget: u32,
    label: u32,
    button: u32,
    input: u32,
    textarea: u32,
    checkbox: u32,
    empty: u32,
    class_name: u32,
    default_title: u32,
    static_class: u32,
    button_class: u32,
    edit_class: u32,
    second_window: u32,
    window_failed: u32,
    missing: u32,
    checkbox_bool: u32,
    /// One 56-byte record a widget: `{ id, hwnd, kind, x, y, w, h }`.
    records: u32,
    /// The window's `HWND`, or 0 before one exists: one window per program.
    hwnd: u32,
    /// How many widgets the program has made, so each handle has its own id.
    count: u32,
    /// The `WNDCLASSEXW` and the `MSG` the routines fill in.
    wndclass: u32,
    message: u32,
}

/// Emit the whole library: `api` is the slots, and `data` holds everything
/// the routines write at run time.
pub(crate) fn emit(code: &mut Code, data: &mut Data, api: AppApi) {
    let ids = Ids {
        window_class: data.intern(WINDOW_OBJECT),
        widget_class: data.intern(WIDGET_OBJECT),
        id_field: data.intern("id"),
        class_field: data.intern("class"),
        kind_field: data.intern("kind"),
        window: data.intern("window"),
        widget: data.intern("widget"),
        label: data.intern("label"),
        button: data.intern("button"),
        input: data.intern("input"),
        textarea: data.intern("textarea"),
        checkbox: data.intern("checkbox"),
        empty: data.intern(""),
        class_name: data.blob(&wide(WINDOW_CLASS)),
        default_title: data.blob(&wide(DEFAULT_TITLE)),
        static_class: data.blob(&wide("STATIC")),
        button_class: data.blob(&wide("BUTTON")),
        edit_class: data.blob(&wide("EDIT")),
        second_window: data.intern(SECOND_WINDOW),
        window_failed: data.intern(WINDOW_FAILED),
        missing: data.intern(MISSING_HANDLE),
        checkbox_bool: data.intern(CHECKBOX_BOOL),
        records: data.reserve_arena(56 * MAX_WIDGETS),
        hwnd: data.reserve_slot(),
        count: data.reserve_slot(),
        wndclass: data.reserve_arena(WNDCLASS_SIZE),
        message: data.reserve_arena(MESSAGE_SIZE),
    };
    emit_utf16(code, &api);
    emit_screen(code, &api, &ids);
    emit_title(code, &api, &ids);
    emit_widget(code, &api, &ids);
    emit_lookup(code, &ids);
    emit_get(code, &api, &ids);
    emit_set(code, &api, &ids);
    emit_move(code, &api, &ids);
    emit_size(code, &api, &ids);
    emit_show(code, &api, &ids);
    emit_enable(code, &api, &ids);
    emit_run(code, &api, &ids);
    emit_close(code, &api, &ids);
    emit_wndproc(code, &api, &ids);
    emit_fail(code, &ids);
}

/// A UTF-16LE copy of `text` with its terminating zero, for the `W` calls.
fn wide(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 * (text.len() + 1));
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 0]);
    bytes
}

/// `rt_app_utf16`: `rdi` a text descriptor, `rax` a `{length, utf16...}`
/// block and `rdx` the number of UTF-16 units, without the terminating
/// zero. The text is converted by `MultiByteToWideChar`, so a Myanmar
/// cluster meets the same encoding the interpreter's widgets get.
fn emit_utf16(code: &mut Code, api: &AppApi) {
    code.label("rt_app_utf16");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the descriptor, -16 the unit count, -24 the wide block; the two
    // stack arguments of `MultiByteToWideChar` (the destination and its
    // length) are at `[rsp + 0x20]` and `[rsp + 0x28]`, above the shadow
    // space every Windows call wants.
    code.sub_rsp(128);
    code.store(-8, RDI);
    // The units to convert: a first call with no destination.
    code.mov_imm32(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.mov_rr(R8, RDI);
    code.add_imm32(R8, 8);
    code.load_ptr(R9, RDI);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    call_import(code, api.to_wide);
    code.store(-16, RAX);
    // The block: the length, the units and the terminating zero.
    code.mov_rr(RDI, RAX);
    code.shl_imm(RDI, 1);
    code.add_imm32(RDI, 10);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.load(RCX, -16);
    code.store_ptr(RAX, RCX);
    // The conversion itself, one unit longer for the terminating zero.
    code.mov_imm32(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.load(R8, -8);
    code.add_imm32(R8, 8);
    code.load(R9, -8);
    code.load_ptr(R9, R9);
    code.load(RAX, -24);
    code.add_imm32(RAX, 8);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -16);
    code.inc(RAX);
    code.store_rsp(0x28, RAX);
    call_import(code, api.to_wide);
    code.load(RAX, -24);
    code.load(RDX, -16);
    code.leave();
    code.ret();
}

/// One whole pixel from a double: NaN and an infinity clamp with the rest.
fn pixels(code: &mut Code, bits: i32, slot: i32, min: i32, max: i32, name: &str) {
    let below = format!("{name}_below");
    let above = format!("{name}_above");
    code.load(RAX, bits);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.cmp_imm32(RAX, min);
    code.jcc(CC_GE, &below);
    code.mov_imm32(RAX, min);
    code.label(&below);
    code.cmp_imm32(RAX, max);
    code.jcc(CC_LE, &above);
    code.mov_imm32(RAX, max);
    code.label(&above);
    code.store(slot, RAX);
}

/// `rt_app_screen`: register the class, create the window and answer its
/// handle. A second window, or one the system will not create, prints a line
/// and exits 1 (see the module comment).
fn emit_screen(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_screen");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 width, -16 height, -24 the module handle, -32 the handle object,
    // -40 and -48 the two doubles as they arrive; `CreateWindowExW`'s eight
    // stack arguments start at `[rsp + 0x20]`.
    code.sub_rsp(144);
    code.store(-40, RDI);
    code.store(-48, RSI);
    pixels(code, -40, -8, MIN_WIDTH, MAX_WIDTH, "app_screen_width");
    pixels(code, -48, -16, MIN_HEIGHT, MAX_HEIGHT, "app_screen_height");
    // One window per program: the slot holds it from the first call on.
    code.mov_data_address(RCX, ids.hwnd);
    code.load_ptr(RCX, RCX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_screen_build");
    code.mov_data_address(RDI, ids.second_window);
    code.call("rt_app_fail");
    code.label("app_screen_build");
    // The module handle, for both the class and the window.
    code.xor_rr(RCX, RCX);
    call_import(code, api.module);
    code.store(-24, RAX);
    // `WNDCLASSEXW`: its size, the window procedure, the instance, the
    // background brush and the class name; the rest stays zero.
    code.mov_data_address(R10, ids.wndclass);
    code.mov_imm32(RCX, WNDCLASS_SIZE as i32);
    code.store_ptr_disp32(R10, 0, RCX);
    code.lea_label(RAX, "rt_app_wndproc");
    code.store_ptr_disp32(R10, 8, RAX);
    code.load(RCX, -24);
    code.store_ptr_disp32(R10, 24, RCX);
    code.mov_imm32(RCX, COLOR_WINDOW_BACKGROUND);
    code.store_ptr_disp32(R10, 48, RCX);
    code.mov_data_address(RCX, ids.class_name);
    code.store_ptr_disp32(R10, 64, RCX);
    // `RegisterClassExW` takes its one argument in `rcx`, like every
    // Windows call; `rdi` is the runtime's own convention, not the API's.
    code.mov_rr(RCX, R10);
    call_import(code, api.register);
    // `CreateWindowExW(0, class, title, WS_OVERLAPPEDWINDOW, CW_USEDEFAULT,
    // CW_USEDEFAULT, width, height, 0, 0, instance, 0)`.
    code.xor_rr(RCX, RCX);
    code.mov_data_address(RDX, ids.class_name);
    code.mov_data_address(R8, ids.default_title);
    code.mov_imm32(R9, WS_OVERLAPPEDWINDOW);
    code.mov_imm32_zero(RAX, CW_USEDEFAULT);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    code.load(RAX, -8);
    code.store_rsp(0x30, RAX);
    code.load(RAX, -16);
    code.store_rsp(0x38, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x40, RAX);
    code.store_rsp(0x48, RAX);
    code.load(RAX, -24);
    code.store_rsp(0x50, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store_rsp(0x58, RAX);
    call_import(code, api.create);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_screen_created");
    code.mov_data_address(RDI, ids.window_failed);
    code.call("rt_app_fail");
    code.label("app_screen_created");
    code.mov_data_address(RCX, ids.hwnd);
    code.store_ptr(RCX, RAX);
    // The handle: `{id: 1, class: "window"}`, as the interpreter's.
    code.mov_data_address(RDI, ids.window_class);
    code.call("rt_obj_new");
    code.store(-32, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.mov_imm32(RCX, 1);
    code.call("rt_obj_set");
    code.load(RDI, -32);
    code.mov_data_address(RSI, ids.class_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, ids.window);
    code.call("rt_obj_set");
    code.load(RAX, -32);
    code.leave();
    code.ret();
}

/// `rt_app_title`: `SetWindowTextW` on the window, from the text.
fn emit_title(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_title");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the wide block; the shadow space is below `rsp`.
    code.sub_rsp(48);
    code.mov_rr(RDI, RSI);
    code.call("rt_app_utf16");
    code.store(-8, RAX);
    code.mov_data_address(RCX, ids.hwnd);
    code.load_ptr(RCX, RCX);
    code.load(RDX, -8);
    code.add_imm32(RDX, 8);
    call_import(code, api.set_text);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_widget`: one routine for every kind of control. `rdi` is the
/// window handle, `rsi` the kind (1 label, 2 button, 3 input, 4 textarea,
/// 5 checkbox), `rdx` the caption's descriptor or 0, `rcx`/`r8` the `x`/`y`
/// bits of their doubles, `r9` the width bits (0 asks for the caption's own
/// width), `r10` the height bits (0 asks for the kind's own) and `r11` a
/// button's build-time callback id. It creates the control with the class
/// and style that kind needs, records its geometry for `move`/`size`, and
/// answers the interpreter's `App-widget` handle.
fn emit_widget(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_widget");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 kind, -16 caption, -24 x bits, -32 y bits, -40 width bits,
    // -48 height bits, -56 button id, -64 wide block, -72 x, -80 y, -88 w,
    // -96 h (pixels), -104 class, -112 style, -120 module, -128 widget id,
    // -136 control, -144 record, -152 handle.
    code.sub_rsp(224);
    code.store(-8, RSI);
    code.store(-16, RDX);
    code.store(-24, RCX);
    code.store(-32, R8);
    code.store(-40, R9);
    code.store(-48, R10);
    code.store(-56, R11);
    // The caption, converted once for both the control and its width.
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_widget_no_text");
    code.mov_rr(RDI, RAX);
    code.call("rt_app_utf16");
    code.store(-64, RAX);
    code.label("app_widget_no_text");
    pixels(code, -24, -72, -32000, 32000, "app_widget_x");
    pixels(code, -32, -80, -32000, 32000, "app_widget_y");
    // A width of zero is the caption's own: eight pixels a UTF-16 unit, plus
    // the padding a label or a checkbox needs.
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_widget_width_auto");
    pixels(code, -40, -88, 0, 8000, "app_widget_w");
    code.jmp("app_widget_width_done");
    code.label("app_widget_width_auto");
    code.mov_imm32(RCX, LABEL_PADDING);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 5);
    code.jcc(CC_NE, "app_widget_padding");
    code.mov_imm32(RCX, 30);
    code.label("app_widget_padding");
    code.load(RAX, -64);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_widget_width_zero");
    code.load_ptr(RAX, RAX);
    code.shl_imm(RAX, 3);
    code.add_rr(RAX, RCX);
    code.store(-88, RAX);
    code.jmp("app_widget_width_done");
    code.label("app_widget_width_zero");
    code.xor_rr(RAX, RAX);
    code.store(-88, RAX);
    code.label("app_widget_width_done");
    // The height, from the call or from the kind.
    code.load(RAX, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_widget_height_auto");
    pixels(code, -48, -96, 0, 8000, "app_widget_h");
    code.jmp("app_widget_height_done");
    code.label("app_widget_height_auto");
    code.load(RAX, -8);
    code.mov_imm32(RCX, LABEL_HEIGHT);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_NE, "app_widget_h_not_button");
    code.mov_imm32(RCX, BUTTON_HEIGHT);
    code.jmp("app_widget_h_store");
    code.label("app_widget_h_not_button");
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_NE, "app_widget_h_not_input");
    code.mov_imm32(RCX, INPUT_HEIGHT);
    code.jmp("app_widget_h_store");
    code.label("app_widget_h_not_input");
    code.cmp_imm32(RAX, 5);
    code.jcc(CC_NE, "app_widget_h_store");
    code.mov_imm32(RCX, CHECKBOX_HEIGHT);
    code.label("app_widget_h_store");
    code.store(-96, RCX);
    code.label("app_widget_height_done");
    // The class and the style that kind needs.
    code.load(RAX, -8);
    code.mov_data_address(R10, ids.static_class);
    code.mov_imm32(R11, LABEL_STYLE);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_E, "app_widget_style_ready");
    code.mov_data_address(R10, ids.button_class);
    code.mov_imm32(R11, BUTTON_STYLE);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_E, "app_widget_style_ready");
    code.mov_imm32(R11, CHECKBOX_STYLE);
    code.cmp_imm32(RAX, 5);
    code.jcc(CC_E, "app_widget_style_ready");
    code.mov_data_address(R10, ids.edit_class);
    code.mov_imm32(R11, INPUT_STYLE);
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_E, "app_widget_style_ready");
    code.mov_imm32(R11, TEXTAREA_STYLE);
    code.label("app_widget_style_ready");
    code.store(-104, R10);
    code.store(-112, R11);
    code.xor_rr(RCX, RCX);
    call_import(code, api.module);
    code.store(-120, RAX);
    // The handle's own id: the count plus two (the window is one).
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(RAX, RCX);
    code.add_imm32(RAX, 2);
    code.store(-128, RAX);
    code.add_imm32(RAX, 1);
    code.store_ptr(RCX, RAX);
    // `CreateWindowExW(0, class, text, style, x, y, w, h, parent, id,
    // instance, 0)`; a button's id is its callback's, every other control's
    // is zero.
    code.xor_rr(RCX, RCX);
    code.load(RDX, -104);
    code.load(RAX, -64);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_widget_text_ready");
    code.add_imm32(RAX, 8);
    code.label("app_widget_text_ready");
    code.mov_rr(R8, RAX);
    code.load(R9, -112);
    code.load(RAX, -72);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -80);
    code.store_rsp(0x28, RAX);
    code.load(RAX, -88);
    code.store_rsp(0x30, RAX);
    code.load(RAX, -96);
    code.store_rsp(0x38, RAX);
    code.mov_data_address(RAX, ids.hwnd);
    code.load_ptr(RAX, RAX);
    code.store_rsp(0x40, RAX);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_NE, "app_widget_no_id");
    code.load(RAX, -56);
    code.jmp("app_widget_id_ready");
    code.label("app_widget_no_id");
    code.xor_rr(RAX, RAX);
    code.label("app_widget_id_ready");
    code.store_rsp(0x48, RAX);
    code.load(RAX, -120);
    code.store_rsp(0x50, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store_rsp(0x58, RAX);
    call_import(code, api.create);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_widget_created");
    code.mov_data_address(RDI, ids.window_failed);
    code.call("rt_app_fail");
    code.label("app_widget_created");
    code.store(-136, RAX);
    // The record `move`/`size`/`show` read back.
    code.load(RAX, -128);
    code.sub_imm32(RAX, 2);
    code.mov_imm32(RDX, 56);
    code.imul_rr(RAX, RDX);
    code.mov_data_address(RCX, ids.records);
    code.add_rr(RAX, RCX);
    code.store(-144, RAX);
    code.load(RCX, -128);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -136);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -8);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -72);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.load(RCX, -80);
    code.store_ptr_disp32(RAX, 32, RCX);
    code.load(RCX, -88);
    code.store_ptr_disp32(RAX, 40, RCX);
    code.load(RCX, -96);
    code.store_ptr_disp32(RAX, 48, RCX);
    // The handle itself.
    code.mov_data_address(RDI, ids.widget_class);
    code.call("rt_obj_new");
    code.store(-152, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -128);
    code.call("rt_obj_set");
    code.load(RDI, -152);
    code.mov_data_address(RSI, ids.class_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, ids.widget);
    code.call("rt_obj_set");
    code.mov_data_address(RCX, ids.label);
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.button);
    code.cmp_imm32(RAX, 2);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.input);
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.textarea);
    code.cmp_imm32(RAX, 4);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.checkbox);
    code.label("app_widget_kind_ready");
    code.load(RDI, -152);
    code.mov_data_address(RSI, ids.kind_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.call("rt_obj_set");
    code.load(RAX, -152);
    code.leave();
    code.ret();
}

/// `rt_app_lookup`: `rdi` a widget handle, `rax` its record; a handle no
/// record holds prints `E121` and exits 1.
fn emit_lookup(code: &mut Code, ids: &Ids) {
    code.label("rt_app_lookup");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.mov_rr(RAX, RDI);
    code.mov_imm32(RSI, TAG_OBJECT as i32);
    code.mov_data_address(RCX, ids.id_field);
    code.xor_rr(RDX, RDX);
    code.call("rt_obj_get");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-16, RAX);
    code.mov_data_address(R10, ids.records);
    code.mov_data_address(R11, ids.count);
    code.load_ptr(R11, R11);
    code.xor_rr(RCX, RCX);
    code.label("app_lookup_loop");
    code.cmp_rr(RCX, R11);
    code.jcc(CC_AE, "app_lookup_missing");
    code.mov_rr(RAX, RCX);
    code.mov_imm32(RDX, 56);
    code.imul_rr(RAX, RDX);
    code.add_rr(RAX, R10);
    code.load_ptr(RDX, RAX);
    code.load(R9, -16);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_E, "app_lookup_found");
    code.inc(RCX);
    code.jmp("app_lookup_loop");
    code.label("app_lookup_missing");
    code.mov_data_address(RDI, ids.missing);
    code.call("rt_app_fail");
    code.label("app_lookup_found");
    code.leave();
    code.ret();
}

/// `rt_app_get`: `rdi` a widget handle, `rax` a fresh `{tag, word}` pair --
/// the text a label, button, input or textarea holds, or a checkbox's bool.
fn emit_get(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_get");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 record, -24 hwnd, -32 kind, -40 the check state or the
    // unit count, -48 a pair, -56 the scratch block, -64 units, -72 bytes,
    // -80 the descriptor, -88 the text, -96 the pair built last.
    code.sub_rsp(256);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.store(-16, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-24, RCX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.store(-32, RCX);
    code.cmp_imm32(RCX, 5);
    code.jcc(CC_NE, "app_get_text");
    // A checkbox: `BM_GETCHECK` answers 0 or 1.
    code.load(RCX, -24);
    code.mov_imm32(RDX, BM_GETCHECK);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-40, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.mov_imm32(RCX, TAG_BOOL as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -40);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RAX, -48);
    code.leave();
    code.ret();
    code.label("app_get_text");
    // 4 KiB of UTF-16 and 8 KiB of UTF-8 in one scratch block.
    code.mov_imm32(RDI, 16384);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.load(RCX, -24);
    code.mov_rr(RDX, RAX);
    code.mov_imm32(R8, 4096);
    call_import(code, api.get_text);
    code.store(-64, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_get_empty");
    // `WideCharToMultiByte(CP_UTF8, 0, wide, units, dest, 8191, 0, 0)`.
    code.mov_imm32(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.load(R8, -56);
    code.load(R9, -64);
    code.load(RAX, -56);
    code.add_imm32(RAX, 8192);
    code.store_rsp(0x20, RAX);
    code.mov_imm32(RAX, 8191);
    code.store_rsp(0x28, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x30, RAX);
    code.store_rsp(0x38, RAX);
    call_import(code, api.from_wide);
    code.store(-72, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_get_empty");
    code.mov_rr(RDI, RAX);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-80, RAX);
    code.load(RCX, -72);
    code.store_ptr(RAX, RCX);
    code.lea_disp32(RDI, RAX, 8);
    code.load(RSI, -56);
    code.add_imm32(RSI, 8192);
    code.load(RCX, -72);
    code.rep_movsb();
    code.load(RAX, -80);
    code.jmp("app_get_pair");
    code.label("app_get_empty");
    code.mov_data_address(RAX, ids.empty);
    code.label("app_get_pair");
    code.store(-88, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-96, RAX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -88);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RAX, -96);
    code.leave();
    code.ret();
}

/// `rt_app_set`: `rdi` a widget handle, `rsi` the value's word and `rdx` its
/// tag. Text widgets take any value (the display text is written), and a
/// checkbox takes `True`/`False`.
fn emit_set(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_set");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 word, -24 tag, -32 record, -40 hwnd, -48 kind,
    // -56 the wide block.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-40, RCX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.store(-48, RCX);
    code.cmp_imm32(RCX, 5);
    code.jcc(CC_NE, "app_set_text");
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_BOOL as i32);
    code.jcc(CC_E, "app_set_checkbox");
    code.mov_data_address(RDI, ids.checkbox_bool);
    code.call("rt_app_fail");
    code.label("app_set_checkbox");
    code.load(RCX, -40);
    code.mov_imm32(RDX, BM_SETCHECK);
    code.load(R8, -16);
    code.and_imm32(R8, 1);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_text");
    // The value as a text descriptor: a string is its own, a number and a
    // bool are written exactly as they are printed.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_STR as i32);
    code.jcc(CC_E, "app_set_as_text");
    code.cmp_imm32(RAX, TAG_INT as i32);
    code.jcc(CC_E, "app_set_as_int");
    code.cmp_imm32(RAX, TAG_FLOAT as i32);
    code.jcc(CC_E, "app_set_as_float");
    code.cmp_imm32(RAX, TAG_BOOL as i32);
    code.jcc(CC_E, "app_set_as_bool");
    code.mov_data_address(RAX, ids.empty);
    code.jmp("app_set_have_text");
    code.label("app_set_as_text");
    code.load(RAX, -16);
    code.jmp("app_set_have_text");
    code.label("app_set_as_int");
    code.load(RAX, -16);
    code.call("rt_str_int");
    code.jmp("app_set_have_text");
    code.label("app_set_as_float");
    code.load(RAX, -16);
    code.call("rt_str_float");
    code.jmp("app_set_have_text");
    code.label("app_set_as_bool");
    code.load(RAX, -16);
    code.call("rt_str_bool");
    code.label("app_set_have_text");
    code.mov_rr(RDI, RAX);
    code.call("rt_app_utf16");
    code.store(-56, RAX);
    code.load(RCX, -40);
    code.load(RDX, -56);
    code.add_imm32(RDX, 8);
    call_import(code, api.set_text);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_move`: `rdi` a widget handle, `rsi`/`rdx` the `x`/`y` bits.
fn emit_move(code: &mut Code, api: &AppApi, _ids: &Ids) {
    code.label("rt_app_move");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-40, RCX);
    pixels(code, -16, -48, -32000, 32000, "app_move_x");
    pixels(code, -24, -56, -32000, 32000, "app_move_y");
    code.load(RCX, -32);
    code.load(RAX, -48);
    code.store_ptr_disp32(RCX, 24, RAX);
    code.load(RAX, -56);
    code.store_ptr_disp32(RCX, 32, RAX);
    // `SetWindowPos(hwnd, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER |
    // SWP_NOACTIVATE)`.
    code.load(RCX, -40);
    code.xor_rr(RDX, RDX);
    code.load(R8, -48);
    code.load(R9, -56);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x20, RAX);
    code.store_rsp(0x28, RAX);
    code.mov_imm32(RAX, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    code.store_rsp(0x30, RAX);
    call_import(code, api.set_position);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_size`: `rdi` a widget handle, `rsi`/`rdx` the width/height bits.
fn emit_size(code: &mut Code, api: &AppApi, _ids: &Ids) {
    code.label("rt_app_size");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-40, RCX);
    pixels(code, -16, -48, 0, 8000, "app_size_w");
    pixels(code, -24, -56, 0, 8000, "app_size_h");
    code.load(RCX, -32);
    code.load(RAX, -48);
    code.store_ptr_disp32(RCX, 40, RAX);
    code.load(RAX, -56);
    code.store_ptr_disp32(RCX, 48, RAX);
    // `SetWindowPos(hwnd, 0, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER |
    // SWP_NOACTIVATE)`.
    code.load(RCX, -40);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    code.load(RAX, -48);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -56);
    code.store_rsp(0x28, RAX);
    code.mov_imm32(RAX, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    code.store_rsp(0x30, RAX);
    call_import(code, api.set_position);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_show` / `rt_app_hide`: `rdi` a handle, `rsi` 1 to show, 0 to hide.
fn emit_show(code: &mut Code, api: &AppApi, _ids: &Ids) {
    code.label("rt_app_show");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_app_lookup");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.load(RDX, -16);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "app_show_hide");
    code.mov_imm32(RDX, SW_SHOW);
    code.jmp("app_show_call");
    code.label("app_show_hide");
    code.xor_rr(RDX, RDX);
    code.label("app_show_call");
    call_import(code, api.show);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_enable` / `rt_app_disable`: `rdi` a handle, `rsi` 1 to enable.
fn emit_enable(code: &mut Code, api: &AppApi, _ids: &Ids) {
    code.label("rt_app_enable");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_app_lookup");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.load(RDX, -16);
    call_import(code, api.enable_window);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_run`: show the window, then the system's message loop until it
/// closes. `GetMessageW` answers one for a message, zero for `WM_QUIT` and
/// minus one for an error, and both of the last two end the loop.
fn emit_run(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_run");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.mov_data_address(RCX, ids.hwnd);
    code.load_ptr(RCX, RCX);
    code.mov_imm32(RDX, SW_SHOW);
    call_import(code, api.show);
    code.label("app_run_loop");
    code.mov_data_address(RCX, ids.message);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.get_message);
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "app_run_done");
    code.mov_data_address(RCX, ids.message);
    call_import(code, api.translate);
    code.mov_data_address(RCX, ids.message);
    call_import(code, api.dispatch);
    code.jmp("app_run_loop");
    code.label("app_run_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_close`: the system's `WM_CLOSE`, which destroys the window, so
/// the loop ends and `run` returns.
fn emit_close(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_close");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.mov_data_address(RCX, ids.hwnd);
    code.load_ptr(RCX, RCX);
    code.mov_imm32(RDX, WM_CLOSE);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.post_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_wndproc`: the window procedure Windows calls. A `WM_COMMAND`
/// names a control in the low word of `wParam`, and `native_app_click`
/// (emitted by `crate::backend::app`) calls that control's compiled
/// callback. A callback that raised leaves its error pending and ends the
/// loop, so `run` returns and the generated `CheckError` reports it; any
/// other message goes to `DefWindowProcW`, which is what closes a window.
fn emit_wndproc(code: &mut Code, api: &AppApi, ids: &Ids) {
    let _ = ids;
    code.label("rt_app_wndproc");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the message, -16 `wParam`, -24 the window, -32 `lParam`.
    code.sub_rsp(80);
    code.store(-8, RDX);
    code.store(-16, R8);
    code.store(-24, RCX);
    code.store(-32, R9);
    code.cmp_imm32(RDX, WM_COMMAND);
    code.jcc(CC_E, "app_wndproc_command");
    code.cmp_imm32(RDX, WM_DESTROY);
    code.jcc(CC_E, "app_wndproc_destroy");
    code.label("app_wndproc_default");
    code.load(RCX, -24);
    code.load(RDX, -8);
    code.load(R8, -16);
    code.load(R9, -32);
    call_import(code, api.def_window);
    code.leave();
    code.ret();
    code.label("app_wndproc_destroy");
    // `PostQuitMessage(0)`: its one argument travels in `rcx`.
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_wndproc_command");
    // Only `BN_CLICKED` (the notification code, the high word of
    // `wParam`, is zero) is a click: focusing or releasing a button sends
    // `WM_COMMAND` too, and no callback of the interpreter's runs for
    // those, so they take the default answer instead.
    code.load(RAX, -16);
    code.shr_imm(RAX, 16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_wndproc_default");
    code.load(RDI, -16);
    code.and_imm32(RDI, 0xFFFF);
    code.call("native_app_click");
    code.cmp_imm32(RDX, TAG_RAISED as i32);
    code.jcc(CC_NE, "app_wndproc_clicked");
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.label("app_wndproc_clicked");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_fail`: write the line and exit 1, like the interpreter's GUI
/// reporting that it cannot open the window.
fn emit_fail(code: &mut Code, ids: &Ids) {
    let _ = ids;
    code.label("rt_app_fail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    code.call("rt_print_str");
    code.mov_imm32(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}
