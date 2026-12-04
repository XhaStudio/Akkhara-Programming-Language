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
use crate::runtime::value::{TAG_INT, TAG_STR};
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

/// The loader-filled slots: `kernel32.dll` contributes the module handle and
/// the text conversion, `user32.dll` the window class, the window, the loop
/// and the messages.
pub(crate) struct AppApi {
    pub(crate) module: u32,
    pub(crate) to_wide: u32,
    pub(crate) register: u32,
    pub(crate) create: u32,
    pub(crate) show: u32,
    pub(crate) set_text: u32,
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
        register: user32("RegisterClassExW"),
        create: user32("CreateWindowExW"),
        show: user32("ShowWindow"),
        set_text: user32("SetWindowTextW"),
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
    class_name: u32,
    default_title: u32,
    static_class: u32,
    button_class: u32,
    second_window: u32,
    window_failed: u32,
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
        class_name: data.blob(&wide(WINDOW_CLASS)),
        default_title: data.blob(&wide(DEFAULT_TITLE)),
        static_class: data.blob(&wide("STATIC")),
        button_class: data.blob(&wide("BUTTON")),
        second_window: data.intern(SECOND_WINDOW),
        window_failed: data.intern(WINDOW_FAILED),
        hwnd: data.reserve_slot(),
        count: data.reserve_slot(),
        wndclass: data.reserve_arena(WNDCLASS_SIZE),
        message: data.reserve_arena(MESSAGE_SIZE),
    };
    emit_utf16(code, &api);
    emit_screen(code, &api, &ids);
    emit_title(code, &api, &ids);
    widget(
        code,
        &api,
        &ids,
        "label",
        ids.static_class,
        ids.label,
        None,
        false,
    );
    widget(
        code,
        &api,
        &ids,
        "button",
        ids.button_class,
        ids.button,
        Some(BUTTON_WIDTH),
        true,
    );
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

/// The shared body of `rt_app_label` and `rt_app_button`: create the
/// control, then its `App-widget` handle. Slots: -8 text, -16 x, -24 y
/// (as doubles), -32 the wide block, -40 x, -48 y (as pixels), -56 width,
/// -64 the module handle, -72 the control, -80 the widget's id, -88 the
/// handle object, -104 the button's id argument.
fn widget(
    code: &mut Code,
    api: &AppApi,
    ids: &Ids,
    name: &str,
    control: u32,
    kind: u32,
    width: Option<i32>,
    with_id: bool,
) {
    let created = format!("app_{name}_created");
    code.label(&format!("rt_app_{name}"));
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(208);
    code.store(-8, RSI);
    code.store(-16, RDX);
    code.store(-24, RCX);
    if with_id {
        code.store(-104, R8);
    }
    code.mov_rr(RDI, RSI);
    code.call("rt_app_utf16");
    code.store(-32, RAX);
    pixels(code, -16, -40, -32000, 32000, &format!("app_{name}_x"));
    pixels(code, -24, -48, -32000, 32000, &format!("app_{name}_y"));
    match width {
        Some(width) => {
            code.mov_imm32(RAX, width);
            code.store(-56, RAX);
        }
        None => {
            // A label is as wide as its text, one padding each side.
            code.load(RAX, -32);
            code.load_ptr(RAX, RAX);
            code.shl_imm(RAX, 3);
            code.add_imm32(RAX, LABEL_PADDING);
            code.store(-56, RAX);
        }
    }
    code.xor_rr(RCX, RCX);
    call_import(code, api.module);
    code.store(-64, RAX);
    // The widget's own id: the count plus two (the window has one).
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(RAX, RCX);
    code.add_imm32(RAX, 2);
    code.store(-80, RAX);
    code.add_imm32(RAX, 1);
    code.store_ptr(RCX, RAX);
    // `CreateWindowExW(0, class, text, WS_CHILD | WS_VISIBLE, x, y, width,
    // height, parent, id, instance, 0)`.
    code.xor_rr(RCX, RCX);
    code.mov_data_address(RDX, control);
    code.load(R8, -32);
    code.add_imm32(R8, 8);
    code.mov_imm32(R9, WS_CHILD_VISIBLE);
    code.load(RAX, -40);
    code.store_rsp(0x20, RAX);
    code.load(RAX, -48);
    code.store_rsp(0x28, RAX);
    code.load(RAX, -56);
    code.store_rsp(0x30, RAX);
    code.mov_imm32(
        RAX,
        if width.is_some() {
            BUTTON_HEIGHT
        } else {
            LABEL_HEIGHT
        },
    );
    code.store_rsp(0x38, RAX);
    code.mov_data_address(RAX, ids.hwnd);
    code.load_ptr(RAX, RAX);
    code.store_rsp(0x40, RAX);
    if with_id {
        code.load(RAX, -104);
    } else {
        code.xor_rr(RAX, RAX);
    }
    code.store_rsp(0x48, RAX);
    code.load(RAX, -64);
    code.store_rsp(0x50, RAX);
    code.mov_imm32_zero(RAX, 0);
    code.store_rsp(0x58, RAX);
    call_import(code, api.create);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, &created);
    code.mov_data_address(RDI, ids.window_failed);
    code.call("rt_app_fail");
    code.label(&created);
    code.store(-72, RAX);
    // The handle: `{id, class: "widget", kind}`.
    code.mov_data_address(RDI, ids.widget_class);
    code.call("rt_obj_new");
    code.store(-88, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -80);
    code.call("rt_obj_set");
    code.load(RDI, -88);
    code.mov_data_address(RSI, ids.class_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, ids.widget);
    code.call("rt_obj_set");
    code.load(RDI, -88);
    code.mov_data_address(RSI, ids.kind_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.mov_data_address(RCX, kind);
    code.call("rt_obj_set");
    code.load(RAX, -88);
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
