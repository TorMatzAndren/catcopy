#!/usr/bin/env python3

"""Real controlling-terminal compatibility qualification."""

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

binary = Path(sys.argv[1]).resolve()

WORKER = r"""
import os
import signal
import sys

signal.signal(signal.SIGINT, signal.SIG_DFL)

mode = sys.argv[1]

with open("/dev/tty", "rb+", buffering=0) as tty:
    assert os.tcgetpgrp(tty.fileno()) == os.getpgrp()

    if mode == "interactive":
        tty.write(b"WORKER_READY\n")
        answer = tty.readline()
        os.write(1, b"answer:" + answer)
        os.write(2, b"independent stderr\n")

    elif mode == "failure":
        os.write(1, b"failed interactive output\n")
        raise SystemExit(37)

    elif mode in ("keyboard", "external"):
        os.write(1, b"partial interactive output\n")
        tty.write(b"WORKER_READY\n")
        tty.readline()
"""

WRAPPER = r"""
import os
import subprocess
import sys

with open("/dev/tty", "rb+", buffering=0) as tty:
    original = os.tcgetpgrp(tty.fileno())

    assert original == os.getpgrp()

    child = subprocess.Popen(
        [
            sys.argv[1],
            "--quiet",
            "--",
            sys.executable,
            "-c",
            sys.argv[2],
            sys.argv[3],
        ]
    )

    tty.write(
        f"CAPTURE_PID={child.pid}\n".encode()
    )

    status = child.wait()

    restored = int(
        os.tcgetpgrp(tty.fileno()) == original
    )

    tty.write(
        f"RESULT={status};RESTORED={restored}\n".encode()
    )

    raise SystemExit(0 if restored else 1)
"""

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-terminal-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    executable = root / "c"
    executable.symlink_to(binary)

    environment = os.environ.copy()

    for key in (
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ):
        environment.pop(key, None)

    environment["CATCOPY_STORE"] = str(store)

    def native(*args, data=b""):
        result = subprocess.run(
            [str(binary), *args],
            env=environment,
            input=data,
            capture_output=True,
            timeout=5,
            start_new_session=True,
        )

        assert result.returncode == 0, (
            args,
            result.stderr,
        )

        return result.stdout

    def execute(mode, expected_status):
        pid, master = pty.fork()

        if pid == 0:
            os.execve(
                sys.executable,
                [
                    sys.executable,
                    "-c",
                    WRAPPER,
                    str(executable),
                    WORKER,
                    mode,
                ],
                environment,
            )

        received = bytearray()

        capture_pid = None
        acted = False
        reaped = False

        def collect(timeout):
            try:
                readable, _, _ = select.select(
                    [master], [], [], timeout,
                )

                if not readable:
                    return

                chunk = os.read(master, 65536)

                if chunk:
                    received.extend(chunk)

            except OSError as error:
                if error.errno != errno.EIO:
                    raise

        try:
            deadline = time.monotonic() + 10

            while time.monotonic() < deadline:
                collect(0.05)

                for line in received.splitlines():
                    if line.startswith(b"CAPTURE_PID="):
                        capture_pid = int(
                            line.split(b"=", 1)[1]
                        )

                if (
                    not acted
                    and b"WORKER_READY" in received
                    and capture_pid is not None
                ):
                    if mode == "interactive":
                        os.write(master, b"Jarri\n")

                    elif mode == "keyboard":
                        # Actual terminal-generated SIGINT.
                        os.write(master, b"\x03")

                    elif mode == "external":
                        os.kill(
                            capture_pid,
                            signal.SIGTERM,
                        )

                    acted = True

                ended, status = os.waitpid(
                    pid,
                    os.WNOHANG,
                )

                if ended:
                    reaped = True
                    collect(0.1)

                    assert os.waitstatus_to_exitcode(
                        status
                    ) == 0, bytes(received)

                    break

            assert reaped, bytes(received)

            expected = (
                f"RESULT={expected_status};RESTORED=1"
                .encode()
            )

            assert expected in received, bytes(received)

            if mode != "failure":
                assert acted, bytes(received)

            print(
                f"PASS: {mode}; "
                f"status={expected_status}; "
                "foreground restored"
            )

            return bytes(received)

        finally:
            if not reaped:
                if capture_pid is not None:
                    try:
                        os.kill(
                            capture_pid,
                            signal.SIGTERM,
                        )
                    except ProcessLookupError:
                        pass

                deadline = time.monotonic() + 4

                while time.monotonic() < deadline:
                    collect(0.05)

                    ended, _ = os.waitpid(
                        pid,
                        os.WNOHANG,
                    )

                    if ended:
                        reaped = True
                        break

                if not reaped:
                    try:
                        os.kill(pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass

                    os.waitpid(pid, 0)

            os.close(master)

    native("--copy", data=b"previous selection")

    transcript = execute("interactive", 0)

    assert native("--paste") == b"answer:Jarri\n"

    assert b"independent stderr" in transcript

    print("PASS: Interactive stdout publication and inherited stderr")

    execute("failure", 37)

    assert native("--paste") == (
        b"failed interactive output\n"
    )

    print("PASS: Interactive failure publishes captured output")

    execute("keyboard", 130)

    assert native("--paste") == (
        b"partial interactive output\n"
    )

    print("PASS: Keyboard interruption retains captured diagnostics")

    native("--copy", data=b"preserve on cancellation")

    before = native("--inspect")

    execute("external", 143)

    assert native("--inspect") == before

    assert native("--paste") == (
        b"preserve on cancellation"
    )

    print("PASS: External cancellation preserves publication identity")

    native("--clear")

    assert not list(store.iterdir())

    print("PASS: Complete preparation and selection release")

print("===== COMPATIBILITY TERMINAL ACCEPTANCE PASSED =====")
