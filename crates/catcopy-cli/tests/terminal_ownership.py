#!/usr/bin/env python3

"""Real controlling-terminal qualification."""

import errno
import json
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
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


child_code = r"""
import json
import os
import sys
import time

mode = sys.argv[1]

tty = os.open("/dev/tty", os.O_RDWR)

# Attempt terminal acquisition immediately, including
# the early-read race before foreground handoff.
if mode == "interactive":
    os.write(tty, b"INPUT_PROMPT:")
    answer = os.read(tty, 128)
    os.write(tty, b"INPUT_RECEIVED:" + answer)
else:
    answer = b""

identity = {
    "pid": os.getpid(),
    "group": os.getpgrp(),
    "foreground": os.tcgetpgrp(tty),
    "session": os.getsid(0),
}

os.write(
    tty,
    b"CHILD_IDENTITY:"
    + json.dumps(identity).encode()
    + b"\n",
)

if mode == "interactive":
    sys.stdout.buffer.write(answer)
    sys.stdout.flush()
elif mode == "failure":
    print("must not replace clipboard", flush=True)
    sys.exit(37)
else:
    time.sleep(20)
"""


wrapper_code = r"""
import json
import os
import subprocess
import sys

binary, mode, child_code = sys.argv[1:]

tty = os.open("/dev/tty", os.O_RDWR)

original = os.tcgetpgrp(tty)

process = subprocess.Popen([
    binary,
    "--copy",
    "--",
    sys.executable,
    "-c",
    child_code,
    mode,
])

os.write(
    tty,
    f"CATCOPY_PID:{process.pid}\n".encode(),
)

result = process.wait()

restored = os.tcgetpgrp(tty)

os.write(
    tty,
    b"WRAPPER_RESULT:"
    + json.dumps({
        "result": result,
        "original": original,
        "restored": restored,
    }).encode()
    + b"\n",
)

sys.exit(0)
"""


with tempfile.TemporaryDirectory(
    prefix="catcopy-terminal-",
) as temporary:

    store = Path(temporary) / "store"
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

    def extract(transcript, prefix):
        for line in transcript.splitlines():
            if prefix in line:
                return json.loads(
                    line.split(prefix, 1)[1]
                )

        raise AssertionError(
            (prefix, transcript)
        )

    cases = (
        ("interactive", 0),
        ("failure", 37),
        ("keyboard_interrupt", 130),
        ("external_term", 143),
        ("external_int", 130),
        ("external_hup", 129),
    )

    for mode, expected in cases:
        invoke("--copy", data=b"previous clipboard")

        previous = invoke("--inspect")

        pid, fd = pty.fork()

        if pid == 0:
            os.execve(
                sys.executable,
                [
                    sys.executable,
                    "-c",
                    wrapper_code,
                    binary,
                    mode,
                    child_code,
                ],
                environment,
            )

        transcript = bytearray()
        sent = False
        completed = False

        deadline = time.monotonic() + 8

        try:
            while time.monotonic() < deadline:
                readable, _, _ = select.select(
                    [fd], [], [], 0.05
                )

                if readable:
                    try:
                        chunk = os.read(fd, 4096)

                        if chunk:
                            transcript.extend(chunk)

                    except OSError as error:
                        if error.errno != errno.EIO:
                            raise

                if (
                    mode == "interactive"
                    and b"INPUT_PROMPT:" in transcript
                    and not sent
                ):
                    os.write(fd, b"hello-from-pty\n")
                    sent = True

                if (
                    mode.startswith("external_")
                    and b"CHILD_IDENTITY:" in transcript
                    and b"CATCOPY_PID:" in transcript
                    and not sent
                ):
                    catcopy_pid = extract(
                        bytes(transcript),
                        b"CATCOPY_PID:",
                    )

                    signum = {
                        "external_term": signal.SIGTERM,
                        "external_int": signal.SIGINT,
                        "external_hup": signal.SIGHUP,
                    }[mode]

                    os.kill(catcopy_pid, signum)
                    sent = True

                if (
                    mode == "keyboard_interrupt"
                    and b"CHILD_IDENTITY:" in transcript
                    and not sent
                ):
                    # Real terminal-generated SIGINT.
                    os.write(fd, b"\x03")
                    sent = True

                done, status = os.waitpid(
                    pid, os.WNOHANG
                )

                if done:
                    completed = True

                    assert (
                        os.waitstatus_to_exitcode(status)
                        == 0
                    )

                    # Drain any final wrapper output.
                    while select.select(
                        [fd], [], [], 0
                    )[0]:
                        try:
                            chunk = os.read(fd, 4096)
                        except OSError as error:
                            if error.errno != errno.EIO:
                                raise
                            break

                        if not chunk:
                            break

                        transcript.extend(chunk)

                    break

            assert completed, (
                mode,
                "PTY lifecycle timeout",
                bytes(transcript),
            )

            identity = extract(
                bytes(transcript),
                b"CHILD_IDENTITY:",
            )

            result = extract(
                bytes(transcript),
                b"WRAPPER_RESULT:",
            )

            assert identity["pid"] == identity["group"]

            assert (
                identity["foreground"]
                == identity["group"]
            ), identity

            assert (
                identity["session"]
                == pid
            ), identity

            assert (
                result["result"]
                == expected
            ), result

            assert (
                result["original"]
                == result["restored"]
            ), result

            if mode == "interactive":
                assert (
                    b"INPUT_RECEIVED:hello-from-pty"
                    in transcript
                )

                assert invoke("--paste") == (
                    b"hello-from-pty\n"
                )

            else:
                assert invoke("--inspect") == previous

                assert invoke("--paste") == (
                    b"previous clipboard"
                )

            print(
                f"PASS: {mode}; "
                f"status={expected}; "
                "foreground restored"
            )

        finally:
            if not completed:
                # The PTY session belongs exclusively to
                # this qualification case. Kill only its
                # recorded child and wrapper identities.
                try:
                    identity = extract(
                        bytes(transcript),
                        b"CHILD_IDENTITY:",
                    )

                    os.killpg(
                        identity["group"],
                        signal.SIGKILL,
                    )

                except (
                    AssertionError,
                    ValueError,
                    ProcessLookupError,
                ):
                    pass

                try:
                    catcopy_pid = extract(
                        bytes(transcript),
                        b"CATCOPY_PID:",
                    )

                    os.kill(
                        catcopy_pid,
                        signal.SIGKILL,
                    )

                except (
                    AssertionError,
                    ValueError,
                    ProcessLookupError,
                ):
                    pass

                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass

                os.waitpid(pid, 0)

            os.close(fd)

    invoke("--clear")

    assert not list(store.iterdir())

print("PASS: Interactive input and output")
print("PASS: Original Unix session retained")
print("PASS: Real keyboard-generated interruption")
print("PASS: External cancellation with controlling terminal")
print("PASS: Terminal foreground ownership restored")
print("PASS: Failed commands preserve clipboard")
print("===== TERMINAL OWNERSHIP ACCEPTANCE PASSED =====")
