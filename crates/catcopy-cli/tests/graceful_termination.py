#!/usr/bin/env python3

"""Real graceful termination and escalation qualification."""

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
    except (FileNotFoundError, ProcessLookupError):
        return None


child_code = r"""
import json
import os
import signal
import subprocess
import sys
import time

from pathlib import Path

mode = sys.argv[1]
root = Path(sys.argv[2])

descendant = None

def graceful(signum, frame):
    (root / "leader-terminated").write_text(
        str(signum)
    )

    sys.exit(0)

if mode == "resistant":
    signal.signal(
        signal.SIGTERM,
        signal.SIG_IGN,
    )
else:
    signal.signal(
        signal.SIGTERM,
        graceful,
    )

if mode == "surviving-descendant":
    descendant = subprocess.Popen([
        sys.executable,
        "-c",
        '''
import os
import signal
import sys
import time

from pathlib import Path

signal.signal(
    signal.SIGTERM,
    signal.SIG_IGN,
)

Path(sys.argv[1]).write_text(
    str(os.getpid())
)

time.sleep(30)
''',
        str(root / "descendant-ready"),
    ])

    deadline = time.monotonic() + 3

    while not (root / "descendant-ready").exists():
        assert time.monotonic() < deadline
        time.sleep(0.01)

if mode == "partial":
    os.write(
        1,
        b"uncommitted partial output",
    )

temporary = root / "identity.tmp"

temporary.write_text(json.dumps({
    "leader": os.getpid(),
    "group": os.getpgrp(),
    "descendant": (
        descendant.pid
        if descendant is not None
        else None
    ),
}))

temporary.rename(root / "identity.json")

time.sleep(30)
"""


with tempfile.TemporaryDirectory(
    prefix="catcopy-graceful-",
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

    invoke(
        "--copy",
        data=b"preserved clipboard",
    )

    previous = invoke("--inspect")

    for mode in (
        "graceful",
        "partial",
        "resistant",
        "surviving-descendant",
    ):
        case = root / mode
        case.mkdir(mode=0o700)

        process = subprocess.Popen(
            [
                binary,
                "--copy", "--",
                sys.executable,
                "-c", child_code,
                mode,
                str(case),
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=environment,
            start_new_session=True,
        )

        identity = None
        completed = False

        try:
            deadline = time.monotonic() + 4

            while time.monotonic() < deadline:
                if (
                    case / "identity.json"
                ).is_file():
                    identity = json.loads(
                        (
                            case / "identity.json"
                        ).read_text()
                    )

                    break

                time.sleep(0.01)

            assert identity is not None, mode

            assert (
                identity["leader"]
                == identity["group"]
            )

            started = time.monotonic()

            os.kill(
                process.pid,
                signal.SIGTERM,
            )

            output, error = process.communicate(
                timeout=6
            )

            elapsed = time.monotonic() - started

            assert process.returncode == 143, (
                mode,
                process.returncode,
                error,
            )

            assert output == b""

            assert 2.8 <= elapsed < 6, (
                mode,
                elapsed,
            )

            assert state(
                identity["leader"]
            ) is None

            marker = case / "leader-terminated"

            if mode != "resistant":
                assert marker.read_text() == str(
                    signal.SIGTERM
                )

            else:
                assert not marker.exists()

            descendant = identity["descendant"]

            if descendant is not None:
                deadline = time.monotonic() + 2

                while time.monotonic() < deadline:
                    if state(descendant) in (
                        None, "Z"
                    ):
                        break

                    time.sleep(0.01)

                assert state(descendant) in (
                    None, "Z"
                ), (
                    "Descendant survived escalation"
                )

            assert invoke("--inspect") == previous

            assert invoke("--paste") == (
                b"preserved clipboard"
            )

            assert len(list(store.iterdir())) == 1

            completed = True

            print(
                f"PASS: {mode}; "
                f"{elapsed * 1000:.3f} ms"
            )

        finally:
            if not completed:
                if (
                    identity is not None
                    and process.poll() is None
                ):
                    try:
                        os.killpg(
                            identity["group"],
                            signal.SIGKILL,
                        )
                    except ProcessLookupError:
                        pass

                if process.poll() is None:
                    process.kill()

                process.communicate(timeout=3)

    print("PASS: Graceful SIGTERM delivered")
    print("PASS: Partial output remains unpublished")
    print("PASS: Resistant child forcibly terminated")
    print("PASS: Surviving descendant terminated")
    print("PASS: Direct-child identities reaped")
    print("PASS: Original clipboard preserved")
    print("PASS: No failed publication retained")

    invoke(
        "--copy", "--",
        "/bin/printf", "recovered",
    )

    assert invoke("--paste") == b"recovered"

    print("PASS: Subsequent capture succeeds")

    invoke("--clear")

    assert not list(store.iterdir())

print("===== GRACEFUL TERMINATION ACCEPTANCE PASSED =====")
