#!/usr/bin/env python3
"""The compiled `server`: build the probes, serve them over TCP, check the answers.

`probe_native.akk` and `probe_native_eng.akk` are the compiled twins of
`probe_my.akk` and `probe_eng.akk`: the same routes, the same handlers and the
same bodies. Their handlers read the request object -- `req ၏ လမ်း`,
`req ၏ လမ်းအပိုင်း["id"]`, `req ၏ ကိုယ်ထည်`, the query dict -- because a route's
parameter is typed as the request object at compile time, so a compiled handler
answers what the interpreter's handler answers.

This driver builds each probe with `akk build`, starts the executable, and sends
the same requests `servercheck.py` sends to the interpreter (`SHAPES` and
`LOG_LINES` are imported from there, so the two drivers cannot drift apart). It
checks every status, body, `Content-Type`, `Allow`, `Location`, `HEAD`'s
`Content-Length` and the server's log lines, and that both spellings answer
alike. So the compiled loop is held to the interpreter's own expectations:
route matching (literal paths before patterns, `/users/me` over `/users/:id`),
the generated dispatch, request reading, the response writer, `404`/`405`+
`Allow`, the `500` a raising handler produces while the server keeps listening,
and the log line every answer leaves.

Not part of `cargo test`: it builds native executables and needs real ports:

    cargo build
    python tests/server/nativecheck.py       # or: AKK=path/to/akk python ...

Exit status is 0 when every check passes, 1 otherwise.
"""

import http.client
import os
import shutil
import socket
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
sys.path.insert(0, HERE)
# Importing the interpreter's driver must not leave a `__pycache__` behind.
sys.dont_write_bytecode = True

# The interpreter's driver owns the request set and the log lines it expects, so
# the compiled server is checked against the same answers.
from servercheck import LOG_LINES, SHAPES  # noqa: E402

PROBES = [
    ("probe_native", "probe_native.akk", 8793, "မြန်မာ"),
    ("probe_native_eng", "probe_native_eng.akk", 8794, "english"),
]

# The run-time route table probe (step 8J-1): its paths are built while the
# program runs, so it has its own requests and its own port.
DYNAMIC_PORT = 8797
DYNAMIC_SCRIPT = "probe_dynamic.akk"
# Programs whose computed registration is refused when it runs: the build
# succeeds, and the running program prints the interpreter's `E130` sentence.
DYNAMIC_REFUSED = [
    (
        "bad_path",
        "ဆာဗာ ကို သုံးပါ။\n\nfn hello(req) {\n    return \"ok\";\n}\n\n"
        "base သည် \"\" ဖြစ်၏။\np သည် base + \"dyn\" ဖြစ်၏။\n"
        "ဆာဗာ ၏ ရယူ(p, \"hello\") ကို လုပ်ပါ။\n",
        ["E130", "လမ်းကြောင်း လမ်းကြောင်း \"dyn\" သည် \"/\" ဖြင့် စရပါမည်။"],
    ),
    (
        "duplicate",
        "ဆာဗာ ကို သုံးပါ။\n\nfn hello(req) {\n    return \"ok\";\n}\n\n"
        "base သည် \"/d\" ဖြစ်၏။\n"
        "ဆာဗာ ၏ ရယူ(base + \"/a\", \"hello\") ကို လုပ်ပါ။\n"
        "ဆာဗာ ၏ ရယူ(base + \"/a\", \"hello\") ကို လုပ်ပါ။\n",
        ["E130", "GET /d/a လမ်းကြောင်းကို နှစ်ခါ မှတ်ထားပါသည် (/d/a)။"],
    ),
    (
        "non_text",
        "ဆာဗာ ကို သုံးပါ။\n\nfn hello(req) {\n    return \"ok\";\n}\n\n"
        "values သည် [1, \"/x\"] ဖြစ်၏။\np သည် values[0] ဖြစ်၏။\n"
        "ဆာဗာ ၏ ရယူ(p, \"hello\") ကို လုပ်ပါ။\n",
        ["E130", "စာသား မဟုတ်ပါ။"],
    ),
]


def akk_binary():
    named = os.environ.get("AKK")
    if named:
        return named
    for name in ("akk.exe", "akk"):
        path = os.path.join(ROOT, "target", "debug", name)
        if os.path.exists(path):
            return path
    sys.exit(
        "nativecheck: no akk binary found in target/debug; run `cargo build` "
        "or set AKK=/path/to/akk"
    )


def port_is_free(port):
    probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        probe.bind(("127.0.0.1", port))
    except OSError:
        return False
    finally:
        probe.close()
    return True


class Probe:
    """A compiled probe: its build, its process, its log."""

    def __init__(self, binary, label, script, port):
        self.label = label
        self.port = port
        self.dir = tempfile.mkdtemp(prefix="akk-nativecheck-%s-" % label)
        self.source = os.path.join(self.dir, os.path.basename(script))
        shutil.copyfile(os.path.join(HERE, script), self.source)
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
                "nativecheck: `akk build %s` failed:\n%s"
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

    def wait_until_listening(self, seconds=20.0):
        deadline = time.time() + seconds
        while time.time() < deadline:
            if any("listening on port" in line for line in self.lines):
                return True
            if self.process.poll() is not None:
                return False
            time.sleep(0.05)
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


def send(port, shape):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        body = shape.get("body")
        payload = body.encode("utf-8") if body is not None else None
        connection.request(
            shape["method"],
            shape["target"],
            body=payload,
            headers={"Host": "127.0.0.1:%d" % port, "Connection": "close"},
        )
        response = connection.getresponse()
        return response.status, response.getheaders(), response.read().decode(
            "utf-8", "replace"
        )
    finally:
        connection.close()


def header(headers, name):
    for key, value in headers:
        if key.lower() == name.lower():
            return value
    return None


def check_shape(shape, status, headers, body, failures, label):
    """Every per-request expectation, appended to `failures`."""
    where = "%s: %s (%s %s)" % (label, shape["name"], shape["method"], shape["target"])

    if status != shape["status"]:
        failures.append("%s -- status %d, expected %d" % (where, status, shape["status"]))

    ctype = header(headers, "Content-Type")
    if shape["ctype"] is None:
        if ctype is not None:
            failures.append("%s -- Content-Type %r, expected none" % (where, ctype))
    elif ctype != shape["ctype"]:
        failures.append(
            "%s -- Content-Type %r, expected %r" % (where, ctype, shape["ctype"])
        )

    if "length" in shape:
        length = header(headers, "Content-Length")
        if length != str(shape["length"]):
            failures.append(
                "%s -- Content-Length %r, expected %d"
                % (where, length, shape["length"])
            )

    if "location" in shape:
        location = header(headers, "Location")
        if location != shape["location"]:
            failures.append(
                "%s -- Location %r, expected %r" % (where, location, shape["location"])
            )

    if "allow" in shape:
        allow = header(headers, "Allow")
        if allow is None:
            failures.append("%s -- no Allow header" % where)
        else:
            got = {piece.strip() for piece in allow.split(",") if piece.strip()}
            want = set(shape["allow"])
            if got != want:
                failures.append(
                    "%s -- Allow %r, expected %r" % (where, allow, sorted(want))
                )

    if "header" in shape:
        name, value = shape["header"]
        got = header(headers, name)
        if got != value:
            failures.append(
                "%s -- header %s %r, expected %r" % (where, name, got, value)
            )

    if "text" in shape and body != shape["text"]:
        failures.append("%s -- body %r, expected %r" % (where, body, shape["text"]))
    if "prefix" in shape and not body.startswith(shape["prefix"]):
        failures.append(
            "%s -- body %r, expected prefix %r" % (where, body, shape["prefix"])
        )
    for piece in shape.get("contains", []):
        if piece not in body:
            failures.append("%s -- body %r lacks %r" % (where, body, piece))


def check_logs(probe, failures):
    # The log arrives on its own thread, so give the last line a moment before
    # calling it missing.
    wanted = [template.format(port=probe.port) for template in LOG_LINES]
    deadline = time.time() + 2.0
    while time.time() < deadline:
        if all(any(line == want or line.startswith(want) for line in probe.lines)
               for want in wanted):
            break
        time.sleep(0.02)
    for want in wanted:
        if not any(line == want or line.startswith(want) for line in probe.lines):
            failures.append("%s: log lacks %r" % (probe.label, want))


def run_dynamic(binary, failures):
    """The run-time route probe (step 8J-1). Returns how many requests were checked."""
    probe = Probe(binary, "probe_dynamic", DYNAMIC_SCRIPT, DYNAMIC_PORT)
    checked = 0
    try:
        if not probe.wait_until_listening():
            failures.append("probe_dynamic: the server never reported that it was listening")
            return checked
        default_type = "text/plain; charset=utf-8"
        shapes = [
            dict(name="dynamic_hello", method="GET", target="/dyn/hello",
                 status=200, ctype=default_type, text="မင်္ဂလာပါ"),
            dict(name="dynamic_user", method="GET", target="/dyn/users/42",
                 status=200, ctype=default_type, text="အသုံးပြုသူ 42"),
            dict(name="dynamic_post", method="POST", target="/dyn/only", body="ping",
                 status=200, ctype=default_type, text="echo: ping"),
            dict(name="dynamic_405", method="GET", target="/dyn/only",
                 status=405, ctype=default_type, allow=["POST"],
                 prefix="method not allowed: GET /dyn/only (allowed: ",
                 contains=["POST"]),
            dict(name="dynamic_404", method="GET", target="/nope",
                 status=404, ctype=default_type, text="no route: GET /nope"),
        ]
        for shape in shapes:
            try:
                status, headers, body = send(DYNAMIC_PORT, shape)
            except (OSError, http.client.HTTPException) as error:
                failures.append(
                    "probe_dynamic: %s (%s %s) -- no response: %s"
                    % (shape["name"], shape["method"], shape["target"], error)
                )
                continue
            checked += 1
            check_shape(shape, status, headers, body, failures, "probe_dynamic")
    finally:
        probe.stop()
    return checked


def check_dynamic_refused(binary, failures):
    """A computed registration that breaks a rule fails when the program runs."""
    for name, source, sentences in DYNAMIC_REFUSED:
        directory = tempfile.mkdtemp(prefix="akk-nativecheck-refuse-%s-" % name)
        try:
            path = os.path.join(directory, name + ".akk")
            with open(path, "w", encoding="utf-8") as handle:
                handle.write(source)
            built = subprocess.run(
                [binary, "build", path], cwd=directory, capture_output=True,
                text=True, encoding="utf-8", errors="replace",
            )
            if built.returncode != 0:
                failures.append(
                    "%s: `akk build` refused a run-time registration: %s"
                    % (name, (built.stderr or built.stdout).strip())
                )
                continue
            executable = os.path.splitext(path)[0]
            if os.path.exists(executable + ".exe"):
                executable += ".exe"
            if not os.path.exists(executable):
                failures.append("%s: the build wrote no executable" % name)
                continue
            ran = subprocess.run(
                [executable], cwd=directory, capture_output=True, text=True,
                encoding="utf-8", errors="replace", timeout=20,
            )
            if ran.returncode != 1:
                failures.append(
                    "%s: exit %d, expected 1 (stderr: %r)"
                    % (name, ran.returncode, ran.stderr)
                )
                continue
            for sentence in sentences:
                if sentence not in ran.stderr:
                    failures.append(
                        "%s: stderr lacks %r, got %r" % (name, sentence, ran.stderr)
                    )
        finally:
            shutil.rmtree(directory, ignore_errors=True)


def run():
    binary = akk_binary()
    busy = [port for _, _, port, _ in PROBES if not port_is_free(port)]
    if busy:
        sys.exit(
            "nativecheck: port(s) %s already in use; stop what holds them"
            % ", ".join(str(port) for port in busy)
        )

    failures = []
    results = {}
    probes = []
    dynamic_requests = 0
    try:
        for label, script, port, shown in PROBES:
            probe = Probe(binary, label, script, port)
            probes.append(probe)
            if not probe.wait_until_listening():
                failures.append(
                    "%s: the server never reported that it was listening (%s)"
                    % (label, shown)
                )
                continue

            answers = {}
            for index, shape in enumerate(SHAPES):
                try:
                    status, headers, body = send(port, shape)
                except (OSError, http.client.HTTPException) as error:
                    failures.append(
                        "%s: %s (%s %s) -- no response: %s"
                        % (label, shape["name"], shape["method"], shape["target"], error)
                    )
                    continue
                answers[index] = dict(status=status, headers=headers, body=body)
                check_shape(shape, status, headers, body, failures, label)
            results[label] = answers
            check_logs(probe, failures)

        # The two spellings must answer alike, exactly as when interpreted.
        left = results.get("probe_native")
        right = results.get("probe_native_eng")
        if left is not None and right is not None:
            for index, shape in enumerate(SHAPES):
                a = left.get(index)
                b = right.get(index)
                if a is None or b is None:
                    failures.append("%s -- one probe has no answer" % shape["name"])
                    continue
                name = shape["name"]
                if a["status"] != b["status"]:
                    failures.append(
                        "%s -- status differs: မြန်မာ %d, english %d"
                        % (name, a["status"], b["status"])
                    )
                left_type = header(a["headers"], "Content-Type")
                right_type = header(b["headers"], "Content-Type")
                if left_type != right_type:
                    failures.append(
                        "%s -- Content-Type differs: မြန်မာ %r, english %r"
                        % (name, left_type, right_type)
                    )
                if shape.get("compare_body", True) and a["body"] != b["body"]:
                    failures.append(
                        "%s -- body differs: မြန်မာ %r, english %r"
                        % (name, a["body"], b["body"])
                    )

        # The run-time route table (step 8J-1) and its refusals.
        dynamic_requests = run_dynamic(binary, failures)
        check_dynamic_refused(binary, failures)
    finally:
        for probe in probes:
            probe.stop()

    requests = len(SHAPES) * len(PROBES)
    if failures:
        print("nativecheck: %d check(s) failed:" % len(failures))
        for failure in failures:
            print("  - " + failure)
        return 1
    print(
        "nativecheck: %d requests (%d shapes x %d compiled spellings + %d run-time route), every check passed"
        % (requests + dynamic_requests, len(SHAPES), len(PROBES), dynamic_requests)
    )
    return 0


if __name__ == "__main__":
    sys.exit(run())
