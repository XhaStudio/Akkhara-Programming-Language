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
    return library


class Probe:
    """The compiled probe: its build, its process and its two streams."""

    def __init__(self, binary):
        self.dir = tempfile.mkdtemp(prefix="akk-appcheck-")
        self.source = os.path.join(self.dir, "probe_app.akk")
        shutil.copyfile(os.path.join(HERE, "probe_app.akk"), self.source)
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
                "appcheck: `akk build probe_app.akk` failed:\n%s"
                % (built.stderr or built.stdout)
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

    if failures:
        print("appcheck: %d check(s) failed:" % len(failures))
        for failure in failures:
            print("  - " + failure)
        return 1
    print("appcheck: the window opened, the button's callback ran, every check passed")
    return 0


if __name__ == "__main__":
    sys.exit(run())
