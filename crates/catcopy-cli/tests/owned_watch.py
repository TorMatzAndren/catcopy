"""Client-owned watcher termination without clipboard activity."""

import os
import select
import subprocess
import sys
import tempfile

from pathlib import Path


binary = sys.argv[1]


def line(process):
    readable, _, _ = select.select(
        [process.stdout], [], [], 3
    )

    assert readable, "Watcher notification timed out"

    return process.stdout.readline()


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    root.chmod(0o700)

    command = [
        binary,
        "--watch-owned",
        "--store",
        str(root),
    ]

    print("===== CLIENT PIPE VALIDATION =====")

    result = subprocess.run(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        timeout=3,
    )

    assert result.returncode != 0

    print("PASS: Owned watch rejects non-pipe stdout")

    print("===== OWNED WATCH NOTIFICATION PARITY =====")

    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        bufsize=0,
    )

    try:
        assert line(process) == b"ready\n"

        subprocess.run(
            [
                binary,
                "--copy",
                "--store",
                str(root),
            ],
            input=b"Owned watcher fixture",
            check=True,
            timeout=3,
        )

        assert line(process) == b"changed\n"

        subprocess.run(
            [
                binary,
                "--clear",
                "--store",
                str(root),
            ],
            stdin=subprocess.DEVNULL,
            check=True,
            timeout=3,
        )

        assert line(process) == b"cleared\n"

        print("PASS: Existing notification semantics retained")

        print("===== IDLE PIPE DISCONNECTION =====")

        process.stdout.close()

        assert process.wait(timeout=3) == 0

        print("PASS: Idle watcher terminates on client disconnection")

    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=3)

        process.stdout.close()

    print("===== REPEATED LIFETIME QUALIFICATION =====")

    for index in range(16):
        process = subprocess.Popen(
            command,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            bufsize=0,
        )

        try:
            assert line(process) == b"ready\n"

            process.stdout.close()

            assert process.wait(timeout=3) == 0

        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=3)

            process.stdout.close()

    print("PASS: 16 idle watcher lifetimes terminated cleanly")

print("===== OWNED WATCHER ACCEPTED =====")
