"""Record an isolated Ghostty split and three real HTTP exchanges, locally."""

import argparse
import json
import os
import shutil
import subprocess as sp
import tempfile
import time
from functools import partial
from pathlib import Path

from agent_cli import CLI, QA, ROOT, call, share

GHOSTTY = "/Applications/Ghostty.app/Contents/MacOS/ghostty"
HELPER = CLI.parent / "examples/ghostty_split"


def wait(path, app, seconds=8):
    deadline = time.monotonic() + seconds
    while not path.exists():
        if app.poll() is not None or time.monotonic() > deadline:
            raise RuntimeError("Ghostty fixture did not reach " + path.name)
        time.sleep(0.04)


def window(app):
    info = call("windows", "--pid", app.pid)
    assert len(info["windows"]) == 1
    info["window"] = info["windows"][0]["id"]
    return info


def context(reply):
    assert reply["markdown"], reply["omission"]
    return Path(reply["markdown"]).read_text()


def check_panes(folder, app):
    def act(action):
        sp.run([HELPER, str(app.pid), action], check=True, timeout=4)
        time.sleep(0.85)

    def verify(reply, expected):
        md = context(reply)
        for name in ["SERVER", "CLIENT", "LOWER", "OTHER"]:
            assert md.count(name + "-MARKER") == int(name in expected), name
        if len(expected) == 1:
            assert "## Focused terminal output" in md
        else:
            assert md.count("## Terminal pane") == len(expected)
            for index, (name, position) in enumerate(expected.items(), 1):
                label = f"## Terminal pane {index} · {position}"
                section = md.split(label + "\n", 1)[1].split("## ", 1)[0]
                assert name + "-MARKER" in section

    def sample(expected, video=False):
        # Ghostty can assign a different native window ID to another tab.
        with share(window(app), "--allow-video") as (_, path):
            client = partial(call, "--session", path)
            verify(client("snapshot"), expected)
            if video:
                movie = client("record", "start", "--seconds", 5)
                assert movie["ready"]
                time.sleep(0.55)
                verify(client("record", "stop", "--id", movie["id"]), expected)

    if not (folder / "next").exists():
        (folder / "next").touch()
    time.sleep(1)
    sample({"SERVER": "left", "CLIENT": "right · focused"}, video=True)
    act("Zoom Split")
    sample({"CLIENT": ""})
    act("Zoom Split")
    (folder / "next").write_text("LOWER")
    act("Split Down")
    nested = {
        "SERVER": "left",
        "CLIENT": "top right",
        "LOWER": "bottom right · focused",
    }
    sample(nested)
    (folder / "next").write_text("OTHER")
    act("New Tab")
    sample({"OTHER": ""})
    act("Show Previous Tab")
    sample(nested)
    (folder / "history").touch()
    time.sleep(1.2)
    with share(window(app)) as (_, path):
        md = context(call("snapshot", "--session", path))
        assert "HISTORY-END" in md and "OFFSCREEN" not in md
        assert 0 < md.count("row ") < 17
        assert "OTHER-MARKER" not in md
    print(
        "Passed split, recording start, zoom, nested split, tab round trip and scrollback"
    )


def run(folder, output):
    shutil.copyfile(ROOT / "tests/fixtures/ghostty_http.py", folder / "server.py")
    front = sp.check_output([HELPER], text=True).strip()
    command = f"direct:/usr/bin/python3 -I -u {folder}/server.py"
    env = {
        "HOME": str(folder),
        "XDG_CONFIG_HOME": str(folder),
        "PATH": "/usr/bin:/bin",
        "LANG": "en_US.UTF-8",
        "PYTHONUNBUFFERED": "1",
        "CURL_HOME": str(folder),
    }
    app = sp.Popen(
        [
            GHOSTTY,
            "--config-default-files=false",
            "--window-save-state=never",
            "--shell-integration=none",
            "--auto-update=off",
            "--confirm-close-surface=false",
            "--quit-after-last-window-closed=true",
            "--window-width=108",
            "--window-height=17",
            "--window-padding-x=14",
            "--window-padding-y=10",
            "--font-size=16",
            "--background=101827",
            "--foreground=eff4ff",
            "--split-divider-color=55738e",
            "--unfocused-split-opacity=1",
            "--title=AppShots HTTP demo",
            "--working-directory=" + str(folder),
            "--initial-command=" + command + " left",
            "--command=" + command + " right",
        ],
        cwd=folder,
        env=env,
        stdin=sp.DEVNULL,
        stdout=sp.DEVNULL,
        stderr=sp.DEVNULL,
    )
    try:
        wait(folder / "ready", app)
        if output is None:
            sp.run([HELPER, str(app.pid), "Split Right"], check=True, timeout=5)
            return check_panes(folder, app)
        time.sleep(0.9)
        with share(window(app), "--allow-video") as (owner, path):
            client = partial(call, "--session", path)
            movie = client("record", "start", "--seconds", "25")
            assert movie["ready"] and not movie["audio"]
            time.sleep(0.4)
            (folder / "begin").touch()
            wait(folder / "port", app)
            time.sleep(0.8)
            sp.run([HELPER, str(app.pid)], check=True, timeout=5)
            wait(folder / "client", app, 4)
            wait(folder / "done", app, 17)
            clip = client("record", "stop", "--id", movie["id"])
            snap = client("snapshot")
            initial = context(clip)
            final = context(snap)
            expected = json.loads((folder / "done").read_text())
            assert (
                len(expected) == 3 and "SERVER" in initial and "CLIENT" not in initial
            )
            assert "## Terminal pane 1 · left" in final
            left, right = final.split("## Terminal pane 2 · right · focused")
            route, status, ticket = expected[-1]
            assert "GET " + route in left and str(status) in left
            assert (
                "curl -i" in right and route in right and f"HTTP/1.1 {status}" in right
            )
            assert ticket in right
            assert "ticket" not in initial and final.count('"ticket"') == 1
            for result in [clip, snap]:
                for key in ("media", "markdown"):
                    if result[key]:
                        source = Path(result[key])
                        stem = "http" if result is clip else "final"
                        shutil.copyfile(source, output / (stem + source.suffix))
                print(
                    "video" if result is clip else "still",
                    "Markdown",
                    bool(result["markdown"]),
                    result["omission"],
                )
            client("close")
            owner.wait(timeout=5)
        shutil.copyfile(folder / "done", output / "answer.json")
        check_panes(folder, app)
    finally:
        if app.poll() is None:
            sp.run([HELPER, str(app.pid), front], check=False, timeout=3)
            (folder / "quit").touch()
            try:
                app.wait(timeout=3)
            except sp.TimeoutExpired:
                app.terminate()
                app.wait(timeout=4)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--panes-only",
        action="store_true",
        help="Skip the HTTP exchange and test only the terminal layouts",
    )
    args = parser.parse_args()
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir="/tmp", prefix="appshots-http-") as tmp:
        if args.panes_only:
            (Path(tmp) / "next").write_text("CLIENT")
            return run(Path(tmp), None)
        output = Path(tempfile.mkdtemp(dir=ROOT / "target", prefix="ghostty-"))
        run(Path(tmp), output)
        sp.run(
            [QA / "movie", output / "http.mp4", "--silent", "--seeks"],
            check=True,
            timeout=20,
        )
        print(output)


if __name__ == "__main__":
    main()
