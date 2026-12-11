#!/usr/bin/env python3

"""Real headless cancellation and pipe lifetime tests."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
environment = os.environ.copy()

for key in (
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


def state(pid):
    try:
        return Path(
            f"/proc/{pid}/stat"
        ).read_text().rsplit(")", 1)[1].split()[0]
    except FileNotFoundError:
        return None


with tempfile.TemporaryDirectory(
    prefix="catcopy-cancellation-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b""):
        return subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=5,
            check=True,
        ).stdout

    invoke("--copy", data=b"preserved clipboard")

    original = invoke("--inspect")

    child_code = r"""
import json
import os
import subprocess
import sys
import time

mode = sys.argv[1]
evidence = sys.argv[2]

descendant = None

if mode == "descendant":
    descendant = subprocess.Popen([
        sys.executable,
        "-c",
        "import time; time.sleep(20)",
    ])

if mode == "partial":
    os.write(1, b"uncommitted partial output")

if mode == "closed_stdout":
    os.close(1)

with open(evidence, "w") as output:
    json.dump({
        "child": os.getpid(),
        "group": os.getpgrp(),
        "descendant": (
            descendant.pid if descendant else None
        ),
    }, output)

if mode == "descendant":
    # The leader exits while its descendant retains stdout.
    # CatCopy must still respond to cancellation.
    sys.exit(0)

time.sleep(20)
"""

    cases = [
        ("silent", signal.SIGTERM),
        ("silent", signal.SIGINT),
        ("silent", signal.SIGHUP),
        ("partial", signal.SIGTERM),
        ("closed_stdout", signal.SIGTERM),
        ("descendant", signal.SIGTERM),
    ]

    for index, (mode, signum) in enumerate(cases):
        evidence = root / f"processes-{index}.json"

        process = subprocess.Popen(
            [
                binary,
                "--copy", "--",
                sys.executable,
                "-c", child_code,
                mode,
                str(evidence),
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=environment,
            start_new_session=True,
        )

        recorded = None

        try:
            deadline = time.monotonic() + 3

            while time.monotonic() < deadline:
                if evidence.is_file():
                    try:
                        recorded = json.loads(
                            evidence.read_text()
                        )
                        break
                    except json.JSONDecodeError:
                        pass

                time.sleep(0.01)

            assert recorded is not None, mode

            assert recorded["group"] == recorded["child"]

            started = time.monotonic()

            os.kill(process.pid, signum)

            output, error = process.communicate(
                timeout=5
            )

            elapsed = time.monotonic() - started

            assert process.returncode == (
                128 + signum
            ), (
                mode,
                process.returncode,
                error,
            )

            assert output == b""

            assert state(recorded["child"]) is None

            descendant = recorded["descendant"]

            if descendant is not None:
                deadline = time.monotonic() + 2

                while time.monotonic() < deadline:
                    if state(descendant) in (None, "Z"):
                        break

                    time.sleep(0.01)

                assert state(descendant) in (None, "Z")

            assert invoke("--inspect") == original

            assert invoke("--paste") == (
                b"preserved clipboard"
            )

            assert len(list(store.iterdir())) == 1

            print(
                f"PASS: {mode}, "
                f"{signal.Signals(signum).name}, "
                f"{elapsed * 1000:.3f} ms"
            )

        finally:
            if process.poll() is None:
                if recorded is not None:
                    # Only address the isolated test group
                    # while the test process remains active.
                    try:
                        os.killpg(
                            recorded["group"],
                            signal.SIGKILL,
                        )
                    except ProcessLookupError:
                        pass

                process.kill()
                process.communicate(timeout=3)

    print("PASS: Silent command cancellation")
    print("PASS: Cancellation with partial stdout")
    print("PASS: Interruptible wait after stdout closure")
    print("PASS: Descendant-held stdout cancellation")
    print("PASS: Direct children reaped")
    print("PASS: Previous publication preserved")
    print("PASS: No abandoned payload entries")

    invoke("--copy", "--", "/bin/printf", "recovered")

    assert invoke("--paste") == b"recovered"

    print("PASS: Subsequent command capture succeeds")

    invoke("--clear")

    assert not list(store.iterdir())

print("===== CANCELLATION ACCEPTANCE PASSED =====")
