#!/usr/bin/env python3
"""Cross-check the compiled `request` client with the interpreter's.

`probe_request.akk` sends three requests to a server this driver starts on
`127.0.0.1:8795` and prints what the library answered: the status, the body
and `အောင်မြင်မှု`, for a `200` and for a `404`. Its last request goes to a
port nothing answers, so both engines stop with the interpreter's `E080` and
exit 1 -- the network's own failure path.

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
EXPECTED = [
    "200",
    GREETING,
    "True",
    "404",
    NOT_FOUND,
    "False",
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
        "requestcheck: %d lines, both engines alike, and both failures are E080"
        % len(EXPECTED)
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
