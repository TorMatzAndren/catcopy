#!/usr/bin/env python3

"""Real controlling-terminal qualification for batch commands."""

import errno
import os
import pty
import select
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
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)

worker = r"""
import os
import signal
import sys

mode = sys.argv[1]

# Use the operating system's default SIGINT action.
# Avoid Python-specific traceback output.
signal.signal(signal.SIGINT, signal.SIG_DFL)

with open("/dev/tty", "rb+", buffering=0) as tty:
    assert os.tcgetpgrp(tty.fileno()) == os.getpgrp()

    if mode == "interactive":
        tty.write(b"BATCH_CHILD_READY\n")

        answer = tty.readline()

        os.write(1, b"stdout: " + answer)
        os.write(2, b"stderr: captured\n")

    elif mode == "failure":
        tty.write(b"BATCH_CHILD_READY\n")

        os.write(2, b"interactive failure\n")
        raise SystemExit(37)

    else:
        # Publish partial output before announcing
        # readiness for keyboard or external cancellation.
        os.write(1, b"partial command output\n")

        tty.write(b"BATCH_CHILD_READY\n")

        tty.readline()

"""

wrapper = r"""
import os
import subprocess
import sys

binary, mode, worker = sys.argv[1:]

original = os.tcgetpgrp(0)

assert original == os.getpgrp()

command = subprocess.Popen([
    binary,
    "--batch", mode,
    "--raw", "--",
    sys.executable,
    "-c", worker,
    mode,
])

print(
    f"BATCH_NATIVE_PID={command.pid}",
    flush=True,
)

status = command.wait()

restored = os.tcgetpgrp(0) == original

print(
    f"BATCH_RESULT={status};RESTORED={int(restored)}",
    flush=True,
)

raise SystemExit(0 if restored else 1)
"""


def interactive_session(mode, expected_status):
    pid, master = pty.fork()

    if pid == 0:
        os.execve(
            sys.executable,
            [
                sys.executable,
                "-c",
                wrapper,
                binary,
                mode,
                worker,
            ],
            environment,
        )

    transcript = bytearray()

    reaped = False
    native_pid = None
    action_sent = False

    deadline = time.monotonic() + 10

    try:
        while time.monotonic() < deadline:
            readable, _, _ = select.select(
                [master],
                [],
                [],
                0.1,
            )

            if readable:
                try:
                    block = os.read(master, 65536)
                except OSError as error:
                    if error.errno == errno.EIO:
                        break
                    raise

                if not block:
                    break

                transcript.extend(block)

            for line in transcript.splitlines():
                if line.startswith(b"BATCH_NATIVE_PID="):
                    native_pid = int(
                        line.split(b"=", 1)[1]
                    )

            if (
                b"BATCH_CHILD_READY" in transcript
                and not action_sent
            ):
                if mode == "interactive":
                    os.write(
                        master,
                        b"Jarri interactive input\n",
                    )

                elif mode == "keyboard":
                    # Actual terminal-generated SIGINT.
                    os.write(master, b"\x03")

                elif mode == "external":
                    if native_pid is None:
                        continue

                    os.kill(
                        native_pid,
                        signal.SIGTERM,
                    )

                action_sent = True

            if b"BATCH_RESULT=" in transcript:
                break

        result = (
            f"BATCH_RESULT={expected_status};RESTORED=1"
            .encode()
        )

        assert result in transcript, (
            mode,
            transcript.decode(errors="replace"),
        )

        assert b"BATCH_CHILD_READY" in transcript

        wait_deadline = time.monotonic() + 2

        while True:
            finished, status = os.waitpid(
                pid,
                os.WNOHANG,
            )

            if finished:
                reaped = True

                assert os.waitstatus_to_exitcode(
                    status
                ) == 0

                break

            assert time.monotonic() < wait_deadline
            time.sleep(0.01)

        print(
            f"PASS: {mode}; "
            f"status={expected_status}; "
            "foreground restored"
        )

    finally:
        if not reaped:
            if native_pid is not None:
                try:
                    os.kill(
                        native_pid,
                        signal.SIGTERM,
                    )
                except ProcessLookupError:
                    pass

            # Give the native supervisor its established
            # three-second graceful termination interval.
            cleanup_deadline = time.monotonic() + 4

            while time.monotonic() < cleanup_deadline:
                finished, _ = os.waitpid(
                    pid,
                    os.WNOHANG,
                )

                if finished:
                    reaped = True
                    break

                time.sleep(0.02)

            if not reaped:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

                os.waitpid(pid, 0)

        os.close(master)


with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-terminal-",
) as temporary:

    store = Path(temporary) / "store"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*arguments, data=b""):
        return subprocess.run(
            [binary, *arguments],
            input=data,
            capture_output=True,
            env=environment,
            check=True,
            start_new_session=True,
            timeout=5,
        ).stdout

    def show(name):
        return invoke(
            "--batch", name, "--show",
        )

    invoke(
        "--copy",
        data=b"independent user clipboard",
    )

    clipboard_before = invoke("--inspect")

    for mode in (
        "interactive",
        "failure",
        "keyboard",
        "external",
    ):
        invoke(
            "--batch", mode, "--append",
            data=b"previous report\n",
        )

    interactive_session(
        "interactive",
        0,
    )

    report = show("interactive")

    assert report.startswith(
        b"previous report\n"
    )

    assert report.endswith(
        b"===== EXIT STATUS =====\n"
        b"0\n===== OUTPUT =====\n"
        b"stdout: Jarri interactive input\n"
        b"stderr: captured\n\n"
    )

    print("PASS: Interactive combined output retained")

    interactive_session(
        "failure",
        37,
    )

    assert show("failure").endswith(
        b"===== EXIT STATUS =====\n"
        b"37\n===== OUTPUT =====\n"
        b"interactive failure\n\n"
    )

    print("PASS: Interactive failure retained")

    interactive_session(
        "keyboard",
        130,
    )

    keyboard_report = show("keyboard")

    assert keyboard_report.endswith(
        b"===== EXIT STATUS =====\n"
        b"130\n===== OUTPUT =====\n"
        b"partial command output\n\n"
    ), repr(keyboard_report)

    print("PASS: Keyboard-terminated command report retained")

    interactive_session(
        "external",
        143,
    )

    assert show("external") == (
        b"previous report\n"
    )

    print("PASS: External cancellation preserves previous report")

    assert invoke("--inspect") == clipboard_before

    assert invoke("--paste") == (
        b"independent user clipboard"
    )

    print("PASS: User clipboard identity preserved")

    for mode in (
        "interactive",
        "failure",
        "keyboard",
        "external",
    ):
        invoke(
            "--batch", mode, "--clear",
        )

    invoke("--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete report and preparation release")

print("===== INTERACTIVE BATCH ACCEPTANCE PASSED =====")
