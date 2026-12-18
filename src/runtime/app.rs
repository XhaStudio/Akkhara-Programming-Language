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
//! | `rt_app_window_lookup` | `rdi` = a window handle | `rax` = its record |
//! | `rt_app_title` | `rdi` = a window handle, `rsi` = text | -- |
//! | `rt_app_widget` | `rdi` = a window handle, `rsi` = kind, ... | the widget's handle |
//! | `rt_app_run` | `rdi` = a window handle | -- (blocks until it closes) |
//! | `rt_app_close` | `rdi` = a window handle | -- |
//! | `rt_app_wndproc` | `rcx` = hwnd, `rdx` = message, `r8`, `r9` | `rax` |
//! | `rt_app_message` | `rdi` = text | -- (a `MessageBoxW` with OK) |
//! | `rt_app_ask` | `rdi` = text | `rax` = 1 for Yes, 0 otherwise |
//! | `rt_app_pick_file` | -- | `rax` = the chosen path, or empty text |
//! | `rt_app_fail` | `rdi` = text | -- (prints it and exits 1) |
//!
//! A program may open up to `MAX_WINDOWS` windows: each keeps its own record
//! `{id, hwnd}`, `App.run(w)` shows every open window and drives the loop
//! until `w` closes, and only the active window's button callbacks run --
//! what the interpreter's GUI does. The handles' ids come from one shared
//! counter, so a window handle and a widget handle can never be one id.
//!
//! One difference from the interpreter's GUI belongs to the slice, and this
//! file says so rather than hiding it: **the system paints the widgets** -- a
//! label and a button are the `STATIC` and `BUTTON` controls, which Windows
//! draws itself, so `gdi32` is not imported (the interpreter draws its
//! widgets with `egui`).
//!
//! The handles are ordinary objects, as they are when interpreted:
//! `App-window {id, class: "window"}` and
//! `App-widget {id, class: "widget", kind: "label" | "button"}`.

use crate::backend::x86_64::encode::*;
use crate::backend::x86_64::{Code, Data, Import};
use crate::runtime::print::call_import;
use crate::runtime::serve::TAG_RAISED;
use crate::runtime::value::{TAG_BOOL, TAG_FLOAT, TAG_INT, TAG_LIST, TAG_OBJECT, TAG_STR};
use crate::runtime::Target;

/// The class `rt_app_screen` registers: a compiled program owns one window
/// class, where the interpreter's windows belong to its GUI thread.
pub(crate) const WINDOW_CLASS: &str = "AkkharaAppWindow";

/// The object classes the handles carry, the interpreter's own names.
const WINDOW_OBJECT: &str = "App-window";
const WIDGET_OBJECT: &str = "App-widget";

/// The title `App.screen` gives a window, as the interpreter does.
const DEFAULT_TITLE: &str = "Akkhara App";

/// How many windows one program may open: the window record table's length.
const MAX_WINDOWS: usize = 16;

/// One window record: `{ id, hwnd }` (16 bytes); a closed window's hwnd is 0.
const WINDOW_RECORD: usize = 16;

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

/// `MessageBoxW` buttons and answers, and the file chooser's flags.
const MB_OK: i32 = 0;
const MB_YESNO: i32 = 4;
const IDYES: i32 = 6;
const OPEN_FILE_FLAGS: i32 = 0x0008_1808;
/// `OPENFILENAMEW` is 152 bytes on x86_64; the path buffer holds 520 UTF-16
/// units, the largest `MAX_PATH` plus room the dialog asks for.
const OPEN_FILE_STRUCT: usize = 152;
const OPEN_FILE_BUFFER: usize = 1040;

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
/// The combo box and list box messages the list widgets send.
const CB_ADDSTRING: i32 = 0x0143;
const CB_RESETCONTENT: i32 = 0x014B;
const CB_GETCOUNT: i32 = 0x0146;
const CB_GETCURSEL: i32 = 0x0147;
const CB_GETLBTEXT: i32 = 0x0148;
const CB_GETLBTEXTLEN: i32 = 0x0149;
const CB_SETCURSEL: i32 = 0x014E;
const LB_ADDSTRING: i32 = 0x0180;
const LB_RESETCONTENT: i32 = 0x0184;
const LB_SETCURSEL: i32 = 0x0186;
const LB_GETCURSEL: i32 = 0x0188;
const LB_GETTEXT: i32 = 0x0189;
const LB_GETTEXTLEN: i32 = 0x018A;
const LB_GETCOUNT: i32 = 0x018B;
const CBS_DROPDOWNLIST: i32 = 0x0003;
const LBS_NOTIFY: i32 = 0x0001;
const COMBO_STYLE: i32 = WS_CHILD_VISIBLE | CBS_DROPDOWNLIST | WS_VSCROLL;
const LISTBOX_STYLE: i32 = WS_CHILD_VISIBLE | WS_BORDER | WS_VSCROLL | LBS_NOTIFY;
/// A choice has the interpreter's fixed size; a listbox is at least 24 pixels.
const CHOICE_WIDTH: i32 = 150;
const CHOICE_HEIGHT: i32 = 26;
const MIN_LIST_SIZE: i32 = 24;
/// A widget record is 96 bytes: `{ id, hwnd, kind, x, y, w, h, data }`
/// (64 bytes) and the style (step 8K-5): `fg`, `bg`, `brush`, `font`.
/// `data` is a table's `{ headers, rows }` block, a canvas's shape list or
/// an image's `{ bitmap, path }` block, or 0.
const WIDGET_RECORD: usize = 96;
/// A colour that was never set (`COLORREF` uses only the low 24 bits).
const STYLE_UNSET: i32 = -1;
const STYLE_FG: i32 = 64;
const STYLE_BG: i32 = 72;
const STYLE_BRUSH: i32 = 80;
const STYLE_FONT: i32 = 88;
/// The parent window colours a control's text and background (`WM_CTLCOLOR*`)
/// and hands a control its font (`WM_SETFONT`).
const WM_CTLCOLOREDIT: i32 = 0x0133;
const WM_CTLCOLORLISTBOX: i32 = 0x0134;
const WM_CTLCOLORBTN: i32 = 0x0135;
const WM_CTLCOLORSTATIC: i32 = 0x0138;
const WM_SETFONT: i32 = 0x0030;
/// Key presses and timers (step 8K-6): `on_key` bindings and `every` timers
/// live in two small tables, each capped at 32 entries.
const WM_KEYDOWN: i32 = 0x0100;
const WM_TIMER: i32 = 0x0113;
const MAX_KEYS: usize = 32;
const KEY_RECORD: usize = 24;
const MAX_TIMERS: usize = 32;
const TIMER_RECORD: usize = 32;
const FIRST_TIMER_ID: i32 = 300;
/// Every key name `App.on_key` accepts, and the Windows virtual-key code it
/// stands for (the interpreter's `parse_key`).
const KEY_NAMES: &[(&str, i32)] = &[
    ("enter", 0x0D),
    ("return", 0x0D),
    ("escape", 0x1B),
    ("esc", 0x1B),
    ("space", 0x20),
    ("spacebar", 0x20),
    ("tab", 0x09),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("insert", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pgup", 0x21),
    ("pagedown", 0x22),
    ("pgdn", 0x22),
    ("up", 0x26),
    ("arrowup", 0x26),
    ("down", 0x28),
    ("arrowdown", 0x28),
    ("left", 0x25),
    ("arrowleft", 0x25),
    ("right", 0x27),
    ("arrowright", 0x27),
    ("f1", 0x70),
    ("f2", 0x71),
    ("f3", 0x72),
    ("f4", 0x73),
    ("f5", 0x74),
    ("f6", 0x75),
    ("f7", 0x76),
    ("f8", 0x77),
    ("f9", 0x78),
    ("f10", 0x79),
    ("f11", 0x7A),
    ("f12", 0x7B),
    ("a", 0x41),
    ("b", 0x42),
    ("c", 0x43),
    ("d", 0x44),
    ("e", 0x45),
    ("f", 0x46),
    ("g", 0x47),
    ("h", 0x48),
    ("i", 0x49),
    ("j", 0x4A),
    ("k", 0x4B),
    ("l", 0x4C),
    ("m", 0x4D),
    ("n", 0x4E),
    ("o", 0x4F),
    ("p", 0x50),
    ("q", 0x51),
    ("r", 0x52),
    ("s", 0x53),
    ("t", 0x54),
    ("u", 0x55),
    ("v", 0x56),
    ("w", 0x57),
    ("x", 0x58),
    ("y", 0x59),
    ("z", 0x5A),
    ("0", 0x30),
    ("1", 0x31),
    ("2", 0x32),
    ("3", 0x33),
    ("4", 0x34),
    ("5", 0x35),
    ("6", 0x36),
    ("7", 0x37),
    ("8", 0x38),
    ("9", 0x39),
    ("+", 0xBB),
    ("plus", 0xBB),
    ("-", 0xBD),
    ("minus", 0xBD),
    ("/", 0xBF),
    ("slash", 0xBF),
    (".", 0xBE),
    ("period", 0xBE),
    ("dot", 0xBE),
    (",", 0xBC),
    ("comma", 0xBC),
];
/// How a table's row line joins its cells in the list box.
const TABLE_SEP: &str = " | ";
/// A canvas holds at most this many shapes, one 64-byte record each.
const MAX_SHAPES: usize = 256;
const SHAPE_RECORD: usize = 64;
const CANVAS_BLOCK: usize = 16 + SHAPE_RECORD * MAX_SHAPES;
const SHAPE_RECT: i32 = 1;
const SHAPE_CIRCLE: i32 = 2;
const SHAPE_LINE: i32 = 3;
const SHAPE_TEXT: i32 = 4;
/// The canvas/image child windows paint themselves in `WM_PAINT`.
const WM_PAINT: i32 = 0x000F;
const PAINT_STRUCT: usize = 72;
const WHITE_BRUSH: i32 = 0;
const PS_SOLID: i32 = 0;
const BK_TRANSPARENT: i32 = 1;
/// An image block is `{ bitmap, path }`; the GDI+ startup input is 24 bytes.
const IMAGE_BLOCK: usize = 16;
const GDIPLUS_INPUT: usize = 24;
/// The interpreter's named colours, as `COLORREF` (`r | g<<8 | b<<16`).
const COLORS: &[(&str, i32)] = &[
    ("black", 0x00_00_00),
    ("white", 0xFF_FF_FF),
    ("red", 0xE5 | (0x39 << 8) | (0x35 << 16)),
    ("green", 0x43 | (0xA0 << 8) | (0x47 << 16)),
    ("blue", 0x1E | (0x88 << 8) | (0xE5 << 16)),
    ("yellow", 0xFD | (0xD8 << 8) | (0x35 << 16)),
    ("orange", 0xFB | (0x8C << 8) | (0x00 << 16)),
    ("purple", 0x8E | (0x24 << 8) | (0xAA << 16)),
    ("pink", 0xEC | (0x40 << 8) | (0x7A << 16)),
    ("brown", 0x6D | (0x4C << 8) | (0x41 << 16)),
    ("gray", 0x75 | (0x75 << 8) | (0x75 << 16)),
    ("grey", 0x75 | (0x75 << 8) | (0x75 << 16)),
    ("lightgray", 0xD4 | (0xD4 << 8) | (0xD4 << 16)),
    ("lightgrey", 0xD4 | (0xD4 << 8) | (0xD4 << 16)),
    ("darkgray", 0x42 | (0x42 << 8) | (0x42 << 16)),
    ("darkgrey", 0x42 | (0x42 << 8) | (0x42 << 16)),
    ("cyan", 0x00 | (0xAC << 8) | (0xC1 << 16)),
    ("aqua", 0x00 | (0xAC << 8) | (0xC1 << 16)),
    ("magenta", 0xD8 | (0x1B << 8) | (0x60 << 16)),
    ("navy", 0x1F | (0x38 << 8) | (0x64 << 16)),
    ("teal", 0x00 | (0x83 << 8) | (0x8F << 16)),
    ("lime", 0x7C | (0xB3 << 8) | (0x42 << 16)),
    ("olive", 0x80 | (0x80 << 8) | (0x00 << 16)),
    ("maroon", 0x6D | (0x1C << 8) | (0x1C << 16)),
    ("silver", 0xBD | (0xBD << 8) | (0xBD << 16)),
    ("gold", 0xFF | (0xC1 << 8) | (0x07 << 16)),
    ("skyblue", 0x81 | (0xD4 << 8) | (0xFA << 16)),
];
const SWP_NOSIZE: i32 = 0x0001;
const SWP_NOMOVE: i32 = 0x0002;
const SWP_NOZORDER: i32 = 0x0004;
const SWP_NOACTIVATE: i32 = 0x0010;

/// What a handle that no widget owns reports.
const MISSING_HANDLE: &str = "E121 App handle ကို ရှာမတွေ့ပါ။\n";
/// A choice needs at least one item, as it does when interpreted.
const CHOICE_EMPTY: &str =
    "E122 \"choice\" widget အတွက် item တစ်ခုထက်မကပါသော list တစ်ခု လိုအပ်ပါသည်။\n";
/// `set` names an item the widget does not hold.
const MISSING_ITEM: &str = "E122 ရွေးထားသော item သည် widget ၏ items ထဲတွင် မ ပါပါ။\n";
/// `items` and `set_items` work on choice, listbox and table.
const ITEMS_KIND: &str =
    "E122 \"items\" နှင့် \"set_items\" ကို choice သို့မဟုတ် listbox သို့မဟုတ် table widget တွင်သာ သုံးနိုင်ပါသည်။\n";
/// A table operation given another kind of widget.
const TABLE_KIND: &str = "E122 ဤ operation အတွက် table widget လိုအပ်ပါသည်။\n";
/// A row or a column a table does not have.
const TABLE_CELL: &str = "E122 အတန်း သို့မဟုတ် ကော်လံ မ ရှိပါ။\n";
/// `set(table, value)` wants a whole number (or -1).
const TABLE_INDEX: &str =
    "E122 table ၏ set အတွက် အတန်း နံပါတ် (ကိန်းပြည့်) လိုအပ်ပါသည်။\n";
/// `set(table, index)` names a row the table does not have.
const TABLE_RANGE: &str = "E122 table တွင် ထို အတန်း မ ရှိပါ။\n";
/// A drawing call given a handle that is not a canvas.
const CANVAS_KIND: &str = "E122 canvas handle တစ်ခု လိုအပ်ပါသည်။\n";
/// A canvas that already holds `MAX_SHAPES` shapes.
const CANVAS_FULL: &str = "E122 canvas တွင် shape 256 ခုအထိသာ ဆွဲနိုင်ပါသည်။\n";
/// A colour name or hex value the interpreter does not know (`E125`).
const BAD_COLOR: &str = "E125 အရောင်နာမည်ကို မသိပါ။ နာမည် (red, blue, ...) သို့မဟုတ် hex (\"#1F3864\") ကို သုံးပါ။\n";
/// `get` on a canvas has no single value.
const CANVAS_GET: &str = "E122 \"canvas\" widget အတွက် get မရပါ။\n";
/// `set` on a canvas is refused as it is when interpreted.
const CANVAS_SET: &str = "E122 \"canvas\" widget အတွက် set မရပါ။\n";
/// A picture GDI+ cannot read.
const IMAGE_READ: &str =
    "E122 ပုံဖိုင်ကို ဖတ်၍ မရပါ။ (png/jpeg/bmp/gif/webp ကို ထောက်ပံ့ပါသည်)\n";
/// A checkbox's `set` takes `True` or `False` only.
const CHECKBOX_BOOL: &str =
    "E122 \"checkbox\" widget သည် \"set\" ကို မထောက်ပံ့ပါ။ True သို့မဟုတ် False လိုအပ်ပါသည်။\n";
/// `App.number` given text that does not read as a number (`E128`).
const NUMBER_BAD: &str = "E128 စာသားသည် ကိန်းဂဏန်း မဟုတ်ပါ။ App.number အတွက် ကိန်းဂဏန်းစာသား (ဥပမာ \"12\", \"-3.5\") လိုအပ်ပါသည်။\n";
/// `App.number` on a checkbox (`E126`).
const NUMBER_BOOL: &str = "E126 \"App.number\" သည် checkbox (True/False) ကို ကိန်းအဖြစ် မဖတ်နိုင်ပါ။ App.get ကို သုံးပါ။\n";
/// `App.number` on a table or a canvas (`E122`).
const NUMBER_KIND: &str = "E122 \"App.number\" ကို ဤ widget တွင် မသုံးနိုင်ပါ။\n";
/// `App.number` given something that is neither a widget nor text (`E126`).
const NUMBER_ARG: &str =
    "E126 \"App.number\" ၏ argument သည် widget သို့မဟုတ် စာသား ဖြစ်ရပါသည်။\n";
/// `App.on_key` given a key name it does not know (`E124`).
const BAD_KEY: &str = "E124 App.on_key — key အမည်ကို မသိပါ။ (Enter, Escape, Space, Tab, Up/Down/Left/Right, F1-F12, a-z, 0-9, + - / . , ကို သုံးနိုင်ပါသည်)\n";
/// `App.on_key` past its 32 bindings (`E124`).
const KEY_LIMIT: &str = "E124 App.on_key — key binding 32 ခုအထိသာ ထည့်နိုင်ပါသည်။\n";
/// `App.every` with zero milliseconds (`E124`).
const EVERY_ZERO: &str = "E124 App.every — အချိန်အပိုင်းအခြားသည် 1 မီလီစက္န့် အနည်းဆုံး ဖြစ်ရပါသည်။\n";
/// `App.every` past its 32 timers (`E124`).
const TIMER_LIMIT: &str = "E124 App.every — timer 32 ခုအထိသာ ထည့်နိုင်ပါသည်။\n";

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
    pub(crate) message_box: u32,
    pub(crate) open_file: u32,
    pub(crate) lstrlen: u32,
    pub(crate) begin_paint: u32,
    pub(crate) end_paint: u32,
    pub(crate) invalidate: u32,
    pub(crate) create_solid_brush: u32,
    pub(crate) create_pen: u32,
    pub(crate) select_object: u32,
    pub(crate) delete_object: u32,
    pub(crate) get_stock_object: u32,
    pub(crate) rectangle: u32,
    pub(crate) ellipse: u32,
    pub(crate) move_to: u32,
    pub(crate) line_to: u32,
    pub(crate) set_text_color: u32,
    pub(crate) set_bk_mode: u32,
    pub(crate) set_bk_color: u32,
    pub(crate) text_out: u32,
    pub(crate) create_font: u32,
    pub(crate) fill_rect: u32,
    pub(crate) set_timer: u32,
    pub(crate) gdip_startup: u32,
    pub(crate) gdip_bitmap_from_file: u32,
    pub(crate) gdip_image_width: u32,
    pub(crate) gdip_image_height: u32,
    pub(crate) gdip_from_hdc: u32,
    pub(crate) gdip_draw_image: u32,
    pub(crate) gdip_delete_graphics: u32,
    pub(crate) gdip_dispose_image: u32,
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
    let lstrlen = data.reserve_slot();
    imports.push(Import {
        dll: "kernel32.dll",
        name: "lstrlenW",
        slot: lstrlen,
    });
    fn imp(
        data: &mut Data,
        imports: &mut Vec<Import>,
        dll: &'static str,
        name: &'static str,
    ) -> u32 {
        let slot = data.reserve_slot();
        imports.push(Import { dll, name, slot });
        slot
    }
    let mut sym = |dll: &'static str, name: &'static str| imp(data, imports, dll, name);
    let api = AppApi {
        module,
        to_wide,
        from_wide,
        register: sym("user32.dll", "RegisterClassExW"),
        create: sym("user32.dll", "CreateWindowExW"),
        show: sym("user32.dll", "ShowWindow"),
        set_text: sym("user32.dll", "SetWindowTextW"),
        get_text: sym("user32.dll", "GetWindowTextW"),
        send_message: sym("user32.dll", "SendMessageW"),
        set_position: sym("user32.dll", "SetWindowPos"),
        enable_window: sym("user32.dll", "EnableWindow"),
        get_message: sym("user32.dll", "GetMessageW"),
        translate: sym("user32.dll", "TranslateMessage"),
        dispatch: sym("user32.dll", "DispatchMessageW"),
        def_window: sym("user32.dll", "DefWindowProcW"),
        post_quit: sym("user32.dll", "PostQuitMessage"),
        post_message: sym("user32.dll", "PostMessageW"),
        message_box: sym("user32.dll", "MessageBoxW"),
        begin_paint: sym("user32.dll", "BeginPaint"),
        end_paint: sym("user32.dll", "EndPaint"),
        invalidate: sym("user32.dll", "InvalidateRect"),
        fill_rect: sym("user32.dll", "FillRect"),
        set_timer: sym("user32.dll", "SetTimer"),
        open_file: sym("comdlg32.dll", "GetOpenFileNameW"),
        create_solid_brush: sym("gdi32.dll", "CreateSolidBrush"),
        create_pen: sym("gdi32.dll", "CreatePen"),
        select_object: sym("gdi32.dll", "SelectObject"),
        delete_object: sym("gdi32.dll", "DeleteObject"),
        get_stock_object: sym("gdi32.dll", "GetStockObject"),
        rectangle: sym("gdi32.dll", "Rectangle"),
        ellipse: sym("gdi32.dll", "Ellipse"),
        move_to: sym("gdi32.dll", "MoveToEx"),
        line_to: sym("gdi32.dll", "LineTo"),
        set_text_color: sym("gdi32.dll", "SetTextColor"),
        set_bk_mode: sym("gdi32.dll", "SetBkMode"),
        set_bk_color: sym("gdi32.dll", "SetBkColor"),
        text_out: sym("gdi32.dll", "TextOutW"),
        create_font: sym("gdi32.dll", "CreateFontW"),
        gdip_startup: sym("gdiplus.dll", "GdiplusStartup"),
        gdip_bitmap_from_file: sym("gdiplus.dll", "GdipCreateBitmapFromFile"),
        gdip_image_width: sym("gdiplus.dll", "GdipGetImageWidth"),
        gdip_image_height: sym("gdiplus.dll", "GdipGetImageHeight"),
        gdip_from_hdc: sym("gdiplus.dll", "GdipCreateFromHDC"),
        gdip_draw_image: sym("gdiplus.dll", "GdipDrawImageRectI"),
        gdip_delete_graphics: sym("gdiplus.dll", "GdipDeleteGraphics"),
        gdip_dispose_image: sym("gdiplus.dll", "GdipDisposeImage"),
        lstrlen,
    };
    Some(api)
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
    choice: u32,
    listbox: u32,
    table: u32,
    canvas: u32,
    image: u32,
    empty: u32,
    class_name: u32,
    default_title: u32,
    static_class: u32,
    button_class: u32,
    edit_class: u32,
    combo_class: u32,
    listbox_class: u32,
    window_limit: u32,
    window_failed: u32,
    missing: u32,
    checkbox_bool: u32,
    choice_empty: u32,
    missing_item: u32,
    items_kind: u32,
    table_sep: u32,
    table_kind: u32,
    table_cell: u32,
    table_index: u32,
    table_range: u32,
    /// The interned colour names, in the order of `COLORS`.
    colors: Vec<u32>,
    canvas_kind: u32,
    canvas_full: u32,
    bad_color: u32,
    canvas_get: u32,
    canvas_set: u32,
    image_read: u32,
    number_bad: u32,
    number_bool: u32,
    number_kind: u32,
    number_arg: u32,
    /// The interned key names, in the order of `KEY_NAMES`, and the event
    /// strings and tables (step 8K-6).
    key_names: Vec<u32>,
    bad_key: u32,
    key_limit: u32,
    every_zero: u32,
    timer_limit: u32,
    keys: u32,
    key_count: u32,
    timers: u32,
    timer_count: u32,
    /// The `PAINTSTRUCT`, the canvas `RECT`, GDI+ token/slots and input.
    paint: u32,
    paint_rect: u32,
    gdiplus_token: u32,
    gdiplus_tmp: u32,
    gdiplus_out: u32,
    gdiplus_input: u32,
    /// One 56-byte record a widget: `{ id, hwnd, kind, x, y, w, h }`.
    records: u32,
    /// One 16-byte record a window: `{ id, hwnd }`; hwnd 0 means closed.
    windows: u32,
    /// How many windows the program has opened (closed ones included).
    window_count: u32,
    /// The `HWND` of the window `App.run` is driving, or 0: only its buttons'
    /// callbacks run, and its close ends the message loop.
    active: u32,
    /// Windows and widgets take their ids from one counter, as they do when
    /// interpreted, so a handle can never be mistaken for the other kind.
    next_id: u32,
    /// How many widgets the program has made, the record table's length.
    count: u32,
    /// The `WNDCLASSEXW` and the `MSG` the routines fill in.
    wndclass: u32,
    message: u32,
    /// The `OPENFILENAMEW` the file chooser fills in.
    open_file: u32,
}

/// Emit the whole library: `api` is the slots, and `data` holds everything
/// the routines write at run time.
pub(crate) fn emit(code: &mut Code, data: &mut Data, api: AppApi) {
    let color_ids: Vec<u32> = COLORS.iter().map(|(name, _)| data.intern(name)).collect();
    let key_ids: Vec<u32> = KEY_NAMES.iter().map(|(name, _)| data.intern(name)).collect();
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
        choice: data.intern("choice"),
        listbox: data.intern("listbox"),
        table: data.intern("table"),
        canvas: data.intern("canvas"),
        image: data.intern("image"),
        empty: data.intern(""),
        class_name: data.blob(&wide(WINDOW_CLASS)),
        default_title: data.blob(&wide(DEFAULT_TITLE)),
        static_class: data.blob(&wide("STATIC")),
        button_class: data.blob(&wide("BUTTON")),
        edit_class: data.blob(&wide("EDIT")),
        combo_class: data.blob(&wide("COMBOBOX")),
        listbox_class: data.blob(&wide("LISTBOX")),
        window_limit: data.intern(&format!(
            "App တွင် ဝင်းဒိုး {} ခုထက် ပို ဖွင့်၍ မရပါ။\n",
            MAX_WINDOWS
        )),
        window_failed: data.intern(WINDOW_FAILED),
        missing: data.intern(MISSING_HANDLE),
        checkbox_bool: data.intern(CHECKBOX_BOOL),
        choice_empty: data.intern(CHOICE_EMPTY),
        missing_item: data.intern(MISSING_ITEM),
        items_kind: data.intern(ITEMS_KIND),
        table_sep: data.intern(TABLE_SEP),
        table_kind: data.intern(TABLE_KIND),
        table_cell: data.intern(TABLE_CELL),
        table_index: data.intern(TABLE_INDEX),
        table_range: data.intern(TABLE_RANGE),
        colors: color_ids,
        canvas_kind: data.intern(CANVAS_KIND),
        canvas_full: data.intern(CANVAS_FULL),
        bad_color: data.intern(BAD_COLOR),
        canvas_get: data.intern(CANVAS_GET),
        canvas_set: data.intern(CANVAS_SET),
        image_read: data.intern(IMAGE_READ),
        number_bad: data.intern(NUMBER_BAD),
        number_bool: data.intern(NUMBER_BOOL),
        number_kind: data.intern(NUMBER_KIND),
        number_arg: data.intern(NUMBER_ARG),
        key_names: key_ids,
        bad_key: data.intern(BAD_KEY),
        key_limit: data.intern(KEY_LIMIT),
        every_zero: data.intern(EVERY_ZERO),
        timer_limit: data.intern(TIMER_LIMIT),
        keys: data.reserve_arena(KEY_RECORD * MAX_KEYS),
        key_count: data.reserve_slot(),
        timers: data.reserve_arena(TIMER_RECORD * MAX_TIMERS),
        timer_count: data.reserve_slot(),
        paint: data.reserve_arena(PAINT_STRUCT + 8),
        paint_rect: data.reserve_arena(16),
        gdiplus_token: data.reserve_slot(),
        gdiplus_tmp: data.reserve_slot(),
        gdiplus_out: data.reserve_arena(16),
        gdiplus_input: data.reserve_arena(GDIPLUS_INPUT),
        records: data.reserve_arena(WIDGET_RECORD * MAX_WIDGETS),
        windows: data.reserve_arena(WINDOW_RECORD * MAX_WINDOWS),
        window_count: data.reserve_slot(),
        active: data.reserve_slot(),
        next_id: data.reserve_slot(),
        count: data.reserve_slot(),
        wndclass: data.reserve_arena(WNDCLASS_SIZE),
        message: data.reserve_arena(MESSAGE_SIZE),
        open_file: data.reserve_arena(OPEN_FILE_STRUCT + 8),
    };
    emit_utf16(code, &api);
    emit_screen(code, &api, &ids);
    emit_title(code, &api, &ids);
    emit_widget(code, &api, &ids);
    emit_lookup(code, &ids);
    emit_window_lookup(code, &ids);
    emit_get(code, &api, &ids);
    emit_set(code, &api, &ids);
    emit_move(code, &api, &ids);
    emit_size(code, &api, &ids);
    emit_show(code, &api, &ids);
    emit_enable(code, &api, &ids);
    emit_run(code, &api, &ids);
    emit_close(code, &api, &ids);
    emit_wndproc(code, &api, &ids);
    emit_dialog(code, &api, &ids);
    emit_list(code, &api, &ids);
    emit_table_widgets(code, &api, &ids);
    emit_graphics(code, &api, &ids);
    emit_style(code, &api, &ids);
    emit_events(code, &api, &ids);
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
/// handle. A window past `MAX_WINDOWS`, or one the system will not create,
/// prints a line and exits 1.
fn emit_screen(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_screen");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 width, -16 height, -24 the module handle, -32 the handle object,
    // -40 and -48 the two doubles as they arrive, -56 the window's id, -64
    // the `HWND`; `CreateWindowExW`'s eight stack arguments start at
    // `[rsp + 0x20]`.
    code.sub_rsp(176);
    code.store(-40, RDI);
    code.store(-48, RSI);
    pixels(code, -40, -8, MIN_WIDTH, MAX_WIDTH, "app_screen_width");
    pixels(code, -48, -16, MIN_HEIGHT, MAX_HEIGHT, "app_screen_height");
    // The record table holds `MAX_WINDOWS` windows.
    code.mov_data_address(RCX, ids.window_count);
    code.load_ptr(RAX, RCX);
    code.cmp_imm32(RAX, MAX_WINDOWS as i32);
    code.jcc(CC_L, "app_screen_build");
    code.mov_data_address(RDI, ids.window_limit);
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
    code.store(-64, RAX);
    // The id, shared with the widget handles.
    code.mov_data_address(RCX, ids.next_id);
    code.load_ptr(RAX, RCX);
    code.inc(RAX);
    code.store_ptr(RCX, RAX);
    code.store(-56, RAX);
    // The record `{ id, hwnd }`.
    code.mov_data_address(RCX, ids.window_count);
    code.load_ptr(RDX, RCX);
    code.inc(RDX);
    code.store_ptr(RCX, RDX);
    code.dec(RDX);
    code.shl_imm(RDX, 4);
    code.mov_data_address(R10, ids.windows);
    code.add_rr(RDX, R10);
    code.load(RCX, -56);
    code.store_ptr(RDX, RCX);
    code.load(RCX, -64);
    code.store_ptr_disp32(RDX, 8, RCX);
    // The handle: `{id, class: "window"}`, as the interpreter's.
    code.mov_data_address(RDI, ids.window_class);
    code.call("rt_obj_new");
    code.store(-32, RAX);
    code.mov_rr(RDI, RAX);
    code.mov_data_address(RSI, ids.id_field);
    code.mov_imm32(RDX, TAG_INT as i32);
    code.load(RCX, -56);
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

/// `rt_app_title`: `SetWindowTextW` on that window, from the text. A closed
/// window (already destroyed) is left as it is, as the interpreter does.
fn emit_title(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_title");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the text, -16 the window handle, -24 the hwnd, -32 the wide block.
    code.sub_rsp(64);
    code.store(-8, RSI);
    code.store(-16, RDI);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_title_done");
    code.store(-24, RAX);
    code.load(RDI, -8);
    code.call("rt_app_utf16");
    code.store(-32, RAX);
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.add_imm32(RDX, 8);
    call_import(code, api.set_text);
    code.label("app_title_done");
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
    // -136 control, -144 record, -152 handle, -160 window handle, -168 parent
    // hwnd.
    code.sub_rsp(240);
    code.store(-8, RSI);
    code.store(-16, RDX);
    code.store(-24, RCX);
    code.store(-32, R8);
    code.store(-40, R9);
    code.store(-48, R10);
    code.store(-56, R11);
    code.store(-160, RDI);
    code.load(RDI, -160);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-168, RAX);
    // The caption, converted once for both the control and its width. A
    // choice or a listbox hands its items list in that slot instead, and a
    // control with no caption keeps the slot zero (it sits in the stack).
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_L, "app_widget_caption");
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);
    code.jmp("app_widget_no_text");
    code.label("app_widget_caption");
    code.load(RAX, -16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_widget_caption_make");
    code.xor_rr(RAX, RAX);
    code.store(-64, RAX);
    code.jmp("app_widget_no_text");
    code.label("app_widget_caption_make");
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
    // A choice has its fixed size; a listbox is at least 24 x 24.
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_widget_not_choice");
    code.mov_imm32(RAX, CHOICE_WIDTH);
    code.store(-88, RAX);
    code.mov_imm32(RAX, CHOICE_HEIGHT);
    code.store(-96, RAX);
    code.label("app_widget_not_choice");
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 7);
    code.jcc(CC_E, "app_widget_list_size");
    code.cmp_imm32(RAX, 8);
    code.jcc(CC_E, "app_widget_list_size");
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_NE, "app_widget_size_ready");
    // A canvas is at least 16 x 16 pixels.
    code.load(RAX, -88);
    code.cmp_imm32(RAX, 16);
    code.jcc(CC_GE, "app_widget_cv_w");
    code.mov_imm32(RAX, 16);
    code.store(-88, RAX);
    code.label("app_widget_cv_w");
    code.load(RAX, -96);
    code.cmp_imm32(RAX, 16);
    code.jcc(CC_GE, "app_widget_size_ready");
    code.mov_imm32(RAX, 16);
    code.store(-96, RAX);
    code.jmp("app_widget_size_ready");
    code.label("app_widget_list_size");
    code.load(RAX, -88);
    code.cmp_imm32(RAX, MIN_LIST_SIZE);
    code.jcc(CC_GE, "app_widget_lb_w");
    code.mov_imm32(RAX, MIN_LIST_SIZE);
    code.store(-88, RAX);
    code.label("app_widget_lb_w");
    code.load(RAX, -96);
    code.cmp_imm32(RAX, MIN_LIST_SIZE);
    code.jcc(CC_GE, "app_widget_size_ready");
    code.mov_imm32(RAX, MIN_LIST_SIZE);
    code.store(-96, RAX);
    code.label("app_widget_size_ready");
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
    code.mov_data_address(R10, ids.combo_class);
    code.mov_imm32(R11, COMBO_STYLE);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_E, "app_widget_style_ready");
    code.mov_data_address(R10, ids.listbox_class);
    code.mov_imm32(R11, LISTBOX_STYLE);
    code.cmp_imm32(RAX, 7);
    code.jcc(CC_E, "app_widget_style_ready");
    code.cmp_imm32(RAX, 8);
    code.jcc(CC_E, "app_widget_style_ready");
    // A canvas and an image are child windows of our own class, painting
    // themselves in `WM_PAINT`.
    code.mov_data_address(R10, ids.class_name);
    code.mov_imm32(R11, WS_CHILD_VISIBLE);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_E, "app_widget_style_ready");
    code.cmp_imm32(RAX, 10);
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
    // The handle's own id, from the counter windows and widgets share.
    code.mov_data_address(RCX, ids.next_id);
    code.load_ptr(RAX, RCX);
    code.inc(RAX);
    code.store_ptr(RCX, RAX);
    code.store(-128, RAX);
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
    code.load(RAX, -168);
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
    // The record `move`/`size`/`show` read back: index = the record count.
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(RAX, RCX);
    code.inc(RAX);
    code.store_ptr(RCX, RAX);
    code.dec(RAX);
    code.mov_imm32(RDX, WIDGET_RECORD as i32);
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
    // A table's `{ headers, rows }` block, a canvas's shape list or an
    // image's `{ bitmap, path }` block; 0 for every other kind.
    code.load(RCX, -8);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_L, "app_widget_no_data");
    code.load(RCX, -16);
    code.jmp("app_widget_data_ready");
    code.label("app_widget_no_data");
    code.xor_rr(RCX, RCX);
    code.label("app_widget_data_ready");
    code.store_ptr_disp32(RAX, 56, RCX);
    // No colour or font yet: both colours are unset, brush and font zero.
    code.mov_imm32(RDX, STYLE_UNSET);
    code.store_ptr_disp32(RAX, STYLE_FG, RDX);
    code.store_ptr_disp32(RAX, STYLE_BG, RDX);
    code.xor_rr(RDX, RDX);
    code.store_ptr_disp32(RAX, STYLE_BRUSH, RDX);
    code.store_ptr_disp32(RAX, STYLE_FONT, RDX);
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
    code.cmp_imm32(RAX, 5);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.choice);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.listbox);
    code.cmp_imm32(RAX, 7);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.table);
    code.cmp_imm32(RAX, 8);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.canvas);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_E, "app_widget_kind_ready");
    code.mov_data_address(RCX, ids.image);
    code.label("app_widget_kind_ready");
    code.load(RDI, -152);
    code.mov_data_address(RSI, ids.kind_field);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.call("rt_obj_set");
    // A choice or a listbox gets its items from the list it was given; a
    // choice with no items is the interpreter's `E122`.
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_widget_fill_check");
    code.load(RSI, -16);
    code.load_ptr_disp32(RAX, RSI, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_widget_fill_do");
    code.mov_data_address(RDI, ids.choice_empty);
    code.call("rt_app_fail");
    code.label("app_widget_fill_check");
    code.load(RAX, -8);
    code.cmp_imm32(RAX, 7);
    code.jcc(CC_E, "app_widget_fill_do");
    code.cmp_imm32(RAX, 8);
    code.jcc(CC_NE, "app_widget_fill_done");
    code.load(RDI, -152);
    code.call("rt_app_table_refresh");
    code.jmp("app_widget_fill_done");
    code.label("app_widget_fill_do");
    code.load(RDI, -136);
    code.load(RSI, -16);
    code.load(RDX, -8);
    code.call("rt_app_fill_items");
    code.label("app_widget_fill_done");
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
    code.mov_imm32(RDX, WIDGET_RECORD as i32);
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

/// `rt_app_window_lookup`: `rdi` a window handle, `rax` its record; a handle
/// no window record holds prints `E121` and exits 1.
fn emit_window_lookup(code: &mut Code, ids: &Ids) {
    code.label("rt_app_window_lookup");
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
    code.mov_data_address(R10, ids.windows);
    code.mov_data_address(R11, ids.window_count);
    code.load_ptr(R11, R11);
    code.xor_rr(RCX, RCX);
    code.label("app_window_lookup_loop");
    code.cmp_rr(RCX, R11);
    code.jcc(CC_AE, "app_window_lookup_missing");
    code.mov_rr(RAX, RCX);
    code.shl_imm(RAX, 4);
    code.add_rr(RAX, R10);
    code.load_ptr(RDX, RAX);
    code.load(R9, -16);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_E, "app_window_lookup_found");
    code.inc(RCX);
    code.jmp("app_window_lookup_loop");
    code.label("app_window_lookup_missing");
    code.mov_data_address(RDI, ids.missing);
    code.call("rt_app_fail");
    code.label("app_window_lookup_found");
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
    code.jcc(CC_NE, "app_get_not_checkbox");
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
    code.label("app_get_not_checkbox");
    // A choice or a listbox: the text of the selected item, or empty text.
    code.load(RCX, -32);
    code.cmp_imm32(RCX, 6);
    code.jcc(CC_L, "app_get_text");
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_get_table");
    code.load(RAX, -32);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_E, "app_get_canvas");
    code.cmp_imm32(RAX, 10);
    code.jcc(CC_E, "app_get_image");
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_NE, "app_get_lb_cursel");
    code.mov_imm32(RDX, CB_GETCURSEL);
    code.jmp("app_get_cursel_send");
    code.label("app_get_lb_cursel");
    code.mov_imm32(RDX, LB_GETCURSEL);
    code.label("app_get_cursel_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_get_empty");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -24);
    code.load(RDX, -32);
    code.call("rt_app_read_item");
    code.jmp("app_get_pair");
    code.label("app_get_table");
    code.load(RDI, -8);
    code.call("rt_app_table_get");
    code.jmp("app_get_list_pair");
    code.label("app_get_list_pair");
    code.store(-88, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-96, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -88);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RAX, -96);
    code.leave();
    code.ret();
    // A canvas has no single value; an image reports its path text.
    code.label("app_get_canvas");
    code.mov_data_address(RDI, ids.canvas_get);
    code.call("rt_app_fail");
    code.label("app_get_image");
    code.load(RAX, -16);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.jmp("app_get_pair");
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
    code.jcc(CC_NE, "app_set_not_checkbox");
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
    code.label("app_set_not_checkbox");
    code.load(RCX, -48);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_set_table");
    code.cmp_imm32(RCX, 9);
    code.jcc(CC_E, "app_set_canvas");
    code.cmp_imm32(RCX, 10);
    code.jcc(CC_E, "app_set_image");
    code.jmp("app_set_text");
    code.label("app_set_text");
    // The value as a text descriptor: a string is its own, a number and a
    // bool are written exactly as they are printed.
    code.load(RDI, -24);
    code.load(RSI, -16);
    code.call("rt_app_item_text");
    code.store(-64, RAX);
    // A choice or a listbox selects the item whose text matches.
    code.load(RCX, -48);
    code.cmp_imm32(RCX, 6);
    code.jcc(CC_E, "app_set_select");
    code.cmp_imm32(RCX, 7);
    code.jcc(CC_E, "app_set_select");
    code.load(RDI, -64);
    code.call("rt_app_utf16");
    code.store(-56, RAX);
    code.load(RCX, -40);
    code.load(RDX, -56);
    code.add_imm32(RDX, 8);
    call_import(code, api.set_text);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_select");
    // Empty text clears a listbox's selection; a choice wants a real item.
    code.load(RAX, -64);
    code.load_ptr(RAX, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_set_find");
    code.load(RCX, -48);
    code.cmp_imm32(RCX, 7);
    code.jcc(CC_NE, "app_set_missing_item");
    code.load(RCX, -40);
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.mov_imm32(R8, -1);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_find");
    code.load(RCX, -40);
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_set_find_lb_count");
    code.mov_imm32(RDX, CB_GETCOUNT);
    code.jmp("app_set_count_send");
    code.label("app_set_find_lb_count");
    code.mov_imm32(RDX, LB_GETCOUNT);
    code.label("app_set_count_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-72, RAX);
    code.xor_rr(R10, R10);
    code.store(-80, R10);
    code.label("app_set_find_loop");
    code.load(R10, -80);
    code.load(R11, -72);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_set_missing_item");
    code.load(RDI, -40);
    code.load(RSI, -80);
    code.load(RDX, -48);
    code.call("rt_app_read_item");
    code.mov_rr(RCX, RAX);
    code.load(RAX, -64);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_set_found");
    code.load(R10, -80);
    code.inc(R10);
    code.store(-80, R10);
    code.jmp("app_set_find_loop");
    code.label("app_set_found");
    code.load(RCX, -40);
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_set_found_lb");
    code.mov_imm32(RDX, CB_SETCURSEL);
    code.jmp("app_set_cursel_send");
    code.label("app_set_found_lb");
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.label("app_set_cursel_send");
    code.load(R8, -80);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_missing_item");
    code.mov_data_address(RDI, ids.missing_item);
    code.call("rt_app_fail");
    code.label("app_set_table");
    // A table's `set` takes a whole row number, or -1 to clear the selection.
    code.load(RAX, -24);
    code.cmp_imm32(RAX, TAG_INT as i32);
    code.jcc(CC_E, "app_set_table_int");
    code.mov_data_address(RDI, ids.table_index);
    code.call("rt_app_fail");
    code.label("app_set_table_int");
    code.load(RAX, -16);
    code.store(-64, RAX);
    code.cmp_imm32(RAX, -1);
    code.jcc(CC_NE, "app_set_table_check");
    code.load(RCX, -40);
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.mov_imm32(R8, -1);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_table_check");
    code.load(RAX, -32);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.load(R10, -64);
    code.test_rr(R10, R10);
    code.jcc(CC_L, "app_set_table_range");
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_set_table_range");
    // The display line is the row index plus one when a header line shows.
    code.load(RAX, -32);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.load_ptr(RAX, RAX);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_set_table_plain");
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.label("app_set_table_plain");
    code.load(RCX, -40);
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.load(R8, -64);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_set_table_range");
    code.mov_data_address(RDI, ids.table_range);
    code.call("rt_app_fail");
    // A canvas refuses `set`; an image takes any value as its new path text.
    code.label("app_set_canvas");
    code.mov_data_address(RDI, ids.canvas_set);
    code.call("rt_app_fail");
    code.label("app_set_image");
    code.load(RDI, -24);
    code.load(RSI, -16);
    code.call("rt_app_item_text");
    code.load(RCX, -32);
    code.load_ptr_disp32(RCX, RCX, 56);
    code.store_ptr_disp32(RCX, 8, RAX);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// The list widgets (step 8K-2): `rt_app_wide_to_str` turns a UTF-16 buffer
/// of known length into a text descriptor, `rt_app_item_text` writes any
/// value as the text `set` compares, `rt_app_fill_items` adds a list's
/// elements to a combo box or a list box, `rt_app_read_item` answers one
/// item's text, and `rt_app_items` / `rt_app_set_items` are `App.items` /
/// `App.set_items`.
fn emit_list(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rdi` = UTF-16 pointer, `rsi` = units; `rax` = text descriptor.
    code.label("rt_app_wide_to_str");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 pointer, -16 units, -24 UTF-8 scratch, -32 bytes, -40 descriptor.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.mov_imm32(RDI, 8192);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.load(R8, -8);
    code.load(R9, -16);
    code.load(RAX, -24);
    code.store_rsp(0x20, RAX);
    code.mov_imm32(RAX, 8191);
    code.store_rsp(0x28, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x30, RAX);
    code.store_rsp(0x38, RAX);
    call_import(code, api.from_wide);
    code.store(-32, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_w2s_empty");
    code.mov_rr(RDI, RAX);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-40, RAX);
    code.load(RCX, -32);
    code.store_ptr(RAX, RCX);
    code.lea_disp32(RDI, RAX, 8);
    code.load(RSI, -24);
    code.load(RCX, -32);
    code.rep_movsb();
    code.load(RAX, -40);
    code.jmp("app_w2s_done");
    code.label("app_w2s_empty");
    code.mov_data_address(RAX, ids.empty);
    code.label("app_w2s_done");
    code.leave();
    code.ret();

    // `rdi` = tag, `rsi` = word; `rax` = the value as text.
    code.label("rt_app_item_text");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "app_it_str");
    code.cmp_imm32(RDI, TAG_INT as i32);
    code.jcc(CC_E, "app_it_int");
    code.cmp_imm32(RDI, TAG_FLOAT as i32);
    code.jcc(CC_E, "app_it_float");
    code.cmp_imm32(RDI, TAG_BOOL as i32);
    code.jcc(CC_E, "app_it_bool");
    code.mov_data_address(RAX, ids.empty);
    code.jmp("app_it_done");
    code.label("app_it_str");
    code.mov_rr(RAX, RSI);
    code.jmp("app_it_done");
    code.label("app_it_int");
    code.mov_rr(RAX, RSI);
    code.call("rt_str_int");
    code.jmp("app_it_done");
    code.label("app_it_float");
    code.mov_rr(RAX, RSI);
    code.call("rt_str_float");
    code.jmp("app_it_done");
    code.label("app_it_bool");
    code.mov_rr(RAX, RSI);
    code.call("rt_str_bool");
    code.label("app_it_done");
    code.leave();
    code.ret();

    // `rdi` = control hwnd, `rsi` = list descriptor, `rdx` = kind (6 or 7).
    code.label("rt_app_fill_items");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 hwnd, -16 list, -24 kind, -32 count, -40 index, -48 wide block.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load_ptr_disp32(RAX, RSI, 8);
    code.store(-32, RAX);
    code.xor_rr(R10, R10);
    code.store(-40, R10);
    code.label("app_fill_loop");
    code.load(R10, -40);
    code.load(R11, -32);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_fill_done");
    code.load(R11, -16);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RDI, R11, 0);
    code.load_ptr_disp32(RSI, R11, 8);
    code.call("rt_app_item_text");
    code.mov_rr(RDI, RAX);
    code.call("rt_app_utf16");
    code.store(-48, RAX);
    code.load(RCX, -8);
    code.load(RDX, -24);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_NE, "app_fill_lb");
    code.mov_imm32(RDX, CB_ADDSTRING);
    code.jmp("app_fill_send");
    code.label("app_fill_lb");
    code.mov_imm32(RDX, LB_ADDSTRING);
    code.label("app_fill_send");
    code.xor_rr(R8, R8);
    code.load(R9, -48);
    code.add_imm32(R9, 8);
    call_import(code, api.send_message);
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("app_fill_loop");
    code.label("app_fill_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rdi` = control hwnd, `rsi` = item index, `rdx` = kind; `rax` = text.
    code.label("rt_app_read_item");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 hwnd, -16 index, -24 kind, -32 units, -40 buffer.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.load(RCX, -8);
    code.load(RAX, -24);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_read_lb_len");
    code.mov_imm32(RDX, CB_GETLBTEXTLEN);
    code.jmp("app_read_len_send");
    code.label("app_read_lb_len");
    code.mov_imm32(RDX, LB_GETTEXTLEN);
    code.label("app_read_len_send");
    code.load(R8, -16);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-32, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_read_empty");
    code.load(RDI, -32);
    code.add_imm32(RDI, 1);
    code.shl_imm(RDI, 1);
    code.call("rt_alloc");
    code.store(-40, RAX);
    code.load(RCX, -8);
    code.load(RDX, -24);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_NE, "app_read_lb_text");
    code.mov_imm32(RDX, CB_GETLBTEXT);
    code.jmp("app_read_text_send");
    code.label("app_read_lb_text");
    code.mov_imm32(RDX, LB_GETTEXT);
    code.label("app_read_text_send");
    code.load(R8, -16);
    code.load(R9, -40);
    call_import(code, api.send_message);
    code.load(RDI, -40);
    code.load(RSI, -32);
    code.call("rt_app_wide_to_str");
    code.jmp("app_read_done");
    code.label("app_read_empty");
    code.mov_data_address(RAX, ids.empty);
    code.label("app_read_done");
    code.leave();
    code.ret();

    // `rdi` = widget handle; `rax` = a fresh list of the item texts.
    code.label("rt_app_items");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 record, -24 hwnd, -32 kind, -40 count, -48 list, -56 i.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.store(-16, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-24, RCX);
    code.load_ptr_disp32(RDX, RAX, 16);
    code.store(-32, RDX);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_E, "app_items_kind_ok");
    code.cmp_imm32(RDX, 7);
    code.jcc(CC_E, "app_items_kind_ok");
    code.cmp_imm32(RDX, 8);
    code.jcc(CC_E, "app_items_table_ok");
    code.mov_data_address(RDI, ids.items_kind);
    code.call("rt_app_fail");
    code.label("app_items_kind_ok");
    code.load(RCX, -24);
    code.load(RDX, -32);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_NE, "app_items_lb_count");
    code.mov_imm32(RDX, CB_GETCOUNT);
    code.jmp("app_items_count_send");
    code.label("app_items_lb_count");
    code.mov_imm32(RDX, LB_GETCOUNT);
    code.label("app_items_count_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-40, RAX);
    code.shl_imm(RAX, 4);
    code.add_imm32(RAX, 16);
    code.mov_rr(RDI, RAX);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -40);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.xor_rr(R10, R10);
    code.store(-56, R10);
    code.label("app_items_loop");
    code.load(R10, -56);
    code.load(R11, -40);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_items_done");
    code.load(RDI, -24);
    code.load(RSI, -56);
    code.load(RDX, -32);
    code.call("rt_app_read_item");
    code.load(RCX, -48);
    code.load(R10, -56);
    code.shl_imm(R10, 4);
    code.add_rr(RCX, R10);
    code.add_imm32(RCX, 16);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.store_ptr_disp32(RCX, 0, RDX);
    code.store_ptr_disp32(RCX, 8, RAX);
    code.load(R10, -56);
    code.inc(R10);
    code.store(-56, R10);
    code.jmp("app_items_loop");
    code.label("app_items_done");
    code.load(RAX, -48);
    code.leave();
    code.ret();
    // A table's `items` is its rows list, a list of cell lists.
    code.label("app_items_table_ok");
    code.load(RAX, -16);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.leave();
    code.ret();

    // `rdi` = widget handle, `rsi` = list of items; keeps the selection when
    // the selected text is still an item, clears it otherwise.
    code.label("rt_app_set_items");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 list, -24 record, -32 hwnd, -40 kind, -48 count,
    // -56 saved text, -64 i, -72 current text.
    code.sub_rsp(144);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_app_lookup");
    code.store(-24, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-32, RCX);
    code.load_ptr_disp32(RDX, RAX, 16);
    code.store(-40, RDX);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_E, "app_si_kind_ok");
    code.cmp_imm32(RDX, 7);
    code.jcc(CC_E, "app_si_kind_ok");
    code.cmp_imm32(RDX, 8);
    code.jcc(CC_E, "app_si_table");
    code.mov_data_address(RDI, ids.items_kind);
    code.call("rt_app_fail");
    code.label("app_si_kind_ok");
    code.load(RSI, -16);
    code.load_ptr_disp32(RAX, RSI, 8);
    code.store(-48, RAX);
    code.load(RAX, -40);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_si_not_empty_choice");
    code.load(RAX, -48);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_si_not_empty_choice");
    code.mov_data_address(RDI, ids.choice_empty);
    code.call("rt_app_fail");
    code.label("app_si_not_empty_choice");
    code.xor_rr(R10, R10);
    code.store(-56, R10);
    // The selected item, if there is one.
    code.load(RCX, -32);
    code.load(RAX, -40);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_si_lb_cur");
    code.mov_imm32(RDX, CB_GETCURSEL);
    code.jmp("app_si_cur_send");
    code.label("app_si_lb_cur");
    code.mov_imm32(RDX, LB_GETCURSEL);
    code.label("app_si_cur_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_si_no_saved");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -32);
    code.load(RDX, -40);
    code.call("rt_app_read_item");
    code.store(-56, RAX);
    code.label("app_si_no_saved");
    // Reset the control and add the new items.
    code.load(RCX, -32);
    code.load(RAX, -40);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_si_lb_reset");
    code.mov_imm32(RDX, CB_RESETCONTENT);
    code.jmp("app_si_reset_send");
    code.label("app_si_lb_reset");
    code.mov_imm32(RDX, LB_RESETCONTENT);
    code.label("app_si_reset_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.load(RDI, -32);
    code.load(RSI, -16);
    code.load(RDX, -40);
    code.call("rt_app_fill_items");
    // Restore the saved item when the new list still holds it.
    code.load(RAX, -56);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_si_clear");
    code.load_ptr(RAX, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_si_clear");
    code.xor_rr(R10, R10);
    code.store(-64, R10);
    code.label("app_si_find_loop");
    code.load(R10, -64);
    code.load(R11, -48);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_si_clear");
    code.load(RDI, -32);
    code.load(RSI, -64);
    code.load(RDX, -40);
    code.call("rt_app_read_item");
    code.store(-72, RAX);
    code.load(RAX, -56);
    code.load(RCX, -72);
    code.call("rt_cmp_str");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_si_found");
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.jmp("app_si_find_loop");
    code.label("app_si_found");
    code.load(RCX, -32);
    code.load(RAX, -40);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_si_found_lb");
    code.mov_imm32(RDX, CB_SETCURSEL);
    code.jmp("app_si_set_send");
    code.label("app_si_found_lb");
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.label("app_si_set_send");
    code.load(R8, -64);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_si_clear");
    code.load(RCX, -32);
    code.load(RAX, -40);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_si_clear_lb");
    code.mov_imm32(RDX, CB_SETCURSEL);
    code.jmp("app_si_clear_send");
    code.label("app_si_clear_lb");
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.label("app_si_clear_send");
    code.mov_imm32(R8, -1);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    // A table's `set_items` replaces its rows (flat text makes one-cell rows)
    // and redraws the list box; the display refresh keeps or clears the
    // selection by whether that line still exists.
    code.label("app_si_table");
    code.load(RDI, -16);
    code.call("rt_app_table_rows");
    code.load(RCX, -24);
    code.load_ptr_disp32(RCX, RCX, 56);
    code.store_ptr_disp32(RCX, 8, RAX);
    code.load(RDI, -8);
    code.call("rt_app_table_refresh");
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

/// `rt_app_run`: show every open window, then run the system's message loop
/// until *this* window closes (a closed window returns at once, as in the
/// interpreter). `GetMessageW` answers one for a message, zero for
/// `WM_QUIT` and minus one for an error, and both of the last two end the
/// loop. The window is the active one while the loop runs: only its buttons'
/// callbacks run, and its `WM_DESTROY` posts the quit.
fn emit_run(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_run");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(128);
    // -8 window handle, -16 record, -24 hwnd, -32 show index, -40 record
    // address, -48 the key's virtual code, -56 the message's hwnd, -64 the
    // active hwnd, -72 whether the target is a text box, -80 scan index.
    code.store(-8, RDI);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_run_done");
    code.store(-24, RAX);
    // The active window.
    code.mov_data_address(RCX, ids.active);
    code.store_ptr(RCX, RAX);
    // Show every open window, as the interpreter's GUI shows them all when
    // the session starts.
    code.xor_rr(R10, R10);
    code.store(-32, R10);
    code.label("app_run_show_loop");
    code.load(R10, -32);
    code.mov_data_address(RCX, ids.window_count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_run_show_done");
    code.shl_imm(R10, 4);
    code.mov_data_address(RCX, ids.windows);
    code.add_rr(R10, RCX);
    code.load_ptr_disp32(RCX, R10, 8);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_run_show_next");
    code.mov_imm32(RDX, SW_SHOW);
    call_import(code, api.show);
    code.label("app_run_show_next");
    code.load(R10, -32);
    code.inc(R10);
    code.store(-32, R10);
    code.jmp("app_run_show_loop");
    code.label("app_run_show_done");
    code.label("app_run_loop");
    code.mov_data_address(RCX, ids.message);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.get_message);
    code.cmp_imm32(RAX, 0);
    code.jcc(CC_LE, "app_run_end");
    // A key press with an `App.on_key` binding for the active window calls
    // its callback and is consumed; every other message goes through
    // Translate/Dispatch as usual.
    code.mov_data_address(RCX, ids.message);
    code.load_ptr_disp32(RAX, RCX, 8);
    code.and_imm32(RAX, 0xFFFF);
    code.cmp_imm32(RAX, WM_KEYDOWN);
    code.jcc(CC_E, "app_run_key");
    code.label("app_run_dispatch");
    code.mov_data_address(RCX, ids.message);
    call_import(code, api.translate);
    code.mov_data_address(RCX, ids.message);
    call_import(code, api.dispatch);
    code.jmp("app_run_loop");
    code.label("app_run_key");
    code.mov_data_address(RCX, ids.message);
    code.load_ptr_disp32(RAX, RCX, 16);
    code.store(-48, RAX);
    code.load_ptr_disp32(RAX, RCX, 0);
    code.store(-56, RAX);
    code.mov_data_address(RCX, ids.active);
    code.load_ptr(RAX, RCX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_run_dispatch");
    code.store(-64, RAX);
    // While a text box (kind 3 or 4) has the key, only Enter, Escape, Tab and
    // the arrow keys reach `on_key`; typing a letter stays typing.
    code.xor_rr(R10, R10);
    code.store(-72, R10);
    code.store(-80, R10);
    code.label("app_run_key_edit_loop");
    code.load(R10, -80);
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_run_key_edit_done");
    code.mov_rr(RAX, R10);
    code.mov_imm32(RDX, WIDGET_RECORD as i32);
    code.imul_rr(RAX, RDX);
    code.mov_data_address(RCX, ids.records);
    code.add_rr(RAX, RCX);
    code.load_ptr_disp32(RDX, RAX, 8);
    code.load(R9, -56);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_run_key_edit_next");
    code.load_ptr_disp32(RDX, RAX, 16);
    code.cmp_imm32(RDX, 3);
    code.jcc(CC_E, "app_run_key_is_edit");
    code.cmp_imm32(RDX, 4);
    code.jcc(CC_E, "app_run_key_is_edit");
    code.jmp("app_run_key_edit_done");
    code.label("app_run_key_is_edit");
    code.mov_imm32(R10, 1);
    code.store(-72, R10);
    code.jmp("app_run_key_edit_done");
    code.label("app_run_key_edit_next");
    code.load(R10, -80);
    code.inc(R10);
    code.store(-80, R10);
    code.jmp("app_run_key_edit_loop");
    code.label("app_run_key_edit_done");
    code.load(RAX, -72);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_run_key_find");
    code.load(RAX, -48);
    code.cmp_imm32(RAX, 0x0D);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x1B);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x09);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x25);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x26);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x27);
    code.jcc(CC_E, "app_run_key_find");
    code.cmp_imm32(RAX, 0x28);
    code.jcc(CC_E, "app_run_key_find");
    code.jmp("app_run_dispatch");
    code.label("app_run_key_find");
    code.xor_rr(R10, R10);
    code.store(-80, R10);
    code.label("app_run_key_loop");
    code.load(R10, -80);
    code.mov_data_address(RCX, ids.key_count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_run_dispatch");
    code.mov_rr(RAX, R10);
    code.mov_imm32(RDX, KEY_RECORD as i32);
    code.imul_rr(RAX, RDX);
    code.mov_data_address(RCX, ids.keys);
    code.add_rr(RAX, RCX);
    code.load_ptr_disp32(RDX, RAX, 0);
    code.load(R9, -64);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_run_key_next");
    code.load_ptr_disp32(RDX, RAX, 8);
    code.load(R9, -48);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_run_key_next");
    code.load_ptr_disp32(RDI, RAX, 16);
    code.call("native_app_click");
    code.cmp_imm32(RDX, TAG_RAISED as i32);
    code.jcc(CC_NE, "app_run_key_consumed");
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.label("app_run_key_consumed");
    code.jmp("app_run_loop");
    code.label("app_run_key_next");
    code.load(R10, -80);
    code.inc(R10);
    code.store(-80, R10);
    code.jmp("app_run_key_loop");
    code.label("app_run_end");
    code.mov_data_address(RCX, ids.active);
    code.xor_rr(RDX, RDX);
    code.store_ptr(RCX, RDX);
    code.label("app_run_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_close`: the system's `WM_CLOSE` on that window, which destroys
/// it; if it is the window `run` is driving, the loop ends and `run`
/// returns. A closed window is left as it is.
fn emit_close(code: &mut Code, api: &AppApi, _ids: &Ids) {
    code.label("rt_app_close");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_close_done");
    code.mov_imm32(RDX, WM_CLOSE);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.post_message);
    code.label("app_close_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

/// `rt_app_wndproc`: the window procedure Windows calls. A `WM_COMMAND`
/// names a control in the low word of `wParam`, and `native_app_click`
/// (emitted by `crate::backend::app`) calls that control's compiled
/// callback, but only for the active window (the one `App.run` drives). A
/// callback that raised leaves its error pending and ends the loop, so
/// `run` returns and the generated `CheckError` reports it; any other
/// message goes to `DefWindowProcW`, which is what closes a window. A
/// `WM_DESTROY` marks that window closed in its record and posts the quit
/// only when it was the active window; closing another open window leaves
/// the loop running.
fn emit_wndproc(code: &mut Code, api: &AppApi, ids: &Ids) {
    code.label("rt_app_wndproc");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the message, -16 `wParam`, -24 the window, -32 `lParam`,
    // -40 the window scan's index.
    code.sub_rsp(112);
    code.store(-8, RDX);
    code.store(-16, R8);
    code.store(-24, RCX);
    code.store(-32, R9);
    code.cmp_imm32(RDX, WM_PAINT);
    code.jcc(CC_E, "app_wndproc_paint");
    code.cmp_imm32(RDX, WM_COMMAND);
    code.jcc(CC_E, "app_wndproc_command");
    code.cmp_imm32(RDX, WM_TIMER);
    code.jcc(CC_E, "app_wndproc_timer");
    code.cmp_imm32(RDX, WM_DESTROY);
    code.jcc(CC_E, "app_wndproc_destroy");
    code.cmp_imm32(RDX, WM_CTLCOLORSTATIC);
    code.jcc(CC_E, "app_wndproc_color");
    code.cmp_imm32(RDX, WM_CTLCOLOREDIT);
    code.jcc(CC_E, "app_wndproc_color");
    code.cmp_imm32(RDX, WM_CTLCOLORBTN);
    code.jcc(CC_E, "app_wndproc_color");
    code.cmp_imm32(RDX, WM_CTLCOLORLISTBOX);
    code.jcc(CC_E, "app_wndproc_color");
    code.label("app_wndproc_default");
    code.load(RCX, -24);
    code.load(RDX, -8);
    code.load(R8, -16);
    code.load(R9, -32);
    call_import(code, api.def_window);
    code.leave();
    code.ret();
    code.label("app_wndproc_destroy");
    // The window is gone: its record keeps its id with hwnd 0 (closed), so a
    // later `title`/`run`/`close` on its handle is a no-op, as in the
    // interpreter. Closing a window that is not the active one leaves the
    // loop running; closing the active one posts `WM_QUIT`.
    code.mov_imm32_zero(R10, 0);
    code.store(-40, R10);
    code.label("app_destroy_loop");
    code.load(R10, -40);
    code.mov_data_address(RCX, ids.window_count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_destroy_after");
    code.shl_imm(R10, 4);
    code.mov_data_address(RCX, ids.windows);
    code.add_rr(R10, RCX);
    code.load_ptr_disp32(RDX, R10, 8);
    code.load(R9, -24);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_destroy_next");
    code.xor_rr(RDX, RDX);
    code.store_ptr_disp32(R10, 8, RDX);
    code.label("app_destroy_next");
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("app_destroy_loop");
    code.label("app_destroy_after");
    code.mov_data_address(RCX, ids.active);
    code.load_ptr(RDX, RCX);
    code.load(R9, -24);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_wndproc_zero");
    code.xor_rr(RDX, RDX);
    code.store_ptr(RCX, RDX);
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.jmp("app_wndproc_zero");
    code.label("app_wndproc_command");
    // Only `BN_CLICKED` (the notification code, the high word of `wParam`,
    // is zero) is a click, and only the active window's clicks run a
    // callback (the interpreter ignores the other windows' callbacks).
    code.load(RAX, -16);
    code.shr_imm(RAX, 16);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_wndproc_default");
    code.mov_data_address(RCX, ids.active);
    code.load_ptr(RDX, RCX);
    code.load(R9, -24);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_wndproc_zero");
    code.load(RDI, -16);
    code.and_imm32(RDI, 0xFFFF);
    code.call("native_app_click");
    code.cmp_imm32(RDX, TAG_RAISED as i32);
    code.jcc(CC_NE, "app_wndproc_clicked");
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.label("app_wndproc_clicked");
    code.jmp("app_wndproc_zero");
    // `WM_TIMER`: only the active window's timers run their callbacks.
    code.label("app_wndproc_timer");
    code.mov_data_address(RCX, ids.active);
    code.load_ptr(RDX, RCX);
    code.load(R9, -24);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_NE, "app_wndproc_default");
    code.mov_imm32_zero(R10, 0);
    code.store(-40, R10);
    code.label("app_timer_loop");
    code.load(R10, -40);
    code.mov_data_address(RCX, ids.timer_count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_wndproc_default");
    code.mov_rr(RAX, R10);
    code.shl_imm(RAX, 5);
    code.mov_data_address(RCX, ids.timers);
    code.add_rr(RAX, RCX);
    code.load_ptr_disp32(RDX, RAX, 8);
    code.load(R9, -16);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_E, "app_timer_found");
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("app_timer_loop");
    code.label("app_timer_found");
    code.load_ptr_disp32(RDI, RAX, 24);
    code.call("native_app_click");
    code.cmp_imm32(RDX, TAG_RAISED as i32);
    code.jcc(CC_NE, "app_wndproc_zero");
    code.mov_imm32_zero(RCX, 0);
    call_import(code, api.post_quit);
    code.jmp("app_wndproc_zero");
    code.label("app_wndproc_paint");
    // A canvas or an image child window paints itself here; every other
    // window goes to the default procedure.
    code.load(RDI, -24);
    code.call("rt_app_paint");
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_wndproc_default");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_wndproc_zero");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    // `WM_CTLCOLOR*`: a control with a `App.color` colour gets its text and
    // background colours here; the answer is the background brush.
    code.label("app_wndproc_color");
    code.mov_imm32_zero(R10, 0);
    code.store(-40, R10);
    code.label("app_wndproc_color_loop");
    code.load(R10, -40);
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(R11, RCX);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_wndproc_default");
    code.mov_rr(RAX, R10);
    code.mov_imm32(RDX, WIDGET_RECORD as i32);
    code.imul_rr(RAX, RDX);
    code.mov_data_address(RCX, ids.records);
    code.add_rr(RAX, RCX);
    code.load_ptr_disp32(RDX, RAX, 8);
    code.load(R9, -32);
    code.cmp_rr(RDX, R9);
    code.jcc(CC_E, "app_wndproc_color_found");
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("app_wndproc_color_loop");
    code.label("app_wndproc_color_found");
    code.store(-48, RAX);
    // Neither colour set: the default procedure.
    code.load_ptr_disp32(RDX, RAX, STYLE_FG);
    code.cmp_imm32(RDX, STYLE_UNSET);
    code.jcc(CC_NE, "app_wndproc_color_fg");
    code.load_ptr_disp32(RDX, RAX, STYLE_BG);
    code.cmp_imm32(RDX, STYLE_UNSET);
    code.jcc(CC_E, "app_wndproc_default");
    code.jmp("app_wndproc_color_bg");
    code.label("app_wndproc_color_fg");
    code.load(RCX, -16);
    call_import(code, api.set_text_color);
    code.label("app_wndproc_color_bg");
    code.load(RAX, -48);
    code.load_ptr_disp32(RDX, RAX, STYLE_BG);
    code.cmp_imm32(RDX, STYLE_UNSET);
    code.jcc(CC_E, "app_wndproc_color_white");
    code.load(RCX, -16);
    call_import(code, api.set_bk_color);
    code.load(RAX, -48);
    code.load_ptr_disp32(RAX, RAX, STYLE_BRUSH);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_wndproc_color_return");
    code.label("app_wndproc_color_white");
    code.mov_imm32(RCX, WHITE_BRUSH);
    call_import(code, api.get_stock_object);
    code.label("app_wndproc_color_return");
    code.leave();
    code.ret();
}

/// `rt_app_message`, `rt_app_ask` and `rt_app_pick_file`: the system's own
/// dialogs (step 8K-1), the ones the interpreter's `rfd` shows too.
fn emit_dialog(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rt_app_message`: `MessageBoxW(0, text, "Akkhara App", MB_OK)`.
    code.label("rt_app_message");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.call("rt_app_utf16");
    code.add_imm32(RAX, 8);
    code.mov_rr(RDX, RAX);
    code.xor_rr(RCX, RCX);
    code.mov_data_address(R8, ids.default_title);
    code.mov_imm32_zero(R9, MB_OK as u32);
    call_import(code, api.message_box);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rt_app_ask`: `MessageBoxW(0, text, "Akkhara App", MB_YESNO)`, True
    // only for IDYES.
    code.label("rt_app_ask");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(48);
    code.call("rt_app_utf16");
    code.add_imm32(RAX, 8);
    code.mov_rr(RDX, RAX);
    code.xor_rr(RCX, RCX);
    code.mov_data_address(R8, ids.default_title);
    code.mov_imm32_zero(R9, MB_YESNO as u32);
    call_import(code, api.message_box);
    code.cmp_imm32(RAX, IDYES);
    code.setcc(CC_E);
    code.leave();
    code.ret();

    // `rt_app_pick_file`: `GetOpenFileNameW` with an `OPENFILENAMEW` whose
    // path buffer is 520 UTF-16 units; cancel or an empty answer gives `""`.
    code.label("rt_app_pick_file");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 the path buffer, -16 the UTF-16 unit count, -24 the UTF-8 scratch
    // block, -32 the UTF-8 byte count, -40 the string descriptor.
    code.sub_rsp(128);
    code.mov_imm32(RDI, OPEN_FILE_BUFFER as i32);
    code.call("rt_alloc");
    code.store(-8, RAX);
    code.xor_rr(RCX, RCX);
    code.store_ptr(RAX, RCX);
    code.mov_data_address(R10, ids.open_file);
    code.mov_imm32(RCX, OPEN_FILE_STRUCT as i32);
    code.store_ptr(R10, RCX);
    code.load(RCX, -8);
    code.store_ptr_disp32(R10, 48, RCX);
    code.mov_imm32(RCX, 520);
    code.store_ptr_disp32(R10, 56, RCX);
    code.mov_data_address(RCX, ids.default_title);
    code.store_ptr_disp32(R10, 88, RCX);
    code.mov_imm32(RCX, OPEN_FILE_FLAGS);
    code.store_ptr_disp32(R10, 96, RCX);
    code.mov_rr(RCX, R10);
    call_import(code, api.open_file);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_pick_cancel");
    code.load(RCX, -8);
    call_import(code, api.lstrlen);
    code.store(-16, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_pick_cancel");
    code.mov_imm32(RDI, 8192);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, CP_UTF8);
    code.xor_rr(RDX, RDX);
    code.load(R8, -8);
    code.load(R9, -16);
    code.load(RAX, -24);
    code.store_rsp(0x20, RAX);
    code.mov_imm32(RAX, 8191);
    code.store_rsp(0x28, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x30, RAX);
    code.store_rsp(0x38, RAX);
    call_import(code, api.from_wide);
    code.store(-32, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_pick_cancel");
    code.mov_rr(RDI, RAX);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-40, RAX);
    code.load(RCX, -32);
    code.store_ptr(RAX, RCX);
    code.lea_disp32(RDI, RAX, 8);
    code.load(RSI, -24);
    code.load(RCX, -32);
    code.rep_movsb();
    code.load(RAX, -40);
    code.jmp("app_pick_done");
    code.label("app_pick_cancel");
    code.mov_data_address(RAX, ids.empty);
    code.label("app_pick_done");
    code.leave();
    code.ret();
}

/// `rt_app_fail`: write the line and exit 1, like the interpreter's GUI
/// reporting that it cannot open the window.
/// The table widget (step 8K-3): a table is a `ListBox` whose lines are the
/// header and the rows, the cells joined by `" | "`, while the data lives in
/// a `{ headers, rows }` block the widget record points at. `rt_app_table`
/// makes the control, `rt_app_table_rows` normalizes a list of text (or a
/// list of lists) into rows of text cells, `rt_app_table_refresh` redraws the
/// lines, `rt_app_table_get` answers the selected row as a list of text,
/// `rt_app_cell` reads one cell and `rt_app_set_cell` writes one.
fn emit_table_widgets(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rdi` = window handle, `rsi` = headers list, `rdx` = rows list,
    // `rcx`/`r8`/`r9`/`r10` = x/y/w/h bits; `rax` = the table's handle.
    code.label("rt_app_table");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 window, -16 headers, -24 rows, -32 x, -40 y, -48 w, -56 h,
    // -64 normalized rows, -72 block.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    code.store(-56, R10);
    code.load(RDI, -24);
    code.call("rt_app_table_rows");
    code.store(-64, RAX);
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.store(-72, RAX);
    code.load(RCX, -16);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -64);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, 8);
    code.load(RDX, -72);
    code.load(RCX, -32);
    code.load(R8, -40);
    code.load(R9, -48);
    code.load(R10, -56);
    code.xor_rr(R11, R11);
    code.call("rt_app_widget");
    code.leave();
    code.ret();

    // `rdi` = a list given as a table's rows; `rax` = a fresh list of rows,
    // each a fresh list of text cells. A list element that is not a list
    // becomes a one-cell row, the interpreter's flat-list rule; every cell
    // is converted to text the way `set` writes a value.
    code.label("rt_app_table_rows");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 input, -16 n, -24 rows out, -32 i, -40 row in, -48 cell count,
    // -56 row out, -64 j, -72 pair, -80 text.
    code.sub_rsp(176);
    code.store(-8, RDI);
    code.load_ptr_disp32(RAX, RDI, 8);
    code.store(-16, RAX);
    code.shl_imm(RAX, 4);
    code.add_imm32(RAX, 16);
    code.mov_rr(RDI, RAX);
    code.call("rt_alloc");
    code.store(-24, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.xor_rr(R10, R10);
    code.store(-32, R10);
    code.label("app_rows_loop");
    code.load(R10, -32);
    code.load(R11, -16);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_rows_done");
    code.load(R11, -8);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.store(-72, R11);
    code.load_ptr_disp32(RAX, R11, 0);
    code.load_ptr_disp32(RCX, R11, 8);
    code.cmp_imm32(RAX, TAG_LIST as i32);
    code.jcc(CC_E, "app_rows_have_row");
    // A single value: wrap it as a one-cell row of text.
    code.mov_rr(RDI, RAX);
    code.mov_rr(RSI, RCX);
    code.call("rt_app_item_text");
    code.store(-80, RAX);
    code.mov_imm32(RDI, 32);
    code.call("rt_alloc");
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.mov_imm32(RCX, 1);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.mov_imm32(RCX, TAG_STR as i32);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -80);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.mov_rr(RCX, RAX);
    code.label("app_rows_have_row");
    code.store(-40, RCX);
    code.load_ptr_disp32(RAX, RCX, 8);
    code.store(-48, RAX);
    // The row's own fresh list, every cell stored as text.
    code.shl_imm(RAX, 4);
    code.add_imm32(RAX, 16);
    code.mov_rr(RDI, RAX);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -48);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.xor_rr(R10, R10);
    code.store(-64, R10);
    code.label("app_rows_cells");
    code.load(R10, -64);
    code.load(R11, -48);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_rows_row_done");
    code.load(R11, -40);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RDI, R11, 0);
    code.load_ptr_disp32(RSI, R11, 8);
    code.call("rt_app_item_text");
    code.load(RCX, -56);
    code.load(R10, -64);
    code.shl_imm(R10, 4);
    code.add_rr(RCX, R10);
    code.add_imm32(RCX, 16);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.store_ptr_disp32(RCX, 0, RDX);
    code.store_ptr_disp32(RCX, 8, RAX);
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.jmp("app_rows_cells");
    code.label("app_rows_row_done");
    code.load(RCX, -24);
    code.load(R10, -32);
    code.shl_imm(R10, 4);
    code.add_rr(RCX, R10);
    code.add_imm32(RCX, 16);
    code.mov_imm32(RDX, TAG_LIST as i32);
    code.store_ptr_disp32(RCX, 0, RDX);
    code.load(R11, -56);
    code.store_ptr_disp32(RCX, 8, R11);
    code.load(R10, -32);
    code.inc(R10);
    code.store(-32, R10);
    code.jmp("app_rows_loop");
    code.label("app_rows_done");
    code.load(RAX, -24);
    code.leave();
    code.ret();

    // `rdi` = list box hwnd, `rsi` = one line's text; adds it as an item.
    code.label("rt_app_line_add");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 hwnd, -16 wide block.
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.mov_rr(RDI, RSI);
    code.call("rt_app_utf16");
    code.store(-16, RAX);
    code.load(RCX, -8);
    code.mov_imm32(RDX, LB_ADDSTRING);
    code.xor_rr(R8, R8);
    code.load(R9, -16);
    code.add_imm32(R9, 8);
    call_import(code, api.send_message);
    code.leave();
    code.ret();

    // `rdi` = table widget handle: redraws the list box from the stored rows,
    // keeping the selected line when it still exists and clearing it otherwise.
    code.label("rt_app_table_refresh");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 record, -24 hwnd, -32 block, -40 cursel, -48 headers,
    // -56 rows, -64 row count, -72 i, -80 row.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.store(-16, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-24, RCX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_refresh_kind_ok");
    code.mov_data_address(RDI, ids.table_kind);
    code.call("rt_app_fail");
    code.label("app_refresh_kind_ok");
    code.load(RAX, -16);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.store(-32, RAX);
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_GETCURSEL);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-40, RAX);
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_RESETCONTENT);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    // The header line, when there is one.
    code.load(RAX, -32);
    code.load_ptr(RAX, RAX);
    code.store(-48, RAX);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_refresh_rows");
    code.load(RAX, -48);
    code.mov_data_address(RDX, ids.table_sep);
    code.call("rt_join_seq");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -24);
    code.call("rt_app_line_add");
    code.label("app_refresh_rows");
    code.load(RAX, -32);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-56, RAX);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-64, RAX);
    code.xor_rr(R10, R10);
    code.store(-72, R10);
    code.label("app_refresh_loop");
    code.load(R10, -72);
    code.load(R11, -64);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_refresh_lines_done");
    code.load(R11, -56);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RAX, R11, 8);
    code.mov_data_address(RDX, ids.table_sep);
    code.call("rt_join_seq");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -24);
    code.call("rt_app_line_add");
    code.load(R10, -72);
    code.inc(R10);
    code.store(-72, R10);
    code.jmp("app_refresh_loop");
    code.label("app_refresh_lines_done");
    code.load(RAX, -40);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_refresh_done");
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_GETCOUNT);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.load(R10, -40);
    code.cmp_rr(R10, RAX);
    code.jcc(CC_L, "app_refresh_kept");
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.mov_imm32(R8, -1);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.jmp("app_refresh_done");
    code.label("app_refresh_kept");
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_SETCURSEL);
    code.load(R8, -40);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.label("app_refresh_done");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rdi` = table handle; `rax` = the selected row as a list of text, or an
    // empty list when nothing (or only the header) is selected.
    code.label("rt_app_table_get");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 record, -24 hwnd, -32 block, -40 cursel, -48 headers,
    // -56 rows, -64 row index.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.store(-16, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-24, RCX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_tget_kind_ok");
    code.mov_data_address(RDI, ids.table_kind);
    code.call("rt_app_fail");
    code.label("app_tget_kind_ok");
    code.load(RAX, -16);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.store(-32, RAX);
    code.load(RCX, -24);
    code.mov_imm32(RDX, LB_GETCURSEL);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.store(-40, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_tget_empty");
    code.load(RAX, -32);
    code.load_ptr(RAX, RAX);
    code.store(-48, RAX);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_tget_no_header");
    code.load(RAX, -40);
    code.add_imm32(RAX, -1);
    code.jmp("app_tget_index");
    code.label("app_tget_no_header");
    code.load(RAX, -40);
    code.label("app_tget_index");
    code.store(-64, RAX);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_tget_empty");
    code.load(RAX, -32);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-56, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.load(R10, -64);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_tget_empty");
    code.load(R11, -56);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RAX, R11, 8);
    code.leave();
    code.ret();
    code.label("app_tget_empty");
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.mov_imm32(RCX, TAG_LIST as i32);
    code.store_ptr(RAX, RCX);
    code.xor_rr(RCX, RCX);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.leave();
    code.ret();

    // `rdi` = table handle, `rsi`/`rdx` = row/column bits; `rax` = cell text.
    code.label("rt_app_cell");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 row bits, -24 col bits, -32 record, -40 block, -48 rows,
    // -56 row index, -64 column index, -72 row.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_cell_kind_ok");
    code.mov_data_address(RDI, ids.table_kind);
    code.call("rt_app_fail");
    code.label("app_cell_kind_ok");
    code.load(RAX, -32);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.store(-40, RAX);
    code.load(RAX, -16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.store(-56, RAX);
    code.load(RAX, -24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.store(-64, RAX);
    code.load(RAX, -40);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-48, RAX);
    code.load(R10, -56);
    code.test_rr(R10, R10);
    code.jcc(CC_L, "app_cell_fail");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_cell_fail");
    code.load(R11, -48);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RAX, R11, 8);
    code.store(-72, RAX);
    code.load(R10, -64);
    code.test_rr(R10, R10);
    code.jcc(CC_L, "app_cell_fail");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_cell_fail");
    code.add_imm32(RAX, 16);
    code.shl_imm(R10, 4);
    code.add_rr(RAX, R10);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.leave();
    code.ret();
    code.label("app_cell_fail");
    code.mov_data_address(RDI, ids.table_cell);
    code.call("rt_app_fail");

    // `rdi` = table handle, `rsi`/`rdx` = row/column bits, `rcx`/`r8` = the
    // value's tag/word: writes the cell as text and redraws the lines.
    code.label("rt_app_set_cell");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 row bits, -24 col bits, -32 tag, -40 word, -48 record,
    // -56 block, -64 rows, -72 row index, -80 column index, -88 row,
    // -96 cell pair.
    code.sub_rsp(144);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.call("rt_app_lookup");
    code.store(-48, RAX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 8);
    code.jcc(CC_E, "app_scell_kind_ok");
    code.mov_data_address(RDI, ids.table_kind);
    code.call("rt_app_fail");
    code.label("app_scell_kind_ok");
    code.load(RAX, -48);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.store(-56, RAX);
    code.load(RAX, -16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.store(-72, RAX);
    code.load(RAX, -24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.store(-80, RAX);
    code.load(RAX, -56);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-64, RAX);
    code.load(R10, -72);
    code.test_rr(R10, R10);
    code.jcc(CC_L, "app_scell_fail");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_scell_fail");
    code.load(R11, -64);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 4);
    code.add_rr(R11, R10);
    code.load_ptr_disp32(RAX, R11, 8);
    code.store(-88, RAX);
    code.load(R10, -80);
    code.test_rr(R10, R10);
    code.jcc(CC_L, "app_scell_fail");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.cmp_rr(R10, RCX);
    code.jcc(CC_GE, "app_scell_fail");
    code.add_imm32(RAX, 16);
    code.shl_imm(R10, 4);
    code.add_rr(RAX, R10);
    code.store(-96, RAX);
    code.load(RDI, -32);
    code.load(RSI, -40);
    code.call("rt_app_item_text");
    code.load(RCX, -96);
    code.mov_imm32(RDX, TAG_STR as i32);
    code.store_ptr_disp32(RCX, 0, RDX);
    code.store_ptr_disp32(RCX, 8, RAX);
    code.load(RDI, -8);
    code.call("rt_app_table_refresh");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_scell_fail");
    code.mov_data_address(RDI, ids.table_cell);
    code.call("rt_app_fail");
}

/// The image and canvas widgets (step 8K-4): `rt_app_color` reads a colour
/// name or `#RGB`/`#RRGGBB` hex into a `COLORREF` (or -1), `rt_app_shape_slot`
/// reserves one shape in a canvas's block, `rt_app_rect`/`circle`/`line`/`text`
/// store a shape and `rt_app_clear` forgets them all; `rt_app_canvas` and
/// `rt_app_image` make the child windows, and `rt_app_paint` draws a canvas
/// with GDI and an image with GDI+ when `WM_PAINT` arrives.
fn emit_graphics(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rdi` = colour text; `rax` = COLORREF, or -1 when it is not a colour.
    code.label("rt_app_color");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 text, -16 length, -24 start, -32 end, -40 index, -48 value,
    // -56 copy, -64 copy length.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.load_ptr(RAX, RDI);
    code.store(-16, RAX);
    code.xor_rr(R10, R10);
    code.store(-24, R10);
    code.label("app_color_lead");
    code.load(R10, -24);
    code.load(R11, -16);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_color_fail");
    code.load(RAX, -8);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_color_lead_done");
    code.load(R10, -24);
    code.inc(R10);
    code.store(-24, R10);
    code.jmp("app_color_lead");
    code.label("app_color_lead_done");
    code.load(R11, -16);
    code.store(-32, R11);
    code.label("app_color_trail");
    code.load(R10, -32);
    code.load(R11, -24);
    code.cmp_rr(R10, R11);
    code.jcc(CC_LE, "app_color_trim_done");
    code.load(RAX, -8);
    code.add_imm32(RAX, 8);
    code.mov_rr(R11, R10);
    code.add_imm32(R11, -1);
    code.load_byte_index(RCX, RAX, R11);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_color_trim_done");
    code.load(R10, -32);
    code.add_imm32(R10, -1);
    code.store(-32, R10);
    code.jmp("app_color_trail");
    code.label("app_color_trim_done");
    code.load(R10, -24);
    code.load(R11, -32);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_color_fail");
    code.load(RAX, -8);
    code.add_imm32(RAX, 8);
    code.load(R10, -24);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, '#' as i32);
    code.jcc(CC_E, "app_color_hex");
    // Lowercased copy with spaces dropped.
    code.load(RDI, -16);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.xor_rr(R10, R10);
    code.store(-64, R10);
    code.load(R10, -24);
    code.store(-40, R10);
    code.label("app_color_copy");
    code.load(R10, -40);
    code.load(R11, -32);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_color_copy_done");
    code.load(RAX, -8);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_E, "app_color_copy_next");
    code.cmp_imm32(RCX, 0x41);
    code.jcc(CC_L, "app_color_copy_put");
    code.cmp_imm32(RCX, 0x5A);
    code.jcc(CC_A, "app_color_copy_put");
    code.add_imm32(RCX, 32);
    code.label("app_color_copy_put");
    code.load(RAX, -56);
    code.add_imm32(RAX, 8);
    code.load(R11, -64);
    code.store_byte_index(RAX, R11, RCX);
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.label("app_color_copy_next");
    code.load(R10, -40);
    code.inc(R10);
    code.store(-40, R10);
    code.jmp("app_color_copy");
    code.label("app_color_copy_done");
    code.load(RAX, -56);
    code.load(R11, -64);
    code.store_ptr(RAX, R11);
    for (index, (_, _rgb)) in COLORS.iter().enumerate() {
        code.load(RAX, -56);
        code.mov_data_address(RCX, ids.colors[index]);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &format!("app_color_hit_{index}"));
    }
    code.jmp("app_color_fail");
    code.label("app_color_hex");
    code.load(RAX, -32);
    code.load(RCX, -24);
    code.sub_rr(RAX, RCX);
    code.add_imm32(RAX, -1);
    code.store(-40, RAX);
    code.cmp_imm32(RAX, 3);
    code.jcc(CC_E, "app_color_hex_start");
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_NE, "app_color_fail");
    code.label("app_color_hex_start");
    code.xor_rr(R10, R10);
    code.store(-48, R10);
    code.load(R10, -24);
    code.inc(R10);
    code.store(-64, R10);
    code.label("app_color_hex_loop");
    code.load(R10, -64);
    code.load(R11, -32);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_color_hex_done");
    code.load(RAX, -8);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 48);
    code.jcc(CC_L, "app_color_fail");
    code.cmp_imm32(RCX, 57);
    code.jcc(CC_A, "app_color_hex_alpha");
    code.add_imm32(RCX, -48);
    code.jmp("app_color_hex_got");
    code.label("app_color_hex_alpha");
    code.cmp_imm32(RCX, 97);
    code.jcc(CC_L, "app_color_hex_upper");
    code.cmp_imm32(RCX, 102);
    code.jcc(CC_A, "app_color_hex_upper");
    code.add_imm32(RCX, -87);
    code.jmp("app_color_hex_got");
    code.label("app_color_hex_upper");
    code.cmp_imm32(RCX, 65);
    code.jcc(CC_L, "app_color_fail");
    code.cmp_imm32(RCX, 70);
    code.jcc(CC_A, "app_color_fail");
    code.add_imm32(RCX, -55);
    code.label("app_color_hex_got");
    code.load(RAX, -48);
    code.shl_imm(RAX, 4);
    code.add_rr(RAX, RCX);
    code.store(-48, RAX);
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.jmp("app_color_hex_loop");
    code.label("app_color_hex_done");
    code.load(RAX, -48);
    code.load(RCX, -40);
    code.cmp_imm32(RCX, 6);
    code.jcc(CC_E, "app_color_hex_six");
    // #RGB: each nibble becomes n * 17.
    code.mov_rr(RDX, RAX);
    code.shr_imm(RDX, 8);
    code.and_imm32(RDX, 0xF);
    code.mov_rr(R8, RDX);
    code.shl_imm(RDX, 4);
    code.add_rr(RDX, R8);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 4);
    code.and_imm32(RCX, 0xF);
    code.mov_rr(R8, RCX);
    code.shl_imm(RCX, 4);
    code.add_rr(RCX, R8);
    code.shl_imm(RCX, 8);
    code.add_rr(RDX, RCX);
    code.and_imm32(RAX, 0xF);
    code.mov_rr(R8, RAX);
    code.shl_imm(RAX, 4);
    code.add_rr(RAX, R8);
    code.shl_imm(RAX, 16);
    code.add_rr(RDX, RAX);
    code.mov_rr(RAX, RDX);
    code.leave();
    code.ret();
    code.label("app_color_hex_six");
    code.mov_rr(RDX, RAX);
    code.shr_imm(RDX, 16);
    code.and_imm32(RDX, 0xFF);
    code.mov_rr(RCX, RAX);
    code.shr_imm(RCX, 8);
    code.and_imm32(RCX, 0xFF);
    code.shl_imm(RCX, 8);
    code.add_rr(RCX, RDX);
    code.and_imm32(RAX, 0xFF);
    code.shl_imm(RAX, 16);
    code.add_rr(RCX, RAX);
    code.mov_rr(RAX, RCX);
    code.leave();
    code.ret();
    for (index, (_, rgb)) in COLORS.iter().enumerate() {
        code.label(&format!("app_color_hit_{index}"));
        code.mov_imm32(RAX, *rgb);
        code.leave();
        code.ret();
    }
    code.label("app_color_fail");
    code.mov_imm32(RAX, -1);
    code.leave();
    code.ret();

    // `rdi` = canvas handle, `rsi` = shape type; `rax` = the fresh 64-byte
    // shape record, its fields zeroed and its type stored.
    code.label("rt_app_shape_slot");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 type, -24 record, -32 block, -40 count, -48 shape.
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.call("rt_app_lookup");
    code.store(-24, RAX);
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 9);
    code.jcc(CC_E, "app_slot_kind_ok");
    code.mov_data_address(RDI, ids.canvas_kind);
    code.call("rt_app_fail");
    code.label("app_slot_kind_ok");
    code.load_ptr_disp32(RCX, RAX, 56);
    code.store(-32, RCX);
    code.load_ptr(RAX, RCX);
    code.store(-40, RAX);
    code.cmp_imm32(RAX, MAX_SHAPES as i32);
    code.jcc(CC_L, "app_slot_room");
    code.mov_data_address(RDI, ids.canvas_full);
    code.call("rt_app_fail");
    code.label("app_slot_room");
    code.load(RCX, -32);
    code.load(R10, -40);
    code.inc(R10);
    code.store_ptr(RCX, R10);
    code.load(R11, -40);
    code.shl_imm(R11, 6);
    code.add_rr(R11, RCX);
    code.add_imm32(R11, 16);
    code.store(-48, R11);
    code.load(RAX, -16);
    code.store_ptr(R11, RAX);
    code.xor_rr(RDX, RDX);
    code.store_ptr_disp32(R11, 8, RDX);
    code.store_ptr_disp32(R11, 16, RDX);
    code.store_ptr_disp32(R11, 24, RDX);
    code.store_ptr_disp32(R11, 32, RDX);
    code.store_ptr_disp32(R11, 40, RDX);
    code.store_ptr_disp32(R11, 48, RDX);
    code.load(RAX, -48);
    code.leave();
    code.ret();

    // `rdi` = widget handle: repaints its child window.
    code.label("rt_app_invalidate");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.load_ptr_disp32(RCX, RAX, 8);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    call_import(code, api.invalidate);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rdi` = canvas handle, `rsi`/`rdx`/`rcx`/`r8` = x/y/w/h bits,
    // `r9` = colour text.
    code.label("rt_app_rect");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 x, -24 y, -32 w, -40 h, -48 colour, -56 colorref,
    // -64 shape.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    code.load(RDI, -48);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_rect_bad_color");
    code.store(-56, RAX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, SHAPE_RECT);
    code.call("rt_app_shape_slot");
    code.store(-64, RAX);
    code.load(RCX, -56);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 32, RCX);
    code.load(RCX, -40);
    code.store_ptr_disp32(RAX, 40, RCX);
    code.load(RDI, -8);
    code.call("rt_app_invalidate");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_rect_bad_color");
    code.mov_data_address(RDI, ids.bad_color);
    code.call("rt_app_fail");

    // `rdi` = canvas handle, `rsi`/`rdx`/`rcx` = x/y/r bits, `r8` = colour.
    code.label("rt_app_circle");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 x, -24 y, -32 r, -40 colour, -48 colorref, -56 shape.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.load(RDI, -40);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_circle_bad_color");
    code.store(-48, RAX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, SHAPE_CIRCLE);
    code.call("rt_app_shape_slot");
    code.store(-56, RAX);
    code.load(RCX, -48);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 32, RCX);
    code.load(RDI, -8);
    code.call("rt_app_invalidate");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_circle_bad_color");
    code.mov_data_address(RDI, ids.bad_color);
    code.call("rt_app_fail");

    // `rdi` = canvas handle, `rsi`/`rdx`/`rcx`/`r8` = x1/y1/x2/y2 bits,
    // `r9` = colour text.
    code.label("rt_app_line");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 x1, -24 y1, -32 x2, -40 y2, -48 colour, -56 colorref,
    // -64 shape.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.store(-48, R9);
    code.load(RDI, -48);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_line_bad_color");
    code.store(-56, RAX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, SHAPE_LINE);
    code.call("rt_app_shape_slot");
    code.store(-64, RAX);
    code.load(RCX, -56);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 32, RCX);
    code.load(RCX, -40);
    code.store_ptr_disp32(RAX, 40, RCX);
    code.load(RDI, -8);
    code.call("rt_app_invalidate");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_line_bad_color");
    code.mov_data_address(RDI, ids.bad_color);
    code.call("rt_app_fail");

    // `rdi` = canvas handle, `rsi`/`rdx` = x/y bits, `rcx` = text,
    // `r8` = colour text.
    code.label("rt_app_text");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 x, -24 y, -32 text, -40 colour, -48 colorref, -56 shape.
    code.sub_rsp(112);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.load(RDI, -40);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_text_bad_color");
    code.store(-48, RAX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, SHAPE_TEXT);
    code.call("rt_app_shape_slot");
    code.store(-56, RAX);
    code.load(RCX, -48);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 16, RCX);
    code.load(RCX, -24);
    code.store_ptr_disp32(RAX, 24, RCX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RAX, 48, RCX);
    code.load(RDI, -8);
    code.call("rt_app_invalidate");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_text_bad_color");
    code.mov_data_address(RDI, ids.bad_color);
    code.call("rt_app_fail");

    // `rdi` = canvas handle: forgets every shape.
    code.label("rt_app_clear");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(64);
    code.store(-8, RDI);
    code.call("rt_app_lookup");
    code.load_ptr_disp32(RCX, RAX, 16);
    code.cmp_imm32(RCX, 9);
    code.jcc(CC_E, "app_clear_kind_ok");
    code.mov_data_address(RDI, ids.canvas_kind);
    code.call("rt_app_fail");
    code.label("app_clear_kind_ok");
    code.load_ptr_disp32(RCX, RAX, 56);
    code.xor_rr(R10, R10);
    code.store_ptr(RCX, R10);
    code.load(RDI, -8);
    code.call("rt_app_invalidate");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rdi` = window handle, `rsi`/`rdx`/`rcx`/`r8` = x/y/w/h bits;
    // `rax` = the canvas handle.
    code.label("rt_app_canvas");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 window, -16 x, -24 y, -32 w, -40 h, -48 block.
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    code.store(-40, R8);
    code.mov_imm32(RDI, CANVAS_BLOCK as i32);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.xor_rr(RCX, RCX);
    code.store_ptr(RAX, RCX);
    code.mov_imm32(RCX, MAX_SHAPES as i32);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RDI, -8);
    code.mov_imm32(RSI, 9);
    code.load(RDX, -48);
    code.load(RCX, -16);
    code.load(R8, -24);
    code.load(R9, -32);
    code.load(R10, -40);
    code.xor_rr(R11, R11);
    code.call("rt_app_widget");
    code.leave();
    code.ret();

    // `rdi` = window handle, `rsi` = path text, `rdx`/`rcx` = x/y bits;
    // `rax` = the image handle, sized to the picture's own pixels.
    code.label("rt_app_image");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 window, -16 path, -24 x, -32 y, -40 wide path, -48 bitmap,
    // -56 width, -64 height, -72 block.
    code.sub_rsp(128);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.store(-32, RCX);
    // GDI+ starts once per program.
    code.mov_data_address(RAX, ids.gdiplus_token);
    code.load_ptr(RCX, RAX);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "app_image_started");
    code.mov_data_address(RDX, ids.gdiplus_input);
    code.mov_imm32(RCX, 1);
    code.store_ptr(RDX, RCX);
    code.mov_data_address(RCX, ids.gdiplus_token);
    code.xor_rr(R8, R8);
    call_import(code, api.gdip_startup);
    code.label("app_image_started");
    code.load(RDI, -16);
    code.call("rt_app_utf16");
    code.add_imm32(RAX, 8);
    code.store(-40, RAX);
    code.mov_data_address(RDX, ids.gdiplus_tmp);
    code.load(RCX, -40);
    call_import(code, api.gdip_bitmap_from_file);
    // A Win32 status is 32-bit; the upper half of `rax` is not zeroed.
    code.shl_imm(RAX, 32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_image_fail");
    code.mov_data_address(RAX, ids.gdiplus_tmp);
    code.load_ptr(RAX, RAX);
    code.store(-48, RAX);
    code.mov_rr(RCX, RAX);
    code.mov_data_address(RDX, ids.gdiplus_out);
    call_import(code, api.gdip_image_width);
    code.shl_imm(RAX, 32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_image_fail");
    code.load(RCX, -48);
    code.mov_data_address(RDX, ids.gdiplus_out);
    code.add_imm32(RDX, 8);
    call_import(code, api.gdip_image_height);
    code.shl_imm(RAX, 32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_image_fail");
    code.mov_data_address(RAX, ids.gdiplus_out);
    code.load_ptr(RAX, RAX);
    code.store(-56, RAX);
    code.mov_data_address(RAX, ids.gdiplus_out);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-64, RAX);
    code.mov_imm32(RDI, IMAGE_BLOCK as i32);
    code.call("rt_alloc");
    code.store(-72, RAX);
    code.load(RCX, -48);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -16);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.load(RAX, -56);
    code.cvtsi2sd(XMM0, RAX);
    code.movq_gpr_xmm(R9, XMM0);
    code.load(RAX, -64);
    code.cvtsi2sd(XMM0, RAX);
    code.movq_gpr_xmm(R10, XMM0);
    code.load(RDI, -8);
    code.mov_imm32(RSI, 10);
    code.load(RDX, -72);
    code.load(RCX, -24);
    code.load(R8, -32);
    code.xor_rr(R11, R11);
    code.call("rt_app_widget");
    code.leave();
    code.ret();
    code.label("app_image_fail");
    code.mov_data_address(RDI, ids.image_read);
    code.call("rt_app_fail");


    // `rdi` = a window's hwnd; paints it when its record is a canvas (GDI) or
    // an image (GDI+) and answers 1, or answers 0 for any other window.
    code.label("rt_app_paint");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 hwnd, -16 record, -24 kind, -32 block, -40 hdc, -48 shape (or the
    // find index before it), -56 count, -64 object, -72 old object, -80 wide
    // pointer, -88 units, -96 index, -104..-128 shape arguments.
    code.sub_rsp(224);
    code.store(-8, RDI);
    code.xor_rr(R10, R10);
    code.store(-48, R10);
    code.label("app_paint_find");
    code.mov_data_address(RCX, ids.count);
    code.load_ptr(R11, RCX);
    code.load(R10, -48);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_paint_none");
    code.mov_rr(R11, R10);
    code.shl_imm(R11, 6);
    code.mov_data_address(RCX, ids.records);
    code.add_rr(R11, RCX);
    code.load_ptr_disp32(RAX, R11, 8);
    code.load(RDX, -8);
    code.cmp_rr(RAX, RDX);
    code.jcc(CC_E, "app_paint_found");
    code.load(R10, -48);
    code.inc(R10);
    code.store(-48, R10);
    code.jmp("app_paint_find");
    code.label("app_paint_found");
    code.store(-16, R11);
    code.load_ptr_disp32(RAX, R11, 16);
    code.store(-24, RAX);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_E, "app_paint_kind_ok");
    code.cmp_imm32(RAX, 10);
    code.jcc(CC_NE, "app_paint_none");
    code.label("app_paint_kind_ok");
    code.load_ptr_disp32(RAX, R11, 56);
    code.store(-32, RAX);
    code.load(RCX, -8);
    code.mov_data_address(RDX, ids.paint);
    call_import(code, api.begin_paint);
    code.store(-40, RAX);
    code.load(RAX, -24);
    code.cmp_imm32(RAX, 9);
    code.jcc(CC_E, "app_paint_canvas");
    code.jmp("app_paint_image");

    code.label("app_paint_canvas");
    // A canvas fills with its own background colour when `App.color` set
    // one, else white.
    code.load(R11, -16);
    code.load_ptr_disp32(RCX, R11, STYLE_BG);
    code.cmp_imm32(RCX, STYLE_UNSET);
    code.jcc(CC_NE, "app_paint_canvas_bg");
    code.mov_imm32(RCX, 0x00FF_FFFF);
    code.label("app_paint_canvas_bg");
    call_import(code, api.create_solid_brush);
    code.store(-64, RAX);
    code.mov_data_address(RDX, ids.paint_rect);
    code.xor_rr(RCX, RCX);
    code.store_ptr(RDX, RCX);
    code.load(R11, -16);
    code.load_ptr_disp32(RAX, R11, 40);
    code.load_ptr_disp32(RCX, R11, 48);
    code.shl_imm(RCX, 32);
    code.add_rr(RAX, RCX);
    code.store_ptr_disp32(RDX, 8, RAX);
    code.load(RCX, -40);
    code.load(R8, -64);
    call_import(code, api.fill_rect);
    code.load(RCX, -64);
    call_import(code, api.delete_object);
    code.load(RAX, -32);
    code.load_ptr(RAX, RAX);
    code.store(-56, RAX);
    code.xor_rr(R10, R10);
    code.store(-96, R10);
    code.label("app_paint_loop");
    code.load(R10, -96);
    code.load(R11, -56);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_paint_end");
    code.load(R11, -32);
    code.add_imm32(R11, 16);
    code.shl_imm(R10, 6);
    code.add_rr(R11, R10);
    code.store(-48, R11);
    code.load_ptr_disp32(RAX, R11, 0);
    code.cmp_imm32(RAX, SHAPE_RECT);
    code.jcc(CC_E, "app_paint_rect");
    code.cmp_imm32(RAX, SHAPE_CIRCLE);
    code.jcc(CC_E, "app_paint_circle");
    code.cmp_imm32(RAX, SHAPE_LINE);
    code.jcc(CC_E, "app_paint_line");
    code.cmp_imm32(RAX, SHAPE_TEXT);
    code.jcc(CC_E, "app_paint_text");
    code.jmp("app_paint_next");
    code.label("app_paint_rect");
    code.load(RCX, -48);
    code.load_ptr_disp32(RAX, RCX, 16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-104, R10);
    code.load_ptr_disp32(RAX, RCX, 24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-112, R10);
    code.load_ptr_disp32(RAX, RCX, 32);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-120, R10);
    code.load_ptr_disp32(RAX, RCX, 40);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-128, R10);
    code.load_ptr_disp32(RCX, RCX, 8);
    call_import(code, api.create_solid_brush);
    code.store(-64, RAX);
    code.load(RCX, -40);
    code.mov_rr(RDX, RAX);
    call_import(code, api.select_object);
    code.store(-72, RAX);
    code.load(RCX, -40);
    code.load(RDX, -104);
    code.load(R8, -112);
    code.load(R9, -104);
    code.load(RAX, -120);
    code.add_rr(R9, RAX);
    code.load(RAX, -112);
    code.load(R11, -128);
    code.add_rr(RAX, R11);
    code.store_rsp(0x20, RAX);
    call_import(code, api.rectangle);
    code.load(RCX, -40);
    code.load(RDX, -72);
    call_import(code, api.select_object);
    code.load(RCX, -64);
    call_import(code, api.delete_object);
    code.jmp("app_paint_next");
    code.label("app_paint_circle");
    code.load(RCX, -48);
    code.load_ptr_disp32(RAX, RCX, 16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-104, R10);
    code.load_ptr_disp32(RAX, RCX, 24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-112, R10);
    code.load_ptr_disp32(RAX, RCX, 32);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-120, R10);
    code.load_ptr_disp32(RCX, RCX, 8);
    call_import(code, api.create_solid_brush);
    code.store(-64, RAX);
    code.load(RCX, -40);
    code.mov_rr(RDX, RAX);
    call_import(code, api.select_object);
    code.store(-72, RAX);
    code.load(RCX, -40);
    code.load(RDX, -104);
    code.load(RAX, -120);
    code.sub_rr(RDX, RAX);
    code.load(R8, -112);
    code.sub_rr(R8, RAX);
    code.load(R9, -104);
    code.add_rr(R9, RAX);
    code.load(R11, -112);
    code.add_rr(R11, RAX);
    code.store_rsp(0x20, R11);
    call_import(code, api.ellipse);
    code.load(RCX, -40);
    code.load(RDX, -72);
    call_import(code, api.select_object);
    code.load(RCX, -64);
    call_import(code, api.delete_object);
    code.jmp("app_paint_next");
    code.label("app_paint_line");
    code.load(RCX, -48);
    code.load_ptr_disp32(RAX, RCX, 16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-104, R10);
    code.load_ptr_disp32(RAX, RCX, 24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-112, R10);
    code.load_ptr_disp32(RAX, RCX, 32);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-120, R10);
    code.load_ptr_disp32(RAX, RCX, 40);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-128, R10);
    code.mov_imm32(RCX, PS_SOLID);
    code.mov_imm32(RDX, 1);
    code.load(RAX, -48);
    code.load_ptr_disp32(R8, RAX, 8);
    call_import(code, api.create_pen);
    code.store(-64, RAX);
    code.load(RCX, -40);
    code.mov_rr(RDX, RAX);
    call_import(code, api.select_object);
    code.store(-72, RAX);
    code.load(RCX, -40);
    code.load(RDX, -104);
    code.load(R8, -112);
    code.xor_rr(R9, R9);
    call_import(code, api.move_to);
    code.load(RCX, -40);
    code.load(RDX, -120);
    code.load(R8, -128);
    call_import(code, api.line_to);
    code.load(RCX, -40);
    code.load(RDX, -72);
    call_import(code, api.select_object);
    code.load(RCX, -64);
    call_import(code, api.delete_object);
    code.jmp("app_paint_next");
    code.label("app_paint_text");
    code.load(RCX, -48);
    code.load_ptr_disp32(RAX, RCX, 16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-104, R10);
    code.load_ptr_disp32(RAX, RCX, 24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(R10, XMM0);
    code.store(-112, R10);
    code.load_ptr_disp32(RDX, RCX, 8);
    code.load(RCX, -40);
    call_import(code, api.set_text_color);
    code.load(RCX, -40);
    code.mov_imm32(RDX, BK_TRANSPARENT);
    call_import(code, api.set_bk_mode);
    code.load(RAX, -48);
    code.load_ptr_disp32(RDI, RAX, 48);
    code.call("rt_app_utf16");
    code.store(-88, RDX);
    code.add_imm32(RAX, 8);
    code.store(-80, RAX);
    code.load(RCX, -40);
    code.load(RDX, -104);
    code.load(R8, -112);
    code.load(R9, -80);
    code.load(RAX, -88);
    code.store_rsp(0x20, RAX);
    call_import(code, api.text_out);
    code.label("app_paint_next");
    code.load(R10, -96);
    code.inc(R10);
    code.store(-96, R10);
    code.jmp("app_paint_loop");

    code.label("app_paint_image");
    code.load(RCX, -40);
    code.mov_data_address(RDX, ids.gdiplus_out);
    call_import(code, api.gdip_from_hdc);
    code.shl_imm(RAX, 32);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_paint_end");
    code.mov_data_address(RAX, ids.gdiplus_out);
    code.load_ptr(RAX, RAX);
    code.store(-64, RAX);
    code.load(RCX, -64);
    code.load(RAX, -32);
    code.load_ptr(RAX, RAX);
    code.mov_rr(RDX, RAX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    code.load(RAX, -16);
    code.load_ptr_disp32(R10, RAX, 40);
    code.store_rsp(0x20, R10);
    code.load_ptr_disp32(R11, RAX, 48);
    code.store_rsp(0x28, R11);
    call_import(code, api.gdip_draw_image);
    code.load(RCX, -64);
    call_import(code, api.gdip_delete_graphics);
    code.jmp("app_paint_end");
    code.label("app_paint_none");
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_paint_end");
    code.load(RCX, -8);
    code.mov_data_address(RDX, ids.paint);
    call_import(code, api.end_paint);
    code.mov_imm32(RAX, 1);
    code.leave();
    code.ret();
}

/// The style calls (step 8K-5): `rt_app_color_set` sets a widget's text and
/// background colours, `rt_app_font_set` creates and sends its font, and
/// `rt_app_number` reads a widget or a piece of text as an int/float pair.
fn emit_style(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rdi` = widget handle, `rsi` = fg colour text or 0, `rdx` = bg colour
    // text or 0. Both colours are kept in the widget record; a background
    // colour also makes the brush `WM_CTLCOLOR*` hands back.
    code.label("rt_app_color_set");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 fg, -24 bg, -32 record, -40 hwnd, -48 colorref.
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-40, RCX);
    code.load(RSI, -16);
    code.test_rr(RSI, RSI);
    code.jcc(CC_E, "app_color_set_bg");
    code.mov_rr(RDI, RSI);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_color_set_bad");
    code.load(RCX, -32);
    code.store_ptr_disp32(RCX, STYLE_FG, RAX);
    code.label("app_color_set_bg");
    code.load(RDX, -24);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "app_color_set_done");
    code.mov_rr(RDI, RDX);
    code.call("rt_app_color");
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_color_set_bad");
    code.store(-48, RAX);
    code.load(RCX, -32);
    code.load_ptr_disp32(RDX, RCX, STYLE_BRUSH);
    code.test_rr(RDX, RDX);
    code.jcc(CC_E, "app_color_set_no_old");
    code.mov_rr(RCX, RDX);
    call_import(code, api.delete_object);
    code.label("app_color_set_no_old");
    code.load(R10, -48);
    code.load(RCX, -32);
    code.store_ptr_disp32(RCX, STYLE_BG, R10);
    code.mov_rr(RCX, R10);
    call_import(code, api.create_solid_brush);
    code.load(RCX, -32);
    code.store_ptr_disp32(RCX, STYLE_BRUSH, RAX);
    code.label("app_color_set_done");
    code.load(RCX, -40);
    code.xor_rr(RDX, RDX);
    code.mov_imm32(R8, 1);
    call_import(code, api.invalidate);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_color_set_bad");
    code.mov_data_address(RDI, ids.bad_color);
    code.call("rt_app_fail");

    // `rdi` = widget handle, `rsi` = font name text, `rdx` = size bits.
    // A missing family name lets Windows substitute its own font, as the
    // interpreter does; the size is clamped to 6..96 pixels.
    code.label("rt_app_font_set");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 name, -24 size bits, -32 record, -40 hwnd, -48 wide
    // block, -56 size pixels, -64 font. `CreateFontW`'s ten stack arguments
    // start at `[rsp + 0x20]`.
    code.sub_rsp(224);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_lookup");
    code.store(-32, RAX);
    code.load_ptr_disp32(RCX, RAX, 8);
    code.store(-40, RCX);
    code.load(RDI, -16);
    code.call("rt_app_utf16");
    code.store(-48, RAX);
    // NaN casts to the integer indefinite value (negative), so it clamps to 6.
    code.load(RAX, -24);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.cmp_imm32(RAX, 6);
    code.jcc(CC_GE, "app_font_min_ok");
    code.mov_imm32(RAX, 6);
    code.label("app_font_min_ok");
    code.cmp_imm32(RAX, 96);
    code.jcc(CC_LE, "app_font_max_ok");
    code.mov_imm32(RAX, 96);
    code.label("app_font_max_ok");
    code.store(-56, RAX);
    code.mov_rr(RCX, RAX);
    code.neg(RCX);
    code.xor_rr(RDX, RDX);
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    code.mov_imm32(RAX, 400);
    code.store_rsp(0x20, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x28, RAX);
    code.store_rsp(0x30, RAX);
    code.store_rsp(0x38, RAX);
    code.mov_imm32(RAX, 1);
    code.store_rsp(0x40, RAX);
    code.xor_rr(RAX, RAX);
    code.store_rsp(0x48, RAX);
    code.store_rsp(0x50, RAX);
    code.store_rsp(0x58, RAX);
    code.store_rsp(0x60, RAX);
    code.load(RAX, -48);
    code.add_imm32(RAX, 8);
    code.store_rsp(0x68, RAX);
    call_import(code, api.create_font);
    code.store(-64, RAX);
    code.load(RCX, -32);
    code.store_ptr_disp32(RCX, STYLE_FONT, RAX);
    code.load(RCX, -40);
    code.mov_imm32(RDX, WM_SETFONT);
    code.load(R8, -64);
    code.mov_imm32(R9, 1);
    call_import(code, api.send_message);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();

    // `rdi` = tag, `rsi` = word; `rax` = a fresh `{ tag, word }` pair: an int
    // for text without a decimal point, a float for one with it. Empty text
    // is 0; Myanmar digits count; anything else is E128.
    code.label("rt_app_number");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 tag, -16 word, -24 record, -32 text descriptor, -40 hwnd, -48 kind,
    // -56 scratch, -64..-80 parse, -88 sign, -96 dot, -104 digits,
    // -112 accum, -120 frac, -128 length, -136 start, -144 end, -152 word,
    // -160 tag.
    code.sub_rsp(288);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.cmp_imm32(RDI, TAG_STR as i32);
    code.jcc(CC_E, "app_number_text_arg");
    code.cmp_imm32(RDI, TAG_OBJECT as i32);
    code.jcc(CC_E, "app_number_object");
    code.jmp("app_number_bad_arg");
    code.label("app_number_text_arg");
    code.store(-32, RSI);
    code.jmp("app_number_parse");
    code.label("app_number_object");
    code.mov_rr(RDI, RSI);
    code.call("rt_app_lookup");
    code.store(-24, RAX);
    code.load_ptr_disp32(RDX, RAX, 8);
    code.store(-40, RDX);
    code.load_ptr_disp32(RDX, RAX, 16);
    code.store(-48, RDX);
    code.cmp_imm32(RDX, 5);
    code.jcc(CC_E, "app_number_bool");
    code.cmp_imm32(RDX, 8);
    code.jcc(CC_E, "app_number_bad_kind");
    code.cmp_imm32(RDX, 9);
    code.jcc(CC_E, "app_number_bad_kind");
    code.cmp_imm32(RDX, 10);
    code.jcc(CC_E, "app_number_image");
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_L, "app_number_window_text");
    // A choice or listbox: the selected item's text, or empty.
    code.load(RCX, -40);
    code.load(RDX, -48);
    code.cmp_imm32(RDX, 6);
    code.jcc(CC_NE, "app_number_lb_cur");
    code.mov_imm32(RDX, CB_GETCURSEL);
    code.jmp("app_number_cur_send");
    code.label("app_number_lb_cur");
    code.mov_imm32(RDX, LB_GETCURSEL);
    code.label("app_number_cur_send");
    code.xor_rr(R8, R8);
    code.xor_rr(R9, R9);
    call_import(code, api.send_message);
    code.test_rr(RAX, RAX);
    code.jcc(CC_L, "app_number_empty_text");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -40);
    code.load(RDX, -48);
    code.call("rt_app_read_item");
    code.store(-32, RAX);
    code.jmp("app_number_parse");
    code.label("app_number_empty_text");
    code.mov_data_address(RAX, ids.empty);
    code.store(-32, RAX);
    code.jmp("app_number_parse");
    code.label("app_number_image");
    code.load(RAX, -24);
    code.load_ptr_disp32(RAX, RAX, 56);
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-32, RAX);
    code.jmp("app_number_parse");
    code.label("app_number_window_text");
    code.mov_imm32(RDI, 16384);
    code.call("rt_alloc");
    code.store(-56, RAX);
    code.load(RCX, -40);
    code.mov_rr(RDX, RAX);
    code.mov_imm32(R8, 4096);
    call_import(code, api.get_text);
    code.test_rr(RAX, RAX);
    code.jcc(CC_LE, "app_number_empty_text");
    code.mov_rr(RSI, RAX);
    code.load(RDI, -56);
    code.call("rt_app_wide_to_str");
    code.store(-32, RAX);
    // The parse itself: trim ASCII spaces, an optional sign, digits with at
    // most one decimal point (ASCII or Myanmar digits).
    code.label("app_number_parse");
    code.load(RDI, -32);
    code.load_ptr(RAX, RDI);
    code.store(-128, RAX);
    code.xor_rr(RAX, RAX);
    code.store(-136, RAX);
    code.label("app_number_lead");
    code.load(R10, -136);
    code.load(R11, -128);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_number_zero");
    code.load(RAX, -32);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_number_lead_done");
    code.load(R10, -136);
    code.inc(R10);
    code.store(-136, R10);
    code.jmp("app_number_lead");
    code.label("app_number_lead_done");
    code.load(RAX, -128);
    code.store(-144, RAX);
    code.label("app_number_trail");
    code.load(R10, -144);
    code.load(R11, -136);
    code.cmp_rr(R10, R11);
    code.jcc(CC_LE, "app_number_trim_done");
    code.load(RAX, -32);
    code.add_imm32(RAX, 8);
    code.mov_rr(R11, R10);
    code.add_imm32(R11, -1);
    code.load_byte_index(RCX, RAX, R11);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_number_trim_done");
    code.load(R10, -144);
    code.add_imm32(R10, -1);
    code.store(-144, R10);
    code.jmp("app_number_trail");
    code.label("app_number_trim_done");
    code.load(R10, -136);
    code.load(R11, -144);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_number_zero");
    code.xor_rr(RAX, RAX);
    code.store(-88, RAX);
    code.load(RAX, -32);
    code.add_imm32(RAX, 8);
    code.load(R10, -136);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, '-' as i32);
    code.jcc(CC_E, "app_number_neg");
    code.cmp_imm32(RCX, '+' as i32);
    code.jcc(CC_NE, "app_number_sign_done");
    code.jmp("app_number_sign_skip");
    code.label("app_number_neg");
    code.mov_imm32(RCX, 1);
    code.store(-88, RCX);
    code.label("app_number_sign_skip");
    code.load(R10, -136);
    code.inc(R10);
    code.store(-136, R10);
    code.label("app_number_sign_done");
    code.load(R10, -136);
    code.load(R11, -144);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_number_bad");
    code.xor_rr(RAX, RAX);
    code.store(-96, RAX);
    code.store(-104, RAX);
    code.store(-112, RAX);
    code.store(-120, RAX);
    code.load(R10, -136);
    code.store(-80, R10);
    code.label("app_number_loop");
    code.load(R10, -80);
    code.load(R11, -144);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_number_loop_end");
    code.load(RAX, -32);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, '.' as i32);
    code.jcc(CC_E, "app_number_dot");
    code.cmp_imm32(RCX, '0' as i32);
    code.jcc(CC_L, "app_number_non_ascii");
    code.cmp_imm32(RCX, '9' as i32);
    code.jcc(CC_G, "app_number_non_ascii");
    code.add_imm32(RCX, -48);
    code.mov_imm32(RDX, 1);
    code.jmp("app_number_digit");
    code.label("app_number_non_ascii");
    code.cmp_imm32(RCX, 0xE1);
    code.jcc(CC_NE, "app_number_bad");
    code.load(R10, -80);
    code.add_imm32(R10, 2);
    code.load(R11, -144);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_number_bad");
    code.load(RAX, -32);
    code.add_imm32(RAX, 8);
    code.load(R10, -80);
    code.inc(R10);
    code.load_byte_index(RDX, RAX, R10);
    code.cmp_imm32(RDX, 0x81);
    code.jcc(CC_NE, "app_number_bad");
    code.load(R10, -80);
    code.add_imm32(R10, 2);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x80);
    code.jcc(CC_L, "app_number_bad");
    code.cmp_imm32(RCX, 0x89);
    code.jcc(CC_G, "app_number_bad");
    code.add_imm32(RCX, -0x80);
    code.mov_imm32(RDX, 3);
    code.label("app_number_digit");
    code.load(RAX, -112);
    code.mov_imm32(R8, 10);
    code.imul_rr(RAX, R8);
    code.add_rr(RAX, RCX);
    code.store(-112, RAX);
    code.load(RAX, -104);
    code.inc(RAX);
    code.store(-104, RAX);
    code.load(RAX, -96);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_number_no_frac");
    code.load(RAX, -120);
    code.inc(RAX);
    code.store(-120, RAX);
    code.label("app_number_no_frac");
    code.load(R10, -80);
    code.add_rr(R10, RDX);
    code.store(-80, R10);
    code.jmp("app_number_loop");
    code.label("app_number_dot");
    code.load(RAX, -96);
    code.test_rr(RAX, RAX);
    code.jcc(CC_NE, "app_number_bad");
    code.mov_imm32(RAX, 1);
    code.store(-96, RAX);
    code.load(R10, -80);
    code.inc(R10);
    code.store(-80, R10);
    code.jmp("app_number_loop");
    code.label("app_number_loop_end");
    code.load(RAX, -104);
    code.test_rr(RAX, RAX);
    code.jcc(CC_E, "app_number_bad");
    code.load(RAX, -112);
    code.load(RCX, -96);
    code.test_rr(RCX, RCX);
    code.jcc(CC_NE, "app_number_float");
    code.load(RCX, -88);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_number_int_ok");
    code.neg(RAX);
    code.label("app_number_int_ok");
    code.store(-152, RAX);
    code.mov_imm32(RAX, TAG_INT as i32);
    code.store(-160, RAX);
    code.jmp("app_number_pair");
    code.label("app_number_float");
    code.cvtsi2sd(XMM0, RAX);
    code.mov_imm64(RAX, 0x4024_0000_0000_0000);
    code.movq_xmm_gpr(XMM1, RAX);
    code.load(RCX, -120);
    code.label("app_number_div_loop");
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_number_div_done");
    code.divsd(XMM0, XMM1);
    code.dec(RCX);
    code.jmp("app_number_div_loop");
    code.label("app_number_div_done");
    code.load(RCX, -88);
    code.test_rr(RCX, RCX);
    code.jcc(CC_E, "app_number_no_neg_double");
    code.mov_imm64(RAX, 0x8000_0000_0000_0000);
    code.movq_xmm_gpr(XMM2, RAX);
    code.xorpd(XMM0, XMM2);
    code.label("app_number_no_neg_double");
    code.movq_gpr_xmm(RAX, XMM0);
    code.store(-152, RAX);
    code.mov_imm32(RAX, TAG_FLOAT as i32);
    code.store(-160, RAX);
    code.jmp("app_number_pair");
    code.label("app_number_zero");
    code.xor_rr(RAX, RAX);
    code.store(-152, RAX);
    code.mov_imm32(RAX, TAG_INT as i32);
    code.store(-160, RAX);
    code.label("app_number_pair");
    code.mov_imm32(RDI, 16);
    code.call("rt_alloc");
    code.load(RCX, -160);
    code.store_ptr(RAX, RCX);
    code.load(RCX, -152);
    code.store_ptr_disp32(RAX, 8, RCX);
    code.leave();
    code.ret();
    code.label("app_number_bad");
    code.mov_data_address(RDI, ids.number_bad);
    code.call("rt_app_fail");
    code.label("app_number_bool");
    code.mov_data_address(RDI, ids.number_bool);
    code.call("rt_app_fail");
    code.label("app_number_bad_kind");
    code.mov_data_address(RDI, ids.number_kind);
    code.call("rt_app_fail");
    code.label("app_number_bad_arg");
    code.mov_data_address(RDI, ids.number_arg);
    code.call("rt_app_fail");
}

/// The event calls (step 8K-6): `rt_app_on_key` parses a key name and adds a
/// binding for the window, and `rt_app_every` validates the interval and
/// starts a system timer (`SetTimer`) that posts `WM_TIMER` to the window.
fn emit_events(code: &mut Code, api: &AppApi, ids: &Ids) {
    // `rdi` = window handle, `rsi` = key text, `rdx` = callback id.
    code.label("rt_app_on_key");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 key text, -24 callback id, -32 hwnd, -48 lowercase copy,
    // -56 length, -64 start, -72 end, -80 index, -88 copy length, -96 vk.
    code.sub_rsp(160);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-32, RAX);
    code.load(RDI, -16);
    code.load_ptr(RAX, RDI);
    code.store(-56, RAX);
    // Trim ASCII spaces and lowercase, like the colour parser.
    code.xor_rr(R10, R10);
    code.store(-64, R10);
    code.label("app_key_lead");
    code.load(R10, -64);
    code.load(R11, -56);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_key_bad");
    code.load(RAX, -16);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_key_lead_done");
    code.load(R10, -64);
    code.inc(R10);
    code.store(-64, R10);
    code.jmp("app_key_lead");
    code.label("app_key_lead_done");
    code.load(RAX, -56);
    code.store(-72, RAX);
    code.label("app_key_trail");
    code.load(R10, -72);
    code.load(R11, -64);
    code.cmp_rr(R10, R11);
    code.jcc(CC_LE, "app_key_trim_done");
    code.load(RAX, -16);
    code.add_imm32(RAX, 8);
    code.mov_rr(R11, R10);
    code.add_imm32(R11, -1);
    code.load_byte_index(RCX, RAX, R11);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_A, "app_key_trim_done");
    code.load(R10, -72);
    code.add_imm32(R10, -1);
    code.store(-72, R10);
    code.jmp("app_key_trail");
    code.label("app_key_trim_done");
    code.load(R10, -64);
    code.load(R11, -72);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_key_bad");
    code.load(RDI, -56);
    code.add_imm32(RDI, 8);
    code.call("rt_alloc");
    code.store(-48, RAX);
    code.xor_rr(R10, R10);
    code.store(-88, R10);
    code.load(R10, -64);
    code.store(-80, R10);
    code.label("app_key_copy");
    code.load(R10, -80);
    code.load(R11, -72);
    code.cmp_rr(R10, R11);
    code.jcc(CC_GE, "app_key_copy_done");
    code.load(RAX, -16);
    code.add_imm32(RAX, 8);
    code.load_byte_index(RCX, RAX, R10);
    code.cmp_imm32(RCX, 0x20);
    code.jcc(CC_E, "app_key_copy_next");
    code.cmp_imm32(RCX, 0x41);
    code.jcc(CC_L, "app_key_copy_put");
    code.cmp_imm32(RCX, 0x5A);
    code.jcc(CC_A, "app_key_copy_put");
    code.add_imm32(RCX, 32);
    code.label("app_key_copy_put");
    code.load(RAX, -48);
    code.add_imm32(RAX, 8);
    code.load(R11, -88);
    code.store_byte_index(RAX, R11, RCX);
    code.load(R10, -88);
    code.inc(R10);
    code.store(-88, R10);
    code.label("app_key_copy_next");
    code.load(R10, -80);
    code.inc(R10);
    code.store(-80, R10);
    code.jmp("app_key_copy");
    code.label("app_key_copy_done");
    code.load(RAX, -48);
    code.load(R11, -88);
    code.store_ptr(RAX, R11);
    for (index, _) in KEY_NAMES.iter().enumerate() {
        code.load(RAX, -48);
        code.mov_data_address(RCX, ids.key_names[index]);
        code.call("rt_cmp_str");
        code.test_rr(RAX, RAX);
        code.jcc(CC_E, &format!("app_key_hit_{index}"));
    }
    code.jmp("app_key_bad");
    for (index, (_, vk)) in KEY_NAMES.iter().enumerate() {
        code.label(&format!("app_key_hit_{index}"));
        code.mov_imm32(RAX, *vk);
        code.jmp("app_key_store");
    }
    code.label("app_key_store");
    code.store(-96, RAX);
    code.mov_data_address(RCX, ids.key_count);
    code.load_ptr(RAX, RCX);
    code.cmp_imm32(RAX, MAX_KEYS as i32);
    code.jcc(CC_L, "app_key_room");
    code.mov_data_address(RDI, ids.key_limit);
    code.call("rt_app_fail");
    code.label("app_key_room");
    code.mov_rr(R11, RAX);
    code.mov_imm32(RDX, KEY_RECORD as i32);
    code.imul_rr(R11, RDX);
    code.mov_data_address(RCX, ids.keys);
    code.add_rr(R11, RCX);
    code.load(RDX, -32);
    code.store_ptr_disp32(R11, 0, RDX);
    code.load(RDX, -96);
    code.store_ptr_disp32(R11, 8, RDX);
    code.load(RDX, -24);
    code.store_ptr_disp32(R11, 16, RDX);
    code.mov_data_address(RCX, ids.key_count);
    code.load_ptr(RAX, RCX);
    code.inc(RAX);
    code.store_ptr(RCX, RAX);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
    code.label("app_key_bad");
    code.mov_data_address(RDI, ids.bad_key);
    code.call("rt_app_fail");

    // `rdi` = window handle, `rsi` = interval bits, `rdx` = callback id.
    code.label("rt_app_every");
    code.push(RBP);
    code.mov_rbp_rsp();
    // -8 handle, -16 interval bits, -24 callback id, -32 hwnd, -40 pixels,
    // -48 timer id, -56 record.
    code.sub_rsp(96);
    code.store(-8, RDI);
    code.store(-16, RSI);
    code.store(-24, RDX);
    code.call("rt_app_window_lookup");
    code.load_ptr_disp32(RAX, RAX, 8);
    code.store(-32, RAX);
    code.load(RAX, -16);
    code.movq_xmm_gpr(XMM0, RAX);
    code.cvttsd2si(RAX, XMM0);
    code.cmp_imm32(RAX, 1);
    code.jcc(CC_GE, "app_every_positive");
    code.mov_data_address(RDI, ids.every_zero);
    code.call("rt_app_fail");
    code.label("app_every_positive");
    code.cmp_imm32(RAX, 86_400_000);
    code.jcc(CC_LE, "app_every_ms_ok");
    code.mov_imm32(RAX, 86_400_000);
    code.label("app_every_ms_ok");
    code.store(-40, RAX);
    code.mov_data_address(RCX, ids.timer_count);
    code.load_ptr(RAX, RCX);
    code.cmp_imm32(RAX, MAX_TIMERS as i32);
    code.jcc(CC_L, "app_every_room");
    code.mov_data_address(RDI, ids.timer_limit);
    code.call("rt_app_fail");
    code.label("app_every_room");
    code.mov_rr(R10, RAX);
    code.add_imm32(R10, FIRST_TIMER_ID);
    code.store(-48, R10);
    code.mov_rr(R11, RAX);
    code.shl_imm(R11, 5);
    code.mov_data_address(RCX, ids.timers);
    code.add_rr(R11, RCX);
    code.load(RDX, -32);
    code.store_ptr_disp32(R11, 0, RDX);
    code.load(RDX, -48);
    code.store_ptr_disp32(R11, 8, RDX);
    code.load(RDX, -40);
    code.store_ptr_disp32(R11, 16, RDX);
    code.load(RDX, -24);
    code.store_ptr_disp32(R11, 24, RDX);
    code.mov_data_address(RCX, ids.timer_count);
    code.load_ptr(RAX, RCX);
    code.inc(RAX);
    code.store_ptr(RCX, RAX);
    // `SetTimer(hwnd, id, milliseconds, 0)`.
    code.load(RCX, -32);
    code.load(RDX, -48);
    code.load(R8, -40);
    code.xor_rr(R9, R9);
    call_import(code, api.set_timer);
    code.xor_rr(RAX, RAX);
    code.leave();
    code.ret();
}

fn emit_fail(code: &mut Code, ids: &Ids) {
    let _ = ids;
    code.label("rt_app_fail");
    code.push(RBP);
    code.mov_rbp_rsp();
    code.sub_rsp(32);
    // `rt_print_str` reads its text descriptor in `rax`, the callers pass it
    // in `rdi`.
    code.mov_rr(RAX, RDI);
    code.call("rt_print_str");
    code.mov_imm32(RAX, 1);
    code.call("rt_exit");
    code.ud2();
}
