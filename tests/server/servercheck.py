#!/usr/bin/env python3
"""Cross-check the `server` library's two spellings against each other.

The library has a Myanmar name and an english one for every function. Both
reach the same implementation, but nothing until now proved that from the
outside: this driver starts two probe programs -- `probe_my.akk` (Myanmar
calls) and `probe_eng.akk` (english calls) -- sends each of them the same set of
real HTTP requests, and checks the answers.

For every request it checks the status, the body, `Content-Type`, the header a
handler set itself, the `Allow` list of a `405`, the `Location` of a redirect
and the `Content-Length` a `HEAD` answer must still announce. The two probes
must also answer the *same* status, content type, header names and (except for
the error text, whose line number differs) the same body, so the two spellings
cannot drift apart unnoticed. Finally the server's own log lines, one per
request, are read back from stdout.

Nothing here is part of `cargo test`: it needs a free port and a real client.
Run it by hand after touching the library:

    cargo build
    python tests/server/servercheck.py            # or: AKK=path/to/akk python ...

With `--compiled` (or `AKK_COMPILED=1`) each probe is built with
`akk build` and the executable itself is what answers, so the native serving
loop (step 4) is held to the same 21 shapes as the interpreter.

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

# The failure messages quote Myanmar bodies, and a Windows console defaults to a
# legacy code page that cannot encode them.
for stream in (sys.stdout, sys.stderr):
    reconfigure = getattr(stream, "reconfigure", None)
    if reconfigure is not None:
        reconfigure(encoding="utf-8", errors="replace")

# Whether the probes are compiled and the executables answer.
COMPILED = "--compiled" in sys.argv[1:] or os.environ.get("AKK_COMPILED") == "1"

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

DEFAULT_TYPE = "text/plain; charset=utf-8"
GREETING = "မင်္ဂလာပါ /hello"
HEAD_GREETING_LENGTH = len(GREETING.encode("utf-8"))

# The probes name their own port, so the driver checks those ports are free
# rather than rewriting the programs.
PROBES = [
    ("probe_my", "probe_my.akk", 8791, "မြန်မာ"),
    ("probe_eng", "probe_eng.akk", 8792, "english"),
]

# One entry per request, in the order the driver sends them. Keys:
#   name          label used in failure messages
#   method/target what to send
#   body          request body, as text (optional)
#   status        expected status
#   ctype         expected Content-Type, or None when the header must be absent
#   text          expected body, exactly
#   prefix        expected body prefix (instead of `text`)
#   contains      substrings the body must contain
#   allow         expected methods in the Allow header, as a set
#   location      expected Location header
#   header        (name, value) a handler set, expected on the response
#   length        expected Content-Length
#   compare_body  set False when the body legitimately differs between probes
SHAPES = [
    dict(name="hello", method="GET", target="/hello", status=200,
         ctype=DEFAULT_TYPE, text=GREETING),
    dict(name="head", method="HEAD", target="/hello", status=200,
         ctype=DEFAULT_TYPE, text="", length=HEAD_GREETING_LENGTH),
    dict(name="query", method="GET", target="/q?a=1&b=hello+world", status=200,
         ctype=DEFAULT_TYPE, text="a=1 b=hello world"),
    dict(name="path_param", method="GET", target="/users/42", status=200,
         ctype=DEFAULT_TYPE, text="အသုံးပြုသူ 42"),
    dict(name="path_param_decoded", method="GET", target="/users/a%20b", status=200,
         ctype=DEFAULT_TYPE, text="အသုံးပြုသူ a b"),
    dict(name="literal_beats_param", method="GET", target="/users/me", status=200,
         ctype=DEFAULT_TYPE, text="ငါ"),
    dict(name="two_params", method="GET", target="/users/42/posts/slug%2D1",
         status=200, ctype=DEFAULT_TYPE, text="42/slug-1"),
    dict(name="post_body", method="POST", target="/echo", body="မင်္ဂလာပါ",
         status=200, ctype=DEFAULT_TYPE, text="echo: မင်္ဂလာပါ"),
    dict(name="put", method="PUT", target="/doc", status=200,
         ctype=DEFAULT_TYPE, text="replaced"),
    dict(name="patch", method="PATCH", target="/doc", status=200,
         ctype=DEFAULT_TYPE, text="replaced"),
    dict(name="delete", method="DELETE", target="/doc", status=200,
         ctype=DEFAULT_TYPE, text="replaced"),
    dict(name="wrong_method", method="GET", target="/doc", status=405,
         ctype=DEFAULT_TYPE, allow=["PUT", "POST", "PATCH", "DELETE"],
         prefix="method not allowed: GET /doc (allowed: ",
         contains=["PUT", "POST", "PATCH", "DELETE"]),
    dict(name="handler_header", method="GET", target="/meta", status=200,
         ctype=DEFAULT_TYPE, text="meta", header=("X-Probe", "yes")),
    dict(name="redirect", method="GET", target="/old", status=302,
         ctype=None, text="", location="/hello"),
    dict(name="redirect_status", method="GET", target="/old301", status=301,
         ctype=None, text="", location="/hello"),
    dict(name="json_reply", method="GET", target="/json", status=201,
         ctype="application/json", text='{"id": 7}'),
    dict(name="non_text_body", method="GET", target="/text", status=200,
         ctype=DEFAULT_TYPE, text="42"),
    dict(name="empty_reply", method="GET", target="/empty", status=200,
         ctype=DEFAULT_TYPE, text=""),
    dict(name="handler_error", method="GET", target="/boom", status=500,
         ctype=DEFAULT_TYPE, compare_body=False,
         contains=["E036 လိုင်း", "သုညဖြင့် စား၍မရပါ။"]),
    dict(name="route_registration", method="GET", target="/routed", status=200,
         ctype=DEFAULT_TYPE, text="မင်္ဂလာပါ /routed"),
    dict(name="no_route", method="GET", target="/nope", status=404,
         ctype=DEFAULT_TYPE, text="no route: GET /nope"),
]

# The server logs one line per request, plus a line for the 500's cause.
LOG_LINES = [
    "server listening on port {port}",
    "GET /hello -> 200",
    "HEAD /hello -> 200",
    "GET /q -> 200",
    "GET /users/42 -> 200",
    "GET /users/a%20b -> 200",
    "GET /users/me -> 200",
    "GET /users/42/posts/slug%2D1 -> 200",
    "POST /echo -> 200",
    "PUT /doc -> 200",
    "PATCH /doc -> 200",
    "DELETE /doc -> 200",
    "GET /doc -> 405",
    "GET /meta -> 200",
    "GET /old -> 302",
    "GET /old301 -> 301",
    "GET /json -> 201",
    "GET /text -> 200",
    "GET /empty -> 200",
    "handler error: E036",
    "GET /boom -> 500",
    "GET /routed -> 200",
    "GET /nope -> 404",
]


def akk_binary():
    """The `akk` to run: $AKK, or the debug build beside this checkout."""
    named = os.environ.get("AKK")
    if named:
        return named
    for name in ("akk.exe", "akk"):
        path = os.path.join(ROOT, "target", "debug", name)
        if os.path.exists(path):
            return path
    sys.exit(
        "servercheck: no akk binary found in target/debug; run `cargo build` "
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
    """One probe program, its stdout/stderr and its temporary directory."""

    def __init__(self, binary, label, script, port):
        self.label = label
        self.port = port
        self.dir = tempfile.mkdtemp(prefix="akk-servercheck-%s-" % label)
        self.source = os.path.join(self.dir, os.path.basename(script))
        shutil.copyfile(os.path.join(HERE, script), self.source)
        self.lines = []
        self.errors = []
        self.command = [binary, self.source]
        if COMPILED:
            built = subprocess.run(
                [binary, "build", self.source],
                cwd=self.dir,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
            )
            if built.returncode != 0:
                sys.exit(
                    "servercheck: `akk build %s` failed:\n%s"
                    % (self.source, built.stderr)
                )
            target = os.path.splitext(self.source)[0]
            if os.path.exists(target + ".exe"):
                target += ".exe"
            self.command = [target]
        self.process = subprocess.Popen(
            self.command,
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
        """Wait for the library's own readiness line, not just an open port."""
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
    """One request, returning (status, headers, body)."""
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
        text = response.read().decode("utf-8", "replace")
        return response.status, response.getheaders(), text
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
                "%s -- Location %r, expected %r"
                % (where, location, shape["location"])
            )

    if "allow" in shape:
        allow = header(headers, "Allow")
        if allow is None:
            failures.append("%s -- no Allow header" % where)
        else:
            got = {piece.strip() for piece in allow.split(",") if piece.strip()}
            want = set(shape["allow"])
            if got != want:
                failures.append("%s -- Allow %r, expected %r" % (where, allow, sorted(want)))

    if "header" in shape:
        name, value = shape["header"]
        got = header(headers, name)
        if got != value:
            failures.append("%s -- header %s %r, expected %r" % (where, name, got, value))

    if "text" in shape and body != shape["text"]:
        failures.append("%s -- body %r, expected %r" % (where, body, shape["text"]))
    if "prefix" in shape and not body.startswith(shape["prefix"]):
        failures.append("%s -- body %r, expected prefix %r" % (where, body, shape["prefix"]))
    for piece in shape.get("contains", []):
        if piece not in body:
            failures.append("%s -- body %r lacks %r" % (where, body, piece))


def compare_probes(results, failures):
    """The two spellings must answer alike, so one cannot quietly drift."""
    myanmar = results.get("probe_my")
    english = results.get("probe_eng")
    if myanmar is None or english is None:
        return
    for index, shape in enumerate(SHAPES):
        left = myanmar.get(index)
        right = english.get(index)
        if left is None or right is None:
            failures.append("%s -- one probe has no answer" % shape["name"])
            continue
        for probe_name, answer in (("probe_my", left), ("probe_eng", right)):
            if answer is None:
                failures.append("%s -- %s got no response" % (shape["name"], probe_name))
        if left is None or right is None:
            continue
        name = shape["name"]
        if left["status"] != right["status"]:
            failures.append(
                "%s -- status differs: မြန်မာ %d, english %d"
                % (name, left["status"], right["status"])
            )
        left_type = header(left["headers"], "Content-Type")
        right_type = header(right["headers"], "Content-Type")
        if left_type != right_type:
            failures.append(
                "%s -- Content-Type differs: မြန်မာ %r, english %r"
                % (name, left_type, right_type)
            )
        left_names = sorted({k.lower() for k, _ in left["headers"]})
        right_names = sorted({k.lower() for k, _ in right["headers"]})
        if left_names != right_names:
            failures.append(
                "%s -- header names differ: မြန်မာ %r, english %r"
                % (name, left_names, right_names)
            )
        if shape.get("compare_body", True) and left["body"] != right["body"]:
            failures.append(
                "%s -- body differs: မြန်မာ %r, english %r"
                % (name, left["body"], right["body"])
            )


def check_logs(probe, failures):
    for template in LOG_LINES:
        wanted = template.format(port=probe.port)
        if not any(line == wanted or line.startswith(wanted) for line in probe.lines):
            failures.append("%s: log lacks %r" % (probe.label, wanted))


def run():
    binary = akk_binary()
    busy = [port for _, _, port, _ in PROBES if not port_is_free(port)]
    if busy:
        sys.exit(
            "servercheck: port(s) %s already in use; stop what holds them"
            % ", ".join(str(port) for port in busy)
        )

    failures = []
    results = {}
    probes = []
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

        compare_probes(results, failures)
    finally:
        for probe in probes:
            probe.stop()

    requests = len(SHAPES) * len(PROBES)
    if failures:
        print("servercheck: %d check(s) failed:" % len(failures))
        for failure in failures:
            print("  - " + failure)
        return 1
    print(
        "servercheck: %d requests (%d shapes x %d spellings), every check passed"
        % (requests, len(SHAPES), len(PROBES))
    )
    return 0


if __name__ == "__main__":
    sys.exit(run())
