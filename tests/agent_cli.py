"""Run after cargo build --bin appshots-cli --example agent_fixture.
Local macOS checks only. Never submit a capture or replace the clipboard.
"""

import json
import os
import secrets
import select
import signal
import subprocess as sp
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from functools import partial
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/debug/appshots-cli"
FIXTURE = ROOT / "target/debug/examples/agent_fixture"
QA = ROOT / ".agents/skills/appshots-e2e/scripts"


def call(*args, error=None):
    result = sp.run(
        [CLI, *map(str, args)], check=False, capture_output=True, timeout=20
    )
    reply = json.loads(result.stdout)
    assert reply.get("error") == error, reply.get("error", "expected an error")
    assert result.returncode == (1 if error else 0)
    return reply


def ready(proc):
    assert select.select([proc.stdout], [], [], 8)[0], "startup timeout"
    return json.loads(proc.stdout.readline())


@contextmanager
def fixture():
    with sp.Popen([FIXTURE], stdin=sp.PIPE, stdout=sp.PIPE, text=True) as app:
        pixel, label = [
            f"{prefix}-{1000 + secrets.randbelow(9000)}" for prefix in ("OPAL", "MINT")
        ]
        print(pixel, label, sep="\n", file=app.stdin, flush=True)
        try:
            yield app, ready(app), pixel, label
        finally:
            app.stdin.close()


@contextmanager
def share(info, *options):
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, TMPDIR=tmp)
        with sp.Popen(
            [
                CLI,
                "share",
                "--pid",
                str(info["pid"]),
                "--window",
                str(info["window"]),
                *options,
            ],
            stdout=sp.PIPE,
            env=env,
        ) as owner:
            try:
                path = ready(owner)["session"]
                assert Path(path).parent.stat().st_mode & 0o777 == 0o700
                yield owner, path
            finally:
                if owner.poll() is None:
                    owner.terminate()
                owner.wait(timeout=12)


def verify(reply, pixel, label):
    png = Path(reply["media"])
    assert reply["markdown"], reply["omission"]
    md = Path(reply["markdown"])
    assert png.with_suffix(".md") == md
    assert all(p.stat().st_mode & 0o777 == 0o600 for p in (png, md))
    assert png.parent.stat().st_mode & 0o777 == 0o700
    assert "SIBLING" not in md.read_text()
    with tempfile.TemporaryDirectory() as tmp:
        key = Path(tmp) / "markers"
        key.write_text(f"{pixel} {label}")
        sp.run(
            [QA / "challenge", "pair", key, png],
            check=True,
            timeout=30,
            stdout=sp.DEVNULL,
        )


def main():
    assert all(call("doctor").values()), (
        "This live fixture needs Screen Recording and Accessibility"
    )
    with fixture() as (app, info, pixel, label):
        pid = info["pid"]
        ids = [w["id"] for w in call("windows", "--pid", pid)["windows"]]
        assert ids == [info["cover"], info["window"]]
        call("share", "--pid", pid, error="ambiguous_window_use_id")
        call("share", "--pid", pid, "--window", 0, error="window_unavailable")
        with share(info, "--allow-video") as (owner, path):
            client = partial(call, "--session", path)
            pair = client("snapshot")
            verify(pair, pixel, label)
            print(
                "PASS covered window, independent image and text, private files",
                flush=True,
            )
            with ThreadPoolExecutor(max_workers=3) as pool:
                shots = list(pool.map(client, ["snapshot"] * 3))
            assert len({shot["media"] for shot in shots}) == 3
            assert all(label in Path(shot["markdown"]).read_text() for shot in shots)
            image = client("snapshot", "--image-only")
            assert not image["markdown"] and image["media"] != pair["media"]
            assert not Path(image["media"]).with_suffix(".md").exists()
            first = client("record", "start", "--seconds", 1)
            assert first["ready"] and not first["audio"]
            client("record", "start", error="recording_pending")
            client("record", "stop", "--id", 0, error="unknown_recording")
            time.sleep(1.3)
            clip = client("record", "stop", "--id", first["id"])
            assert 0.8 < clip["duration_seconds"] < 1.3
            movie = client("record", "start", "--seconds", 5)
            time.sleep(0.45)
            print("red", file=app.stdin, flush=True)
            time.sleep(0.8)
            clip = client("record", "stop", "--id", movie["id"])
            assert 1 < clip["duration_seconds"] < 3
            text = Path(clip["markdown"]).read_text()
            assert label in text and "SIBLING" not in text and "video start" in text
            sp.run(
                [QA / "movie", clip["media"], "--silent", "--seeks"],
                check=True,
                timeout=20,
            )

            def color(seconds):
                data = sp.check_output(
                    [
                        "ffmpeg",
                        "-v",
                        "error",
                        "-i",
                        clip["media"],
                        "-ss",
                        str(seconds),
                        "-frames:v",
                        "1",
                        "-vf",
                        "scale=1:1",
                        "-pix_fmt",
                        "rgb24",
                        "-f",
                        "rawvideo",
                        "-",
                    ]
                )
                r, _, b = data
                return r - b

            assert color(0) < -65 and color(1) > 65
            discard = client("record", "start")
            client("record", "discard", "--id", discard["id"])
            client("record", "stop", "--id", discard["id"], error="unknown_recording")
            print(
                "PASS auto cutoff, first frame, silent transition, discard and stale IDs"
            )
            client("close")
            assert owner.wait(timeout=5) == 0
            assert not any(Path(r["media"]).exists() for r in [pair, image, clip])
            client("snapshot", error="session_unavailable")
        with share(info, "--image-only", "--ttl", "2") as (owner, path):
            client = partial(call, "--session", path)
            assert not client("snapshot")["markdown"]
            client("record", "start", error="video_not_allowed")
            assert owner.wait(timeout=5) == 0
            client("snapshot", error="session_unavailable")
        with share(info, "--allow-video") as (owner, path):
            pair = call("snapshot", "--session", path)
            call("record", "start", "--session", path)
            owner.send_signal(signal.SIGINT)
            assert owner.wait(timeout=5) == 0
            assert not Path(pair["media"]).exists()
            assert not list(Path(pair["media"]).parent.parent.glob("AppShot-*"))
        with share(info) as (owner, path):
            client = partial(call, "--session", path)
            print("hide", file=app.stdin, flush=True)
            assert owner.wait(timeout=4) == 0
            client("snapshot", error="session_unavailable")
        print(
            "PASS concurrent clients, close, expiry, image-only share, video denial, Ctrl-C and window loss"
        )


if __name__ == "__main__":
    main()
