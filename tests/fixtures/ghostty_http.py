"""Test-only terminal programs. The demo starts a real loopback HTTP server."""

import json
import secrets
import subprocess
import sys
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parent
ROUTES = {"/health": 200, "/missing": 404, "/busy": 503}
END = time.monotonic() + 75
CYAN = "\033[1;96m"
LIME = "\033[1;92m"
AMBER = "\033[1;93m"
RESET = "\033[0m"


def wait(name):
    while not (ROOT / name).exists():
        if time.monotonic() > END or (ROOT / "quit").exists() or not ROOT.is_dir():
            sys.exit(0)
        time.sleep(0.025)


def header(left):
    title = "SERVER   /   Python" if left else "CLIENT   /   curl"
    print(
        "\033[?25l\033[2J\033[H\033[3J"
        + (CYAN if left else LIME)
        + title
        + RESET
        + "\n"
    )


def command(args):
    print(CYAN + "$ " + RESET, end="")
    for char in " ".join(args):
        print(char, end="", flush=True)
        time.sleep(0.022)
    print()
    time.sleep(0.18)


class Handler(BaseHTTPRequestHandler):
    tickets = iter(secrets.SystemRandom().sample(range(1000, 10000), len(ROUTES)))
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        if self.path not in ROUTES:
            self.send_response_only(404)
            self.end_headers()
            self.close_connection = True
            return
        code = ROUTES[self.path]
        ticket = str(next(self.tickets))
        body = json.dumps({"ticket": ticket}).encode() + b"\n"
        header(True)
        print("$ python3 server.py")
        print(f"Listening on 127.0.0.1:{self.server.server_port}\n")
        print(CYAN + "GET " + self.path + RESET)
        time.sleep(0.32)
        self.send_response_only(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        print(
            (LIME if code == 200 else AMBER)
            + str(code)
            + " "
            + self.responses[code][0]
            + RESET
        )
        self.close_connection = True


def server():
    with HTTPServer(("127.0.0.1", 0), Handler) as httpd:
        httpd.timeout = 0.15
        print(f"Listening on 127.0.0.1:{httpd.server_port}", flush=True)
        (ROOT / "port").write_text(str(httpd.server_port))
        while time.monotonic() < END and ROOT.is_dir() and not (ROOT / "quit").exists():
            if (ROOT / "next").exists():
                break
            httpd.handle_request()


def client():
    (ROOT / "client").touch()
    wait("port")
    port = (ROOT / "port").read_text()
    order = list(ROUTES)
    secrets.SystemRandom().shuffle(order)
    results = []
    for path in order:
        header(False)
        time.sleep(0.45)
        args = ["curl", "-i", f"127.0.0.1:{port}{path}"]
        command(args)
        output = subprocess.check_output(args, timeout=3, stderr=subprocess.DEVNULL)
        reply = output.decode("ascii").replace("\r", "")
        print("\n" + reply, end="", flush=True)
        code = int(reply.split()[1])
        assert code == ROUTES[path]
        results.append([path, code, json.loads(reply.split("\n\n")[1])["ticket"]])
        time.sleep(2.1)
    (ROOT / "done").write_text(json.dumps(results))


def marker(name):
    print("\033[2J\033[H\033[3J" + name + "-MARKER", flush=True)
    if name == "SERVER":
        wait("history")
        print(
            "OFFSCREEN",
            *[f"row {i}" for i in range(240)],
            "HISTORY-END",
            sep="\n",
            end="",
            flush=True,
        )
    wait("quit")


if __name__ == "__main__":
    if len(sys.argv) == 1:
        server()
    elif sys.argv[1] == "left" and (ROOT / "next").exists():
        (ROOT / "ready").touch()
        marker("SERVER")
    elif sys.argv[1] == "left":
        header(True)
        (ROOT / "ready").touch()
        wait("begin")
        args = ["python3", "server.py"]
        command(args)
        subprocess.run(args, cwd=ROOT, check=True)
        marker("SERVER")
    elif (ROOT / "next").exists():
        marker((ROOT / "next").read_text())
    else:
        client()
        wait("next")
        marker("CLIENT")
