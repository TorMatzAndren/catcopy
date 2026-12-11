#!/usr/bin/env python3

"""Legacy ordinary command capture through native supervision."""

import os
import signal
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-command-",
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

    def invoke(program, *args, data=b"", status=0):
        result = subprocess.run(
            [str(program), *args],
            env=environment,
            cwd=root,
            input=data,
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == status, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def c(*args, **kwargs):
        return invoke(
            executable,
            *args,
            **kwargs,
        )

    def native(*args, **kwargs):
        return invoke(
            binary,
            *args,
            **kwargs,
        ).stdout

    def inspect():
        return native("--inspect")

    def paste():
        return native("--paste")

    native("--copy", data=b"previous clipboard")

    result = c(
        "--", "/bin/printf", "%s", "successful command",
    )

    assert result.stdout == b""
    assert paste() == b"successful command"

    assert b"Copied to clipboard\n" in result.stderr
    assert b"Captured command output:" in result.stderr

    print("PASS: Successful command publication")

    result = c(
        "--quiet", "--",
        sys.executable, "-c",
        "import os; "
        "os.write(1, b'captured'); "
        "os.write(2, b'independent stderr')",
    )

    assert result.stdout == b""
    assert result.stderr == b"independent stderr"
    assert paste() == b"captured"

    print("PASS: Command stderr remains independent")

    result = c(
        "--quiet", "--",
        sys.executable, "-c",
        "import os; os.write(1, b'failed output'); "
        "raise SystemExit(37)",
        status=37,
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste() == b"failed output"

    print("PASS: Failed command output published with original status")

    before = inspect()

    result = c(
        "--quiet", "--",
        sys.executable, "-c",
        "raise SystemExit(42)",
        status=42,
    )

    assert result.stdout == b""
    assert b"destination unchanged" in result.stderr

    assert inspect() == before

    print("PASS: Failed empty command preserves clipboard")

    c("--quiet", "--", "/bin/true")

    assert paste() == b""
    assert inspect() != before

    print("PASS: Successful empty command publishes empty payload")

    before = inspect()

    result = c(
        "--stdout", "--quiet", "--",
        sys.executable, "-c",
        "import os; os.write(1, bytes(range(256))); "
        "raise SystemExit(19)",
        status=19,
    )

    assert result.stdout == bytes(range(256))
    assert result.stderr == b""
    assert inspect() == before

    print("PASS: Failed binary command stdout transport")

    result = c(
        "--quiet", "--", "/bin/cat",
        data=b"inherited stdin\x00\xff",
    )

    assert result.stdout == b""
    assert paste() == b"inherited stdin\x00\xff"

    print("PASS: Command inherits stdin")

    argument = "$(touch sentinel); --stdout --batch --quiet"

    c(
        "--quiet", "--",
        "/bin/printf", "%s", argument,
    )

    assert paste() == argument.encode()
    assert not (root / "sentinel").exists()

    print("PASS: Literal arguments without shell interpretation")

    before = inspect()

    c(
        "--quiet", "--",
        str(root / "missing-executable"),
        status=127,
    )

    nonexecutable = root / "nonexecutable"
    nonexecutable.write_bytes(b"not executable")
    nonexecutable.chmod(0o600)

    c(
        "--quiet", "--",
        str(nonexecutable),
        status=126,
    )

    assert inspect() == before

    print("PASS: Launch failures preserve clipboard and status")

    # Native explicit command capture must still
    # preserve the previous clipboard on failure.
    native(
        "--copy", "--",
        sys.executable, "-c",
        "print('failed native output'); "
        "raise SystemExit(37)",
        status=37,
    )

    assert inspect() == before

    print("PASS: Explicit native transaction policy preserved")

    large = b"A" * (16 * 1048576)

    c(
        "--quiet", "--",
        sys.executable, "-c",
        "import sys; "
        "sys.stdout.buffer.write(b'A' * (16 * 1048576))",
    )

    assert paste() == large

    print("PASS: Exact 16 MiB command capture")

    before = inspect()

    ready = root / "ready"

    process = subprocess.Popen(
        [
            str(executable),
            "--quiet", "--",
            sys.executable, "-c",
            (
                "import os, sys, time; "
                "from pathlib import Path; "
                "os.write(1, b'partial output'); "
                "Path(sys.argv[1]).write_text('ready'); "
                "time.sleep(30)"
            ),
            str(ready),
        ],
        env=environment,
        cwd=root,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        start_new_session=True,
    )

    try:
        deadline = time.monotonic() + 3

        while not ready.exists():
            assert process.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.005)

        assert inspect() == before

        process.send_signal(signal.SIGTERM)

        stdout, _ = process.communicate(
            timeout=6,
        )

        assert process.returncode == 143
        assert stdout == b""
        assert inspect() == before

        print("PASS: External cancellation preserves clipboard")

    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGTERM)

            try:
                process.communicate(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate(timeout=3)

    sentinel = root / "invalid-sentinel"

    for arguments in (
        ("--",),
        (
            "--stdout", "--clipboard", "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--file", "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--text", "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "file.txt", "--",
            "/bin/touch", str(sentinel),
        ),
    ):
        result = c(
            *arguments,
            status=1,
        )

        assert result.stdout == b""
        assert result.stderr
        assert inspect() == before

    assert not sentinel.exists()

    print("PASS: Invalid combinations rejected before execution")

    native("--clear")

    assert not list(store.iterdir())

    print("PASS: Complete preparation and selection release")

print("===== COMPATIBILITY COMMAND ACCEPTANCE PASSED =====")
