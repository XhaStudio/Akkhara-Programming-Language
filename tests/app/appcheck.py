#!/usr/bin/env python3
"""The compiled `App` (step 6): build the probe, then click its button.

`probe_app.akk` opens one window with a label and a button whose callback
prints `clicked`; `App.run` blocks until the window closes, and the line
after it prints `done`. This driver never touches the mouse or the keyboard:
it finds the window (`FindWindowW`), finds the `BUTTON` control inside it
(`FindWindowExW`), asks the system for the control's id (`GetDlgCtrlID`)
and posts the `WM_COMMAND` a real click would post (`PostMessageW`). The
window procedure answers it with `native_app_click`, which calls the
compiled callback; then the driver posts `WM_CLOSE`, so `run` returns and
the program reaches `done` and exits 0.

That is the whole gate, and it is headless apart from the window showing
for a moment: the message is the system's own, the callback is reached
through the compiled dispatch chain, and the loop is the real one.

Not part of `cargo test`: it builds a native executable and needs a
desktop session (a real window is created):

    cargo build
    python tests/app/appcheck.py       # or: AKK=path/to/akk python ...

Exit status is 0 when every check passes, 1 otherwise. Windows only: the
`App` library is `user32`'s, and `akk build` refuses it elsewhere.
"""

import ctypes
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

# The class `runtime::app` registers, and the two messages a click and a
# close send (`user32`'s own numbers).
WINDOW_CLASS = "AkkharaAppWindow"
WM_COMMAND = 0x0111
WM_CLOSE = 0x0010
# A system dialog's window class, and the answer ids `MessageBoxW` and the
# file chooser take in `WM_COMMAND`.
DIALOG_CLASS = "#32770"
DIALOG_TITLE = "Akkhara App"
IDOK = 1
IDCANCEL = 2
IDYES = 6
# `BM_CLICK`: what a real press of a dialog's button sends.
BM_CLICK = 0x00F5


def akk_binary():
    named = os.environ.get("AKK")
    if named:
        return named
    for name in ("akk.exe", "akk"):
        path = os.path.join(ROOT, "target", "debug", name)
        if os.path.exists(path):
            return path
    sys.exit(
        "appcheck: no akk binary found in target/debug; run `cargo build` "
        "or set AKK=/path/to/akk"
    )


def user32():
    library = ctypes.WinDLL("user32", use_last_error=True)
    library.FindWindowW.restype = ctypes.c_void_p
    library.FindWindowW.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p]
    library.FindWindowExW.restype = ctypes.c_void_p
    library.FindWindowExW.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_wchar_p,
        ctypes.c_wchar_p,
    ]
    library.GetDlgCtrlID.restype = ctypes.c_int
    library.GetDlgCtrlID.argtypes = [ctypes.c_void_p]
    library.PostMessageW.restype = ctypes.c_bool
    library.PostMessageW.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_size_t,
        ctypes.c_ssize_t,
    ]
    library.GetWindowTextW.restype = ctypes.c_int
    library.GetWindowTextW.argtypes = [
        ctypes.c_void_p,
        ctypes.c_void_p,
        ctypes.c_int,
    ]
    return library


class Probe:
    """The compiled probe: its build, its process and its two streams."""

    def __init__(self, binary, script="probe_app.akk", files=()):
        self.script = script
        self.dir = tempfile.mkdtemp(prefix="akk-appcheck-")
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
            shutil.rmtree(self.dir, ignore_errors=True)
            sys.exit(
                "appcheck: `akk build %s` failed:\n%s"
                % (script, built.stderr or built.stdout)
            )
        self.executable = os.path.splitext(self.source)[0]
        if os.path.exists(self.executable + ".exe"):
            self.executable += ".exe"
        self.lines = []
        self.errors = []
        self.process = subprocess.Popen(
            [self.executable],
            cwd=self.dir,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )
        threading.Thread(
            target=self._pump, args=(self.process.stdout, self.lines), daemon=True
        ).start()
        threading.Thread(
            target=self._pump, args=(self.process.stderr, self.errors), daemon=True
        ).start()

    @staticmethod
    def _pump(stream, sink):
        try:
            for line in stream:
                sink.append(line.rstrip("\n"))
        except ValueError:
            pass

    def wait_for(self, wanted, sink, seconds):
        deadline = time.time() + seconds
        while time.time() < deadline:
            if wanted in sink:
                return True
            if self.process.poll() is not None:
                return wanted in sink
            time.sleep(0.02)
        return False

    def stop(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=10)
        shutil.rmtree(self.dir, ignore_errors=True)


def values_check(binary):
    """Build and run the value probe: text, numbers, a checkbox, geometry.

    No window has to be found or clicked here. The probe writes and reads its
    own widgets, closes the window before `run`, and prints the three values
    and `done`; the queued `WM_CLOSE` ends the loop at once. The expected
    lines are what `src/runtime/app.rs` writes: text as it stands, an int
    written as its digits, and a checkbox as `True`/`False`.
    """
    folder = tempfile.mkdtemp(prefix="akk-appvalues-")
    failures = []
    try:
        source = os.path.join(folder, "probe_values.akk")
        shutil.copyfile(os.path.join(HERE, "probe_values.akk"), source)
        built = subprocess.run(
            [binary, "build", source],
            cwd=folder,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if built.returncode != 0:
            return [
                "`akk build probe_values.akk` failed:\n%s"
                % (built.stderr or built.stdout)
            ]
        executable = os.path.splitext(source)[0]
        if os.path.exists(executable + ".exe"):
            executable += ".exe"
        ran = subprocess.run(
            [executable],
            cwd=folder,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=30,
        )
        lines = ran.stdout.splitlines()
        expected = ["Aung", "42", "False", "done"]
        if lines != expected:
            failures.append("stdout %r, expected %r" % (lines, expected))
        if ran.returncode != 0:
            failures.append("the value probe exited %d" % ran.returncode)
        if ran.stderr:
            failures.append("stderr %r, expected nothing" % (ran.stderr,))
    except subprocess.TimeoutExpired:
        failures.append("the value probe did not exit")
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    return failures


def windows_check(binary):
    """Step 8J-2: two windows in one program, each with its own handle.

    `probe_windows.akk` opens two windows; `App.run(w1)` shows both and drives
    the first. A click on the second window's button does nothing while the
    first is active; closing the first returns from `run(w1)` while the second
    stays open, and `run(w2)` then drives the second window's button and
    returns when it closes.
    """
    failures = []
    probe = Probe(binary, "probe_windows.akk")
    library = user32()
    try:
        first = second = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            first = library.FindWindowW(WINDOW_CLASS, "Akkhara App one")
            second = library.FindWindowW(WINDOW_CLASS, "Akkhara App two")
            if first and second:
                break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not first:
            failures.append("the first window did not open")
        if not second:
            failures.append("the second window did not open")
        if first and second:
            one = library.FindWindowExW(first, None, "BUTTON", "One")
            two = library.FindWindowExW(second, None, "BUTTON", "Two")
            if not one:
                failures.append("the first window has no `One` button")
            if not two:
                failures.append("the second window has no `Two` button")
            if one:
                control = library.GetDlgCtrlID(one)
                library.PostMessageW(first, WM_COMMAND, control & 0xFFFF, one)
                if not probe.wait_for("one", probe.lines, 10.0):
                    failures.append(
                        "the first window's callback did not run (stdout %r, stderr %r)"
                        % (probe.lines, probe.errors)
                    )
            if two:
                control = library.GetDlgCtrlID(two)
                library.PostMessageW(second, WM_COMMAND, control & 0xFFFF, two)
                time.sleep(0.5)
                if "two" in probe.lines:
                    failures.append(
                        "the second window's callback ran while the first window was active"
                    )
            if not library.PostMessageW(first, WM_CLOSE, 0, 0):
                failures.append("the system took no `WM_CLOSE` for the first window")
        if not probe.wait_for("one done", probe.lines, 10.0):
            failures.append(
                "`App.run` on the first window did not return (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        still = library.FindWindowW(WINDOW_CLASS, "Akkhara App two")
        if not still:
            failures.append("the second window disappeared when the first closed")
        else:
            two = library.FindWindowExW(still, None, "BUTTON", "Two")
            if two:
                control = library.GetDlgCtrlID(two)
                if not library.PostMessageW(still, WM_COMMAND, control & 0xFFFF, two):
                    failures.append("the system took no second `WM_COMMAND`")
                if not probe.wait_for("two", probe.lines, 10.0):
                    failures.append(
                        "the second window's callback did not run in its own `App.run` (stdout %r)"
                        % (probe.lines,)
                    )
            if not library.PostMessageW(still, WM_CLOSE, 0, 0):
                failures.append("the system took no `WM_CLOSE` for the second window")
        try:
            code = probe.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the program did not exit after the second `WM_CLOSE`")
        elif code != 0:
            failures.append("the program exited %d, expected 0" % code)
        expected = ["one", "one done", "two", "done"]
        if probe.lines != expected:
            failures.append("stdout %r, expected %r" % (probe.lines, expected))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    return failures


def limit_check(binary):
    """Step 8J-2's limit: the 17th window is refused at run time."""
    folder = tempfile.mkdtemp(prefix="akk-applimit-")
    failures = []
    try:
        source = os.path.join(folder, "probe_window_limit.akk")
        shutil.copyfile(os.path.join(HERE, "probe_window_limit.akk"), source)
        built = subprocess.run(
            [binary, "build", source],
            cwd=folder,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if built.returncode != 0:
            return [
                "`akk build probe_window_limit.akk` failed:\n%s"
                % (built.stderr or built.stdout)
            ]
        executable = os.path.splitext(source)[0]
        if os.path.exists(executable + ".exe"):
            executable += ".exe"
        ran = subprocess.run(
            [executable],
            cwd=folder,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=30,
        )
        output = ran.stdout + ran.stderr
        if ran.returncode != 1:
            failures.append("the limit probe exited %d, expected 1" % ran.returncode)
        if "16 ခုထက်" not in output:
            failures.append(
                "the limit probe did not print the window limit sentence (output %r)"
                % (output,)
            )
    except subprocess.TimeoutExpired:
        failures.append("the limit probe did not exit")
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    return failures


def dialogs_check(binary):
    """Step 8K-1: `App.message`, `App.ask` and `App.pick_file`.

    Each call opens a system dialog (`#32770`, titled `Akkhara App`); the
    driver posts the dialog's own answer message beside the window, so no
    mouse or keyboard is needed: OK for the message, Yes for the question and
    Cancel for the file chooser.
    """
    failures = []
    probe = Probe(binary, "probe_dialogs.akk")
    library = user32()
    try:
        def answer(commands, label):
            # A dialog's button is a `Button` child with the answer's id;
            # posting `BM_CLICK` to it is a real press (`WM_COMMAND` posted
            # to the dialog itself without `lParam` is ignored). A message
            # box's single OK button carries id 2 on Windows, the same as
            # Cancel, so the message accepts either id.
            deadline = time.time() + 20.0
            while time.time() < deadline:
                dialog = library.FindWindowW(DIALOG_CLASS, DIALOG_TITLE)
                if dialog:
                    child = library.FindWindowExW(dialog, None, "Button", None)
                    while child:
                        if library.GetDlgCtrlID(child) in commands:
                            if library.PostMessageW(child, BM_CLICK, 0, 0):
                                return True
                        child = library.FindWindowExW(dialog, child, "Button", None)
                if probe.process.poll() is not None:
                    break
                time.sleep(0.05)
            failures.append(
                "%s: the dialog did not appear (stdout %r, stderr %r)"
                % (label, probe.lines, probe.errors)
            )
            return False
        if answer((IDOK, IDCANCEL), "message"):
            if not probe.wait_for("after message", probe.lines, 10.0):
                failures.append(
                    "`App.message` did not return after OK (stdout %r, stderr %r)"
                    % (probe.lines, probe.errors)
                )
        if answer((IDYES,), "ask"):
            if not probe.wait_for("True", probe.lines, 10.0):
                failures.append(
                    "`App.ask` did not answer True for Yes (stdout %r, stderr %r)"
                    % (probe.lines, probe.errors)
                )
        answer((IDCANCEL,), "pick_file")
        try:
            code = probe.process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the dialog probe did not exit")
        elif code != 0:
            failures.append(
                "the dialog probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        expected = ["after message", "True", "", "done"]
        if probe.lines != expected:
            failures.append("stdout %r, expected %r" % (probe.lines, expected))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    return failures


def lists_check(binary):
    """Step 8K-2: `App.choice`, `App.listbox`, `App.items`, `App.set_items`.

    `probe_lists.akk` prints its `get`/`items` values before `run`; once the
    window is open the driver checks that the real `ComboBox` and `ListBox`
    controls exist under it, then posts `WM_CLOSE` so `run` returns.
    """
    failures = []
    probe = Probe(binary, "probe_lists.akk")
    library = user32()
    try:
        window = combo = box = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, "Akkhara App lists")
            if window:
                # The window exists before its widgets are made; wait for both.
                combo = library.FindWindowExW(window, None, "ComboBox", None)
                box = library.FindWindowExW(window, None, "ListBox", None)
                if combo and box:
                    break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the lists window did not open (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        else:
            if not combo:
                failures.append("the window has no `ComboBox` control")
            if not box:
                failures.append("the window has no `ListBox` control")
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no `WM_CLOSE` for the lists window")
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the lists probe did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append(
                "the lists probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        expected = [
            "",
            "Green",
            '["Red", "Green", "Blue"]',
            "Tue",
            "Tue",
            '["A", "Tue", "C"]',
            "",
            "",
            "done",
        ]
        if probe.lines != expected:
            failures.append("stdout %r, expected %r" % (probe.lines, expected))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    failures.extend(lists_error_check(binary))
    return failures


def lists_error_check(binary):
    """Step 8K-2 refusals: a missing item and an empty choice are `E122`."""
    failures = []
    for script, word in (
        ("probe_lists_bad_item.akk", "item"),
        ("probe_choice_empty.akk", "choice"),
    ):
        folder = tempfile.mkdtemp(prefix="akk-applists-")
        try:
            source = os.path.join(folder, script)
            shutil.copyfile(os.path.join(HERE, script), source)
            built = subprocess.run(
                [binary, "build", source],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "`akk build %s` failed:\n%s"
                    % (script, built.stderr or built.stdout)
                )
                continue
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            output = ran.stdout + ran.stderr
            if ran.returncode != 1:
                failures.append(
                    "%s exited %d, expected 1 (output %r)"
                    % (script, ran.returncode, output)
                )
            if "E122" not in output or word not in output:
                failures.append(
                    "%s did not print the E122 sentence (output %r)"
                    % (script, output)
                )
        except subprocess.TimeoutExpired:
            failures.append("%s did not exit" % script)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
    return failures


def table_check(binary):
    """Step 8K-3: `App.table`, `App.cell`, `App.set_cell`, and table
    `get`/`set`/`items`/`set_items`.

    `probe_table.akk` prints its values before `run`; once the window is open
    the driver checks that a real `ListBox` control exists under it, then
    posts `WM_CLOSE` so `run` returns.
    """
    failures = []
    probe = Probe(binary, "probe_table.akk")
    library = user32()
    try:
        window = box = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, "Akkhara App table")
            if window:
                # The window exists before its widgets are made; wait for the box.
                box = library.FindWindowExW(window, None, "ListBox", None)
                if box:
                    break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the table window did not open (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        else:
            if not box:
                failures.append("the table window has no `ListBox` control")
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no `WM_CLOSE` for the table window")
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the table probe did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append(
                "the table probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        expected = [
            "Ada",
            "20",
            "[]",
            '["Grace", "Code", "20"]',
            "85",
            '[["A", "B"], ["C", "D"]]',
            '["C", "D"]',
            "[]",
            "done",
        ]
        if probe.lines != expected:
            failures.append("stdout %r, expected %r" % (probe.lines, expected))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    failures.extend(table_error_check(binary))
    return failures


def table_error_check(binary):
    """Step 8K-3 refusals: bad cell, bad row and a non-table widget are E122."""
    failures = []
    for script in (
        "probe_table_bad_cell.akk",
        "probe_table_bad_row.akk",
        "probe_table_not_table.akk",
    ):
        folder = tempfile.mkdtemp(prefix="akk-apptable-")
        try:
            source = os.path.join(folder, script)
            shutil.copyfile(os.path.join(HERE, script), source)
            built = subprocess.run(
                [binary, "build", source],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "`akk build %s` failed:\n%s"
                    % (script, built.stderr or built.stdout)
                )
                continue
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            output = ran.stdout + ran.stderr
            if ran.returncode != 1:
                failures.append(
                    "%s exited %d, expected 1 (output %r)"
                    % (script, ran.returncode, output)
                )
            if "E122" not in output:
                failures.append(
                    "%s did not print an E122 sentence (output %r)"
                    % (script, output)
                )
        except subprocess.TimeoutExpired:
            failures.append("%s did not exit" % script)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
    return failures


def canvas_check(binary):
    """Step 8K-4: `App.canvas` and the four drawing calls, plus `clear`.

    `probe_canvas.akk` draws a rectangle, a circle, a line and a text; the
    driver waits for the window and its canvas child window, gives the paint
    a moment, then closes the window. A crash while painting shows as a wrong
    exit code. `probe_canvas_clear.akk` draws, clears and closes before `run`.
    """
    failures = []
    probe = Probe(binary, "probe_canvas.akk")
    library = user32()
    try:
        window = child = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, "Akkhara App canvas")
            if window:
                child = library.FindWindowExW(window, None, WINDOW_CLASS, None)
                if child:
                    break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the canvas window did not open (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        else:
            if not child:
                failures.append("the canvas window has no canvas child window")
            time.sleep(0.5)
            if probe.process.poll() is not None:
                failures.append(
                    "the canvas probe exited before WM_CLOSE (exit %d, stdout %r, stderr %r)"
                    % (probe.process.poll(), probe.lines, probe.errors)
                )
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no WM_CLOSE for the canvas window")
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the canvas probe did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append(
                "the canvas probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        if probe.lines != ["done"]:
            failures.append("stdout %r, expected ['done']" % (probe.lines,))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    folder = tempfile.mkdtemp(prefix="akk-appclear-")
    try:
        source = os.path.join(folder, "probe_canvas_clear.akk")
        shutil.copyfile(os.path.join(HERE, "probe_canvas_clear.akk"), source)
        built = subprocess.run(
            [binary, "build", source],
            cwd=folder,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if built.returncode != 0:
            failures.append(
                "`akk build probe_canvas_clear.akk` failed:\n%s"
                % (built.stderr or built.stdout)
            )
        else:
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            if ran.returncode != 0 or ran.stdout.splitlines() != ["done"] or ran.stderr:
                failures.append(
                    "probe_canvas_clear: exit %d, stdout %r, stderr %r"
                    % (ran.returncode, ran.stdout.splitlines(), ran.stderr)
                )
    except subprocess.TimeoutExpired:
        failures.append("probe_canvas_clear did not exit")
    finally:
        shutil.rmtree(folder, ignore_errors=True)
    failures.extend(graphics_error_check(binary))
    return failures


def image_check(binary):
    """Step 8K-4: `App.image` with `sample.png` (6 x 4), its size and GDI+.

    `probe_image.akk` shows the picture, reads its path with `get`, sets a new
    path text, resizes the widget and runs; the driver waits for the window
    and its image child window, lets it paint, then closes the window.
    """
    failures = []
    probe = Probe(binary, "probe_image.akk", files=("sample.png",))
    library = user32()
    try:
        window = child = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, "Akkhara App image")
            if window:
                child = library.FindWindowExW(window, None, WINDOW_CLASS, None)
                if child:
                    break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the image window did not open (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        else:
            if not child:
                failures.append("the image window has no image child window")
            time.sleep(0.5)
            if probe.process.poll() is not None:
                failures.append(
                    "the image probe exited before WM_CLOSE (exit %d, stdout %r, stderr %r)"
                    % (probe.process.poll(), probe.lines, probe.errors)
                )
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no WM_CLOSE for the image window")
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the image probe did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append(
                "the image probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        expected = ["sample.png", "other.png", "done"]
        if probe.lines != expected:
            failures.append("stdout %r, expected %r" % (probe.lines, expected))
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    return failures


def graphics_error_check(binary):
    """Step 8K-4 refusals: bad colour (E125), non-canvas draw, canvas
    `get`/`set`, and a missing picture are E122."""
    failures = []
    for script, marker in (
        ("probe_canvas_bad_color.akk", "E125"),
        ("probe_canvas_not_canvas.akk", "E122"),
        ("probe_canvas_get.akk", "E122"),
        ("probe_canvas_set.akk", "E122"),
        ("probe_image_missing.akk", "E122"),
    ):
        folder = tempfile.mkdtemp(prefix="akk-appgfx-")
        try:
            source = os.path.join(folder, script)
            shutil.copyfile(os.path.join(HERE, script), source)
            built = subprocess.run(
                [binary, "build", source],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "`akk build %s` failed:\n%s"
                    % (script, built.stderr or built.stdout)
                )
                continue
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            output = ran.stdout + ran.stderr
            if ran.returncode != 1:
                failures.append(
                    "%s exited %d, expected 1 (output %r)"
                    % (script, ran.returncode, output)
                )
            if marker not in output:
                failures.append(
                    "%s did not print %s (output %r)" % (script, marker, output)
                )
        except subprocess.TimeoutExpired:
            failures.append("%s did not exit" % script)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
    return failures


def closing_probe(binary, script, title, expected, child_class=None, files=()):
    """Build and run a probe, wait for its window (and one child of
    `child_class`), close it with `WM_CLOSE`, and compare stdout, stderr and
    the exit code with `expected` lines."""
    failures = []
    probe = Probe(binary, script, files=files)
    library = user32()
    try:
        window = child = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, title)
            if window:
                if child_class is None:
                    child = window
                    break
                child = library.FindWindowExW(window, None, child_class, None)
                if child:
                    break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "%s: the window did not open (stdout %r, stderr %r)"
                % (script, probe.lines, probe.errors)
            )
        else:
            if child_class is not None and not child:
                failures.append(
                    "%s: the window has no %r child window" % (script, child_class)
                )
            time.sleep(0.5)
            if probe.process.poll() is not None:
                failures.append(
                    "%s: exited before WM_CLOSE (exit %d, stdout %r, stderr %r)"
                    % (script, probe.process.poll(), probe.lines, probe.errors)
                )
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("%s: the system took no WM_CLOSE" % script)
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("%s: did not exit after `WM_CLOSE`" % script)
        elif code != 0:
            failures.append(
                "%s: exited %d, expected 0 (stdout %r, stderr %r)"
                % (script, code, probe.lines, probe.errors)
            )
        if probe.lines != expected:
            failures.append("%s: stdout %r, expected %r" % (script, probe.lines, expected))
        if probe.errors:
            failures.append("%s: stderr %r, expected nothing" % (script, probe.errors))
    finally:
        probe.stop()
    return failures


def number_check(binary):
    """Step 8K-5: `App.number` reads input boxes and text as int or float."""
    return closing_probe(
        binary,
        "probe_number.akk",
        "Akkhara App number",
        ["12", "-3.5", "0", "42", "5", "13", "-7.0", "done"],
        child_class="EDIT",
    )


def style_check(binary):
    """Step 8K-5: `App.color` and `App.font` on a label, input, button and
    canvas; the window closes cleanly after the repaint and `WM_CTLCOLOR*`."""
    return closing_probe(
        binary,
        "probe_style.akk",
        "Akkhara App style",
        ["styled"],
        child_class=WINDOW_CLASS,
    )


def style_error_check(binary):
    """Step 8K-5 refusals: a bad colour is E125; `App.number` on non-number
    text is E128, on a checkbox E126, and on a canvas E122."""
    failures = []
    for script, marker in (
        ("probe_style_bad_color.akk", "E125"),
        ("probe_number_bad_text.akk", "E128"),
        ("probe_number_checkbox.akk", "E126"),
        ("probe_number_canvas.akk", "E122"),
    ):
        folder = tempfile.mkdtemp(prefix="akk-appstyle-")
        try:
            source = os.path.join(folder, script)
            shutil.copyfile(os.path.join(HERE, script), source)
            built = subprocess.run(
                [binary, "build", source],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "`akk build %s` failed:\n%s"
                    % (script, built.stderr or built.stdout)
                )
                continue
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            output = ran.stdout + ran.stderr
            if ran.returncode != 1:
                failures.append(
                    "%s exited %d, expected 1 (output %r)"
                    % (script, ran.returncode, output)
                )
            if marker not in output:
                failures.append(
                    "%s did not print %s (output %r)" % (script, marker, output)
                )
        except subprocess.TimeoutExpired:
            failures.append("%s did not exit" % script)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
    return failures


def window_text(library, hwnd):
    """The text of a window or control, through `GetWindowTextW`."""
    buffer = ctypes.create_unicode_buffer(256)
    library.GetWindowTextW(hwnd, ctypes.cast(buffer, ctypes.c_void_p), 255)
    return buffer.value


def wait_line(probe, line, seconds=5.0):
    """Wait until the probe has printed `line`."""
    deadline = time.time() + seconds
    while time.time() < deadline:
        if line in probe.lines:
            return True
        if probe.process.poll() is not None:
            return line in probe.lines
        time.sleep(0.05)
    return line in probe.lines


def events_check(binary):
    """Step 8K-6: `App.on_key` and `App.every`. The probe's callbacks print
    `tick`, `a` and `enter`. The driver waits for the timer's line, posts
    `WM_KEYDOWN` for `A` and `Return`, then closes the window."""
    failures = []
    probe = Probe(binary, "probe_events.akk")
    library = user32()
    try:
        window = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, "Akkhara App events")
            if window:
                break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the events window did not open (stdout %r, stderr %r)"
                % (probe.lines, probe.errors)
            )
        else:
            label = library.FindWindowExW(window, None, "STATIC", None)
            if not label:
                failures.append("the events window has no `STATIC` label")

            def label_is(want):
                if not label:
                    return
                text = window_text(library, label)
                if text != want:
                    failures.append(
                        "the events label was %r, expected %r" % (text, want)
                    )

            if not wait_line(probe, "tick", 12.0):
                failures.append(
                    "the timer callback did not print 'tick' (stdout %r)"
                    % (probe.lines,)
                )
            else:
                label_is("tick")
            if not library.PostMessageW(window, 0x0100, 0x41, 0):
                failures.append("the system took no WM_KEYDOWN for A")
            elif not wait_line(probe, "a"):
                failures.append(
                    "the 'a' key callback did not print 'a' (stdout %r)"
                    % (probe.lines,)
                )
            else:
                label_is("a")
            if not library.PostMessageW(window, 0x0100, 0x0D, 0):
                failures.append("the system took no WM_KEYDOWN for Enter")
            elif not wait_line(probe, "enter"):
                failures.append(
                    "the Enter key callback did not print 'enter' (stdout %r)"
                    % (probe.lines,)
                )
            else:
                label_is("enter")
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no WM_CLOSE for the events window")
        try:
            code = probe.process.wait(timeout=15)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the events probe did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append(
                "the events probe exited %d, expected 0 (stdout %r, stderr %r)"
                % (code, probe.lines, probe.errors)
            )
        lines = probe.lines
        if not lines or lines[-1] != "done":
            failures.append("the events probe: stdout %r, expected it to end with 'done'" % (lines,))
        for first, second in (("tick", "a"), ("a", "enter")):
            if first in lines and second in lines and lines.index(first) > lines.index(second):
                failures.append(
                    "the events probe: %r came before %r (stdout %r)"
                    % (first, second, lines)
                )
        if probe.errors:
            failures.append("the events probe: stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()
    failures.extend(events_error_check(binary))
    return failures


def events_error_check(binary):
    """Step 8K-6 refusals: an unknown key name and a zero timer interval are
    both E124."""
    failures = []
    for script, marker in (
        ("probe_events_bad_key.akk", "E124"),
        ("probe_events_zero_ms.akk", "E124"),
    ):
        folder = tempfile.mkdtemp(prefix="akk-appevents-")
        try:
            source = os.path.join(folder, script)
            shutil.copyfile(os.path.join(HERE, script), source)
            built = subprocess.run(
                [binary, "build", source],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "`akk build %s` failed:\n%s"
                    % (script, built.stderr or built.stdout)
                )
                continue
            executable = os.path.splitext(source)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            ran = subprocess.run(
                [executable],
                cwd=folder,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=30,
            )
            output = ran.stdout + ran.stderr
            if ran.returncode != 1:
                failures.append(
                    "%s exited %d, expected 1 (output %r)"
                    % (script, ran.returncode, output)
                )
            if marker not in output:
                failures.append(
                    "%s did not print %s (output %r)" % (script, marker, output)
                )
        except subprocess.TimeoutExpired:
            failures.append("%s did not exit" % script)
        finally:
            shutil.rmtree(folder, ignore_errors=True)
    return failures


def run():
    if os.name != "nt":
        sys.exit(
            "appcheck: `App` windows are `user32`'s, so this check runs on "
            "Windows only (a build refuses the library here)"
        )
    probe = Probe(akk_binary())
    library = user32()
    failures = []
    try:
        # The window does not exist until `App.run` shows it.
        window = None
        deadline = time.time() + 20.0
        while time.time() < deadline:
            window = library.FindWindowW(WINDOW_CLASS, None)
            if window:
                break
            if probe.process.poll() is not None:
                break
            time.sleep(0.05)
        if not window:
            failures.append(
                "the program opened no window (%r)"
                % (WINDOW_CLASS,)
            )
        else:
            button = library.FindWindowExW(window, None, "BUTTON", None)
            if not button:
                failures.append("the window has no `BUTTON` control")
            else:
                control = library.GetDlgCtrlID(button)
                if control < 100:
                    failures.append(
                        "the button's id is %d, expected 100 or more"
                        % control
                    )
                if not library.PostMessageW(
                    window, WM_COMMAND, control & 0xFFFF, button
                ):
                    failures.append("the system took no `WM_COMMAND`")
                if not probe.wait_for("clicked", probe.lines, 10.0):
                    failures.append(
                        "the callback did not run (stdout %r, stderr %r)"
                        % (probe.lines, probe.errors)
                    )
                else:
                    label = library.FindWindowExW(window, None, "STATIC", None)
                    if not label:
                        failures.append("the window has no `STATIC` label")
                    else:
                        text = window_text(library, label)
                        if text != "clicked":
                            failures.append(
                                "the callback label was %r, expected 'clicked'" % text
                            )
                    title = window_text(library, window)
                    if title != "Akkhara App clicked":
                        failures.append(
                            "the callback title was %r, expected 'Akkhara App clicked'"
                            % title
                        )
            if not library.PostMessageW(window, WM_CLOSE, 0, 0):
                failures.append("the system took no `WM_CLOSE`")
        try:
            code = probe.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            code = None
        if code is None:
            failures.append("the program did not exit after `WM_CLOSE`")
        elif code != 0:
            failures.append("the program exited %d, expected 0" % code)
        if probe.lines != ["clicked", "done"]:
            failures.append(
                "stdout %r, expected ['clicked', 'done']" % (probe.lines,)
            )
        if probe.errors:
            failures.append("stderr %r, expected nothing" % (probe.errors,))
    finally:
        probe.stop()

    failures.extend(values_check(akk_binary()))
    failures.extend(windows_check(akk_binary()))
    failures.extend(limit_check(akk_binary()))
    failures.extend(dialogs_check(akk_binary()))
    failures.extend(lists_check(akk_binary()))
    failures.extend(table_check(akk_binary()))
    failures.extend(canvas_check(akk_binary()))
    failures.extend(image_check(akk_binary()))
    failures.extend(number_check(akk_binary()))
    failures.extend(style_check(akk_binary()))
    failures.extend(style_error_check(akk_binary()))
    failures.extend(events_check(akk_binary()))

    if failures:
        print("appcheck: %d check(s) failed:" % len(failures))
        for failure in failures:
            print("  - " + failure)
        return 1
    print(
        "appcheck: the windows opened, the callbacks ran, every check passed"
    )
    return 0


if __name__ == "__main__":
    sys.exit(run())
