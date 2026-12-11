#!/usr/bin/env python3

"""Compatibility batch publication and isolation."""

import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-batch-",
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

    def show(name):
        return native(
            "--batch", name, "--show",
        )

    def paste():
        return native("--paste")

    def inspect():
        return json.loads(native("--inspect"))

    native("--copy", data=b"user clipboard")

    original = inspect()

    c(
        "--batch", "research", "--append",
        data=b"independent record\n",
    )

    assert inspect() == original

    assert show("research") == (
        b"independent record\n"
    )

    print("PASS: Compatibility append remains independent")

    result = c(
        "--batch", "research", "--",
        "/bin/printf", "%s", "first command",
    )

    report = show("research")

    assert result.stdout == b""

    assert b"Copied to clipboard\n" in result.stderr

    assert report.startswith(
        b"independent record\n"
    )

    assert report.endswith(
        b"===== OUTPUT =====\nfirst command\n"
    )

    assert paste() == report

    print("PASS: Default batch command publishes full report")

    previous = report
    previous_id = inspect()["id"]

    result = c(
        "--batch", "research", "--raw", "--",
        sys.executable, "-c",
        "import os; os.write(2, b'failed'); "
        "raise SystemExit(37)",
        status=37,
    )

    report = show("research")

    assert result.stdout == b""
    assert report.startswith(previous)

    assert report.endswith(
        b"===== EXIT STATUS =====\n37\n"
        b"===== OUTPUT =====\nfailed\n"
    )

    assert paste() == report

    assert inspect()["id"] != previous_id

    print("PASS: Failed command publishes complete diagnostic report")

    before = inspect()

    result = c(
        "--stdout", "--batch", "research", "--",
        "/bin/printf", "%s", "stdout command",
    )

    assert result.stdout == show("research")

    assert result.stdout.startswith(report)

    assert inspect() == before

    print("PASS: Explicit stdout command destination")

    result = c(
        "--quiet", "--batch", "research", "--show",
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste() == show("research")

    print("PASS: Automatic batch show publication")

    before = inspect()

    result = c(
        "--batch", "research",
        "--show", "--stdout", "--quiet",
    )

    assert result.stdout == show("research")
    assert result.stderr == b""
    assert inspect() == before

    print("PASS: Explicit stdout show preserves clipboard")

    result = c(
        "--batch", "research", "--quiet",
        "--raw", "--",
        "/bin/printf", "%s", "--verbose",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert paste().endswith(
        b"===== OUTPUT =====\n--verbose\n"
    )

    print("PASS: Status options do not consume command arguments")

    before = inspect()

    result = c(
        "--batch", "research", "--path",
    )

    path = Path(
        os.fsdecode(result.stdout.rstrip(b"\n"))
    )

    assert path.read_bytes() == show("research")

    assert inspect() == before

    print("PASS: Independent committed path export")

    sentinel = root / "sentinel"

    for arguments in (
        (
            "--quiet", "--verbose",
            "--batch", "research", "--show",
        ),
        (
            "--clipboard", "--stdout",
            "--batch", "research", "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--batch", "research",
            "--clipboard", "--append",
        ),
        (
            "--batch", "missing", "--show",
        ),
    ):
        result = c(
            *arguments,
            data=b"must not publish",
            status=1,
        )

        assert result.stdout == b""
        assert result.stderr

        assert inspect() == before

    assert not sentinel.exists()

    print("PASS: Invalid operations preserve clipboard and prevent execution")

    result = c(
        "--quiet", "--batch", "research", "--clear",
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert not path.exists()
    assert inspect() == before

    print("PASS: Clearing releases report and export independently")

    native("--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete report and selection release")

print("===== COMPATIBILITY BATCH ACCEPTANCE PASSED =====")
