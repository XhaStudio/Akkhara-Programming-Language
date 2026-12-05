#!/usr/bin/env python3
"""Cross-check the compiled `request` client with the interpreter's.

`probe_request.akk` sends two GETs and one POST to a server this driver
starts on `127.0.0.1:8795` and prints what the library answered: the status,
the body and `အောင်မြင်မှု`, for `200`, `404` and `201`. Its last request goes
to a port nothing answers, so both engines stop with `E080` and exit 1 -- the
network's own failure path. A second program POSTs to that closed port and
must stop with `E081`.

The program is run twice: once by the interpreter, once built with
`akk build`. The two runs must print exactly the same lines, so a compiled
request reads an answer the interpreter reads, and both failures name
`E080`.

Not part of `cargo test`: it needs a real server and a free port:

    cargo build
    python tests/request/requestcheck.py        # or: AKK=path/to/akk python ...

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
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

for stream in (sys.stdout, sys.stderr):
    reconfigure = getattr(stream, "reconfigure", None)
    if reconfigure is not None:
        reconfigure(encoding="utf-8", errors="replace")

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

PORT = 8795
# Nothing listens here: the failing request is a refused connection.
CLOSED_PORT = 8796
SCRIPT = "probe_request.akk"

GREETING = "မင်္ဂလာပါ"
NOT_FOUND = "မရှိပါ"
# `/submit` answers 201 with the body it read, so both engines show the server
# took the whole body (24 UTF-8 bytes) and the library's own content type.
CREATED = "created 24 application/x-www-form-urlencoded"
EXPECTED = [
    "200",
    GREETING,
    "True",
    "404",
    NOT_FOUND,
    "False",
    "201",
    CREATED,
    "True",
]

# The POST's failure path is checked with its own program: the first failing
# GET above stops the run before a second request could be made.
FAILING_POST = """နည်းပညာများ request ကို သုံးမည်။

answer သည် request.post("http://127.0.0.1:8796/none", "x=1") ဖြစ်၏။
answer ၏ အခြေအနေကုဒ် ကို ဖော်ပြပါ။
"""


def akk_binary():
    named = os.environ.get("AKK")
    if named:
        return named
    for name in ("akk.exe", "akk"):
        path = os.path.join(ROOT, "target", "debug", name)
        if os.path.exists(path):
            return path
    sys.exit(
        "requestcheck: no akk binary found in target/debug; run `cargo build` "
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


class Handler(BaseHTTPRequestHandler):
    """`/hello` answers 200, anything else 404, both with a body."""

    def do_GET(self):
        if self.path == "/hello":
            body = GREETING.encode("utf-8")
            self.send_response(200)
        else:
            body = NOT_FOUND.encode("utf-8")
            self.send_response(404)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length)
        kind = self.headers.get("Content-Type", "-")
        answer = ("created %d %s" % (len(body), kind)).encode("utf-8")
        self.send_response(201)
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, *args):
        pass


def run(command, cwd):
    return subprocess.run(
        command,
        cwd=cwd,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=120,
    )


def lines(output):
    return output.replace("\r\n", "\n").splitlines()


def main():
    binary = akk_binary()
    busy = [port for port in (PORT, CLOSED_PORT) if not port_is_free(port)]
    if busy:
        sys.exit(
            "requestcheck: port(s) %s already in use; stop what holds them"
            % ", ".join(str(port) for port in busy)
        )

    server = ThreadingHTTPServer(("127.0.0.1", PORT), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()

    directory = tempfile.mkdtemp(prefix="akk-requestcheck-")
    source = os.path.join(directory, SCRIPT)
    shutil.copyfile(os.path.join(HERE, SCRIPT), source)
    failures = []
    try:
        interpreted = run([binary, source], directory)
        built = run([binary, "build", source], directory)
        if built.returncode != 0:
            sys.exit(
                "requestcheck: `akk build %s` failed:\n%s"
                % (SCRIPT, built.stderr or built.stdout)
            )
        executable = os.path.splitext(source)[0]
        if os.path.exists(executable + ".exe"):
            executable += ".exe"
        compiled = run([executable], directory)

        failing = os.path.join(directory, "failing_post.akk")
        with open(failing, "w", encoding="utf-8") as handle:
            handle.write(FAILING_POST)
        built_failing = run([binary, "build", failing], directory)
        failed_post = None
        if built_failing.returncode == 0:
            executable_failing = os.path.splitext(failing)[0]
            if os.path.exists(executable_failing + ".exe"):
                executable_failing += ".exe"
            failed_post = run([executable_failing], directory)
        else:
            failures.append(
                "post: `akk build` refused a POST to a closed port: %s"
                % (built_failing.stderr or built_failing.stdout)
            )
        if failed_post is not None:
            if failed_post.returncode != 1:
                failures.append(
                    "post: a failed POST should exit 1, got %d"
                    % failed_post.returncode
                )
            if "E081" not in failed_post.stderr:
                failures.append(
                    "post: the failure should name E081, stderr was %r"
                    % failed_post.stderr
                )

        for label, result in (("interpreter", interpreted), ("native", compiled)):
            printed = lines(result.stdout)
            if printed != EXPECTED:
                failures.append(
                    "%s: stdout is %r, expected %r" % (label, printed, EXPECTED)
                )
            if result.returncode != 1:
                failures.append(
                    "%s: a failed request should exit 1, got %d"
                    % (label, result.returncode)
                )
            if "E080" not in result.stderr:
                failures.append(
                    "%s: the failure should name E080, stderr was %r"
                    % (label, result.stderr)
                )
    finally:
        server.shutdown()
        server.server_close()
        shutil.rmtree(directory, ignore_errors=True)

    if failures:
        print("requestcheck: %d check(s) failed:" % len(failures))
        for failure in failures:
            print("  - " + failure)
        return 1
    print(
        "requestcheck: %d lines, both engines alike, and the failures are E080 "
        "and E081" % len(EXPECTED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
