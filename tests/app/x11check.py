#!/usr/bin/env python3
"""Draft driver for the N4 Linux `App` library: headless X11 under Xvfb.

`appcheck.py` drives Windows `App` programs with `user32` messages. This file
is its Linux counterpart: it talks to the X server through `libX11` (ctypes)
and sends the same kinds of synthetic input (a button click, key presses, a
close request). The compiled program itself must use raw syscalls and the X11
protocol, because a native image links no library; only this Python driver
links `libX11`.

N4-1 built the window and N4-2 draws labels and buttons, runs a button's
callback on a click and redraws a label `set` changes. The checks below that
need a later step are listed as pending, so a run reports them as skipped
rather than failed. The checks assume the X11 runtime keeps the same probe
programs and the same stdout lines as the Windows one, and that it registers
its top-level window with the title the probe sets (`App.title`).

Environment:

    Xvfb :99 -screen 0 800x600x24 &
    DISPLAY=:99 AKK=path/to/akk python tests/app/x11check.py [check ...]

Without `DISPLAY` the driver exits with a note. Exit status is 0 when every
chosen check passes, 1 otherwise. Run `python tests/app/x11check.py --help`
for the check names.

Checks and the N4 sub-steps they cover:

    window_close   N4-1  window appears, maps, WM_DELETE_WINDOW closes it,
                         `App.run` returns and the program prints `done`.
    app_click      N4-2  one window with a label and a button; the button is
                         painted, a ButtonPress/ButtonRelease on it runs the
                         callback, prints `clicked` and changes the title.
    values         N4-2b input/textarea/checkbox `get`/`set` (pending).
    lists_table    N4-3  choice/listbox/table `get`/`set`/`items`/`set_items`
                         (stdout only; the driver only closes the window).
    events         N4-5  `on_key` for "a" and Enter (synthetic KeyPress) and
                         `every` 3000 ms (wait for the timer's `tick` line).
    canvas         N4-5  `XGetImage` on the canvas area: the red rect pixel
                         and the background pixel differ, and the window
                         paints without crashing.
    dialogs        N4-4  sketch: our own dialog window appears and a close
                         or Escape key returns to the program.

Not covered: the visual look of widgets and fonts, and native Linux dialogs
(there are none; N4-4 must choose between an own window and `zenity`).
"""

import ctypes
import ctypes.util
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time

for stream in (sys.stdout, sys.stderr):
    reconfigure = getattr(stream, "reconfigure", None)
    if reconfigure is not None:
        reconfigure(encoding="utf-8", errors="replace")

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

# X11 constants (X.h / Xproto.h).
KEY_PRESS = 2
KEY_RELEASE = 3
BUTTON_PRESS = 4
BUTTON_RELEASE = 5
CLIENT_MESSAGE = 33
Z_PIXMAP = 2
IS_VIEWABLE = 2
REVERT_TO_PARENT = 2
ALL_PLANES = ~0


class XClientMessageEvent(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
    ]


class XKeyEvent(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("root", ctypes.c_ulong),
        ("subwindow", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("x_root", ctypes.c_int),
        ("y_root", ctypes.c_int),
        ("state", ctypes.c_uint),
        ("keycode", ctypes.c_uint),
        ("same_screen", ctypes.c_int),
    ]


class XButtonEvent(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("root", ctypes.c_ulong),
        ("subwindow", ctypes.c_ulong),
        ("time", ctypes.c_ulong),
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("x_root", ctypes.c_int),
        ("y_root", ctypes.c_int),
        ("state", ctypes.c_uint),
        ("button", ctypes.c_uint),
        ("same_screen", ctypes.c_int),
    ]


class XEvent(ctypes.Union):
    _fields_ = [
        ("type", ctypes.c_int),
        ("xclient", XClientMessageEvent),
        ("xkey", XKeyEvent),
        ("xbutton", XButtonEvent),
        ("pad", ctypes.c_long * 24),
    ]


class XWindowAttributes(ctypes.Structure):
    # Only the leading fields are read; the tail is padding so Xlib can write
    # the whole struct.
    _fields_ = [
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("border_width", ctypes.c_int),
        ("depth", ctypes.c_int),
        ("visual", ctypes.c_void_p),
        ("root", ctypes.c_ulong),
        ("class_", ctypes.c_int),
        ("bit_gravity", ctypes.c_int),
        ("win_gravity", ctypes.c_int),
        ("backing_store", ctypes.c_int),
        ("backing_planes", ctypes.c_ulong),
        ("backing_pixel", ctypes.c_ulong),
        ("save_under", ctypes.c_int),
        ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int),
        ("map_state", ctypes.c_int),
        ("tail", ctypes.c_byte * 512),
    ]


ERROR_HANDLER = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)


class X11:
    """A thin wrapper over the libX11 calls the driver needs."""

    def __init__(self, name=None):
        name = name or os.environ.get("DISPLAY", "")
        if not name:
            sys.exit(
                "x11check: DISPLAY is not set; start a headless server first:\n"
                "  Xvfb :99 -screen 0 800x600x24 &\n"
                "  DISPLAY=:99 python tests/app/x11check.py"
            )
        self.lib = ctypes.CDLL(ctypes.util.find_library("X11") or "libX11.so.6")
        self._declare()
        self.display = self.lib.XOpenDisplay(name.encode())
        if not self.display:
            sys.exit(f"x11check: cannot open X display {name!r}")
        # Ignore BadWindow/BadMatch from a window that closed under us.
        self._error_handler = ERROR_HANDLER(lambda _d, _e: 0)
        self.lib.XSetErrorHandler(self._error_handler)
        self.root = self.lib.XDefaultRootWindow(self.display)

    def _declare(self):
        L = self.lib
        L.XOpenDisplay.restype = ctypes.c_void_p
        L.XOpenDisplay.argtypes = [ctypes.c_char_p]
        L.XDefaultRootWindow.restype = ctypes.c_ulong
        L.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        L.XSetErrorHandler.restype = ctypes.c_void_p
        L.XSetErrorHandler.argtypes = [ERROR_HANDLER]
        L.XFlush.argtypes = [ctypes.c_void_p]
        L.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        L.XFree.argtypes = [ctypes.c_void_p]
        L.XQueryTree.restype = ctypes.c_int
        L.XQueryTree.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.POINTER(ctypes.c_ulong),
            ctypes.POINTER(ctypes.c_ulong),
            ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)),
            ctypes.POINTER(ctypes.c_uint),
        ]
        L.XFetchName.restype = ctypes.c_int
        L.XFetchName.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.POINTER(ctypes.c_char_p),
        ]
        L.XInternAtom.restype = ctypes.c_ulong
        L.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        L.XSendEvent.restype = ctypes.c_int
        L.XSendEvent.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_long,
            ctypes.POINTER(XEvent),
        ]
        L.XGetWindowAttributes.restype = ctypes.c_int
        L.XGetWindowAttributes.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.POINTER(XWindowAttributes),
        ]
        L.XStringToKeysym.restype = ctypes.c_ulong
        L.XStringToKeysym.argtypes = [ctypes.c_char_p]
        L.XKeysymToKeycode.restype = ctypes.c_uint
        L.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        L.XSetInputFocus.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_ulong,
        ]
        L.XGetImage.restype = ctypes.c_void_p
        L.XGetImage.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_uint,
            ctypes.c_uint,
            ctypes.c_ulong,
            ctypes.c_int,
        ]
        L.XGetPixel.restype = ctypes.c_ulong
        L.XGetPixel.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]

    # -- windows ---------------------------------------------------------

    def title(self, window):
        name = ctypes.c_char_p()
        if not self.lib.XFetchName(self.display, window, ctypes.byref(name)):
            return None
        if not name.value:
            return None
        text = name.value.decode("utf-8", "replace")
        self.lib.XFree(name)
        return text

    def toplevel_windows(self):
        """Every window under the root, breadth first (the X11 tree is flat
        for our own windows; this also sees dialogs)."""
        out = []
        queue = [self.root]
        while queue:
            parent = queue.pop(0)
            root_ret = ctypes.c_ulong()
            parent_ret = ctypes.c_ulong()
            children = ctypes.POINTER(ctypes.c_ulong)()
            count = ctypes.c_uint()
            ok = self.lib.XQueryTree(
                self.display,
                parent,
                ctypes.byref(root_ret),
                ctypes.byref(parent_ret),
                ctypes.byref(children),
                ctypes.byref(count),
            )
            if not ok:
                continue
            for i in range(count.value):
                window = children[i]
                if window != parent:
                    out.append(window)
                    queue.append(window)
            if children:
                self.lib.XFree(children)
        return out

    def viewable(self, window):
        attributes = XWindowAttributes()
        if not self.lib.XGetWindowAttributes(
            self.display, window, ctypes.byref(attributes)
        ):
            return False
        return attributes.map_state == IS_VIEWABLE

    def wait_window(self, title, timeout=10.0, other_than=()):
        """A viewable window whose title contains `title`."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            for window in self.toplevel_windows():
                if window in other_than:
                    continue
                name = self.title(window)
                if name and title in name and self.viewable(window):
                    return window
            time.sleep(0.05)
        return None

    # -- input and events ------------------------------------------------

    def _send(self, window, event):
        self.lib.XSendEvent(self.display, window, 0, 0, ctypes.byref(event))
        self.lib.XSync(self.display, 0)

    def close_window(self, window):
        """Send the WM_DELETE_WINDOW client message, the same request a
        window manager sends when the user closes the window."""
        event = XEvent()
        event.xclient.type = CLIENT_MESSAGE
        event.xclient.window = window
        event.xclient.message_type = self.lib.XInternAtom(
            self.display, b"WM_PROTOCOLS", 0
        )
        event.xclient.format = 32
        event.xclient.data[0] = self.lib.XInternAtom(
            self.display, b"WM_DELETE_WINDOW", 0
        )
        event.xclient.data[1] = 0
        self._send(window, event)

    def click(self, window, x, y, button=1):
        for kind in (BUTTON_PRESS, BUTTON_RELEASE):
            event = XEvent()
            event.xbutton.type = kind
            event.xbutton.window = window
            event.xbutton.root = self.root
            event.xbutton.x = x
            event.xbutton.y = y
            event.xbutton.x_root = x
            event.xbutton.y_root = y
            event.xbutton.button = button
            event.xbutton.same_screen = 1
            self._send(window, event)

    def key(self, window, keysym_name):
        keysym = self.lib.XStringToKeysym(keysym_name.encode())
        keycode = self.lib.XKeysymToKeycode(self.display, keysym)
        if not keycode:
            raise RuntimeError(f"no keycode for {keysym_name!r} on this display")
        self.lib.XSetInputFocus(self.display, window, REVERT_TO_PARENT, 0)
        for kind in (KEY_PRESS, KEY_RELEASE):
            event = XEvent()
            event.xkey.type = kind
            event.xkey.window = window
            event.xkey.root = self.root
            event.xkey.keycode = keycode
            event.xkey.same_screen = 1
            self._send(window, event)

    # -- pixels ----------------------------------------------------------

    def pixel(self, window, x, y):
        """The RGB value of one pixel, or None when the read fails."""
        image = self.lib.XGetImage(
            self.display, window, x, y, 1, 1, ALL_PLANES, Z_PIXMAP
        )
        if not image:
            return None
        return self.lib.XGetPixel(image, 0, 0)


class Probe:
    """A compiled probe: its build, its process and its stdout lines."""

    def __init__(self, binary, script, files=(), display=None):
        self.script = script
        self.dir = tempfile.mkdtemp(prefix="akk-x11check-")
        self.source = os.path.join(self.dir, script)
        shutil.copyfile(os.path.join(HERE, script), self.source)
        for extra in files:
            shutil.copyfile(os.path.join(HERE, extra), os.path.join(self.dir, extra))
        built = subprocess.run(
            [binary, "build", self.source],
            cwd=self.dir,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if built.returncode != 0:
            raise RuntimeError(
                f"akk build {script} failed ({built.returncode}): "
                f"{built.stderr.strip()}"
            )
        exe = ""
        for line in built.stdout.splitlines():
            if line.strip():
                exe = line.strip()
        if not exe:
            raise RuntimeError(f"akk build {script} printed no executable path")
        env = dict(os.environ)
        env["DISPLAY"] = display or os.environ.get("DISPLAY", "")
        self.proc = subprocess.Popen(
            [exe],
            cwd=self.dir,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=env,
        )
        self.lines = []
        self.stderr = []
        self._cond = threading.Condition()
        self._readers = [
            threading.Thread(target=self._read, args=(self.proc.stdout, self.lines), daemon=True),
            threading.Thread(target=self._read, args=(self.proc.stderr, self.stderr), daemon=True),
        ]
        for reader in self._readers:
            reader.start()

    def _read(self, stream, sink):
        for line in stream:
            with self._cond:
                sink.append(line.rstrip("\r\n"))
                self._cond.notify_all()

    def wait_line(self, text, timeout=10.0):
        """True once a stdout line equal to `text` has been printed."""
        deadline = time.monotonic() + timeout
        with self._cond:
            while True:
                if text in self.lines:
                    return True
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    return False
                self._cond.wait(remaining)

    def wait_exit(self, timeout=10.0):
        try:
            return self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            return None

    def stop(self):
        if self.proc.poll() is None:
            self.proc.kill()
            self.proc.wait()
        for reader in self._readers:
            reader.join(timeout=1.0)


class Failure(Exception):
    pass


def need(condition, message):
    if not condition:
        raise Failure(message)


def open_window(x11, probe, title, timeout=10.0):
    window = x11.wait_window(title, timeout=timeout)
    need(window is not None, f"no viewable window titled {title!r}")
    return window


def finish_probe(probe, expected_last="done", timeout=10.0):
    code = probe.wait_exit(timeout)
    need(code == 0, f"program exit {code}, stderr {probe.stderr!r}, stdout {probe.lines!r}")
    need(probe.lines and probe.lines[-1] == expected_last,
         f"last stdout line {probe.lines[-1:]!r}, expected {expected_last!r}")


# -- checks ---------------------------------------------------------------


def check_window_close(x11, akk):
    """N4-1: a window appears and closes on WM_DELETE_WINDOW."""
    probe = Probe(akk, "probe_app.akk")
    try:
        window = open_window(x11, probe, "Akkhara App probe")
        x11.close_window(window)
        finish_probe(probe)
    finally:
        probe.stop()


def check_app_click(x11, akk):
    """N4-2: the button is painted, and a click runs the callback.

    The click coordinates assume the X11 runtime lays widgets out with the
    same rects as the Windows one: button at (20, 60), about 100x28.
    """
    probe = Probe(akk, "probe_app.akk")
    try:
        window = open_window(x11, probe, "Akkhara App probe")
        # Let the first Expose draw the widgets.
        time.sleep(0.3)
        body = x11.pixel(window, 60, 74)
        background = x11.pixel(window, 280, 160)
        need(body is not None and background is not None,
             "XGetImage failed on the window")
        need(body != background,
             f"button pixel {body:#x} equals background {background:#x}; "
             "the button was not painted")
        x11.click(window, 60, 74)
        need(probe.wait_line("clicked", timeout=5.0),
             f"callback did not print `clicked`: {probe.lines!r}")
        renamed = x11.wait_window("Akkhara App clicked", timeout=3.0, other_than=())
        need(renamed is not None, "title did not change to `Akkhara App clicked`")
        x11.close_window(renamed)
        finish_probe(probe)
    finally:
        probe.stop()


def check_values(x11, akk):
    """N4-2: input/textarea/checkbox get/set (stdout only).

    `probe_values.akk` closes its own window before `run`, so the driver only
    checks that the program runs to `done` with the right lines.
    """
    probe = Probe(akk, "probe_values.akk")
    try:
        finish_probe(probe)
        need(probe.lines[:3] == ["Aung", "42", "False"],
             f"value lines were {probe.lines[:3]!r}")
    finally:
        probe.stop()


def check_lists_table(x11, akk):
    """N4-3: choice/listbox/table get/set/items (stdout only)."""
    for script, title in (
        ("probe_lists.akk", "Akkhara App lists"),
        ("probe_table.akk", "Akkhara App table"),
    ):
        probe = Probe(akk, script)
        try:
            window = open_window(x11, probe, title)
            x11.close_window(window)
            finish_probe(probe)
        finally:
            probe.stop()


def check_events(x11, akk):
    """N4-5: on_key via key events and every via the 3000 ms timer."""
    probe = Probe(akk, "probe_events.akk")
    try:
        window = open_window(x11, probe, "Akkhara App events")
        need(probe.wait_line("tick", timeout=6.0),
             f"timer callback did not print `tick`: {probe.lines!r}")
        x11.key(window, "a")
        need(probe.wait_line("a", timeout=5.0),
             f"key `a` did not run its callback: {probe.lines!r}")
        x11.key(window, "Return")
        need(probe.wait_line("enter", timeout=5.0),
             f"Enter did not run its callback: {probe.lines!r}")
        x11.close_window(window)
        finish_probe(probe)
    finally:
        probe.stop()


def check_canvas(x11, akk):
    """N4-5: the canvas paints the red rect and a different background."""
    probe = Probe(akk, "probe_canvas.akk")
    try:
        window = open_window(x11, probe, "Akkhara App canvas")
        # The canvas is at (20, 20); the red rect is (10, 10, 60, 30) inside
        # it. Give the first expose a moment to run.
        time.sleep(0.3)
        inside = x11.pixel(window, 20 + 10 + 5, 20 + 10 + 5)
        outside = x11.pixel(window, 2, 2)
        need(inside is not None and outside is not None,
             "XGetImage failed on the canvas window")
        need(inside != outside,
             f"rect pixel {inside:#x} equals background {outside:#x}; nothing was drawn")
        x11.close_window(window)
        finish_probe(probe)
    finally:
        probe.stop()


def check_dialogs(x11, akk):
    """N4-4 sketch: our own dialog window appears and Escape closes it.

    The Windows probe expects OK, Yes and a cancelled file chooser. What a
    Linux dialog looks like (own window or `zenity`) is still open, so this
    check only proves that the message window opens and that a key/close
    returns to the program.
    """
    probe = Probe(akk, "probe_dialogs.akk")
    try:
        dialog = x11.wait_window("Akkhara", timeout=10.0)
        need(dialog is not None, "no dialog window appeared")
        x11.key(dialog, "Escape")
        x11.close_window(dialog)
        need(probe.wait_line("after message", timeout=5.0) or probe.wait_exit(1.0) is not None,
             f"program did not continue after the message dialog: {probe.lines!r}")
    finally:
        probe.stop()


CHECKS = {
    "window_close": check_window_close,
    "app_click": check_app_click,
}

# Written, but waiting for a later step: a run reports them as skipped. The
# step in front of each name is the one that makes it pass.
PENDING = {
    "values": (check_values, "N4-2b"),
    "lists_table": (check_lists_table, "N4-3"),
    "dialogs": (check_dialogs, "N4-4"),
    "events": (check_events, "N4-5"),
    "canvas": (check_canvas, "N4-5"),
}


def main(argv):
    if "-h" in argv or "--help" in argv:
        print("usage: x11check.py [check ...]")
        print("checks:", ", ".join(CHECKS))
        return 0
    if not os.environ.get("DISPLAY"):
        sys.exit(
            "x11check: DISPLAY is not set; start a headless server first:\n"
            "  Xvfb :99 -screen 0 800x600x24 &\n"
            "  DISPLAY=:99 python tests/app/x11check.py"
        )
    akk = os.environ.get("AKK")
    if not akk:
        for name in ("akk", "akk.exe"):
            candidate = os.path.join(ROOT, "target", "debug", name)
            if os.path.exists(candidate):
                akk = candidate
                break
        else:
            sys.exit("x11check: no akk binary; run `cargo build` or set AKK=/path/to/akk")
    wanted = [a for a in argv if not a.startswith("-")]
    names = wanted or list(CHECKS)
    every = list(CHECKS) + list(PENDING)
    for name in names:
        if name not in every:
            sys.exit(f"x11check: unknown check {name!r}; choose from {', '.join(every)}")
    x11 = X11()
    failed = 0
    ran = 0
    for name in names:
        if name in PENDING:
            print(f"skip {name}: needs {PENDING[name][1]}")
            continue
        ran += 1
        try:
            CHECKS[name](x11, akk)
            print(f"ok   {name}")
        except Failure as failure:
            failed += 1
            print(f"FAIL {name}: {failure}")
        except Exception as error:  # noqa: BLE001 - a driver reports every failure
            failed += 1
            print(f"FAIL {name}: {type(error).__name__}: {error}")
    print(f"{ran - failed}/{ran} checks passed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
