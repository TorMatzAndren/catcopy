#!/usr/bin/env python3

"""Command execution and explicit batch export acceptance."""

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
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-command-destination-",
) as temporary:

    root = Path(temporary)
    store = root / "store"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", status=0):
        result = subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == status, (
            args,
            result.returncode,
            result.stderr,
        )

        return result.stdout

    def show(name):
        return invoke(
            "--batch", name, "--show",
        )

    def inspect():
        return json.loads(
            invoke("--inspect")
        )

    def paste():
        return invoke("--paste")

    invoke("--copy", data=b"user clipboard")

    original = inspect()

    invoke(
        "--batch", "research", "--append",
        data=b"previous report\n",
    )

    invoke(
        "--batch", "research", "--raw", "--",
        "/bin/printf", "%s", "independent command",
    )

    assert inspect() == original

    assert paste() == b"user clipboard"

    print("PASS: Destination-free command preserves clipboard")

    previous = show("research")

    result = invoke(
        "--clipboard", "--batch", "research",
        "--raw", "--",
        "/bin/printf", "%s", "clipboard command",
    )

    assert result == b""

    report = show("research")

    assert report.startswith(previous)

    assert report.endswith(
        b"===== OUTPUT =====\nclipboard command\n"
    )

    assert paste() == report

    assert inspect()["id"] != original["id"]

    print("PASS: Command exports complete accumulated clipboard report")

    previous = report
    clipboard_before = inspect()

    result = invoke(
        "--batch", "research",
        "--stdout", "--raw", "--",
        "/bin/printf", "%s", "stdout command",
    )

    assert result == show("research")
    assert result.startswith(previous)

    assert result.endswith(
        b"===== OUTPUT =====\nstdout command\n"
    )

    assert inspect() == clipboard_before

    print("PASS: Command exports complete report to stdout")

    result = invoke(
        "--batch", "research", "--clipboard",
        "--raw", "--",
        sys.executable,
        "-c",
        (
            "import os; "
            "os.write(2, b'failed diagnostic'); "
            "raise SystemExit(37)"
        ),
        status=37,
    )

    assert result == b""

    report = show("research")

    assert report.endswith(
        b"===== EXIT STATUS =====\n"
        b"37\n===== OUTPUT =====\n"
        b"failed diagnostic\n"
    )

    assert paste() == report

    print("PASS: Failed command exported before returning status 37")

    result = invoke(
        "--stdout", "--batch", "research",
        "--raw", "--",
        sys.executable,
        "-c",
        "print('failed stdout'); raise SystemExit(42)",
        status=42,
    )

    assert result == show("research")

    assert result.endswith(
        b"===== EXIT STATUS =====\n"
        b"42\n===== OUTPUT =====\n"
        b"failed stdout\n\n"
    )

    assert paste() == report

    print("PASS: Failed stdout command preserves original exit status")

    invoke(
        "--clipboard", "--batch", "research",
        "--raw", "--",
        str(root / "missing-executable"),
        status=127,
    )

    assert paste() == show("research")

    assert (
        b"===== EXIT STATUS =====\n127\n"
        in paste()
    )

    print("PASS: Launch failure diagnostic exported")

    invoke(
        "--clipboard", "--batch", "normalized",
        "--", sys.executable, "-c",
        "import os; os.write(1, b'\\x1b[31mred\\x1b[0m\\n')",
    )

    assert paste() == show("normalized")

    assert paste().endswith(
        b"===== OUTPUT =====\nred\n\n"
    )

    print("PASS: Normalized command export")

    invoke(
        "--clipboard", "--batch", "binary",
        "--raw", "--",
        sys.executable, "-c",
        "import os; os.write(1, bytes(range(256)))",
    )

    assert paste() == show("binary")

    assert paste().endswith(
        bytes(range(256)) + b"\n"
    )

    print("PASS: Exact binary command export")

    # Cancellation must not append or export anything.

    previous = show("research")
    clipboard_before = inspect()

    ready = root / "ready"

    process = subprocess.Popen(
        [
            binary,
            "--clipboard",
            "--batch", "research",
            "--raw", "--",
            sys.executable,
            "-c",
            (
                "import os, sys, time; "
                "from pathlib import Path; "
                "os.write(1, b'partial output'); "
                "Path(sys.argv[1]).write_text('ready'); "
                "time.sleep(30)"
            ),
            str(ready),
        ],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=environment,
        start_new_session=True,
    )

    try:
        deadline = time.monotonic() + 3

        while not ready.exists():
            assert process.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.005)

        assert show("research") == previous
        assert inspect() == clipboard_before

        process.send_signal(signal.SIGTERM)

        stdout, _ = process.communicate(
            timeout=6,
        )

        assert process.returncode == 143
        assert stdout == b""

        assert show("research") == previous
        assert inspect() == clipboard_before

        print("PASS: Cancellation prevents append and export")

    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGTERM)

            try:
                process.communicate(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate(timeout=3)

    sentinel = root / "invalid-sentinel"

    result = invoke(
        "--clipboard", "--stdout",
        "--batch", "research", "--",
        "/bin/touch", str(sentinel),
        status=1,
    )

    assert result == b""

    assert not sentinel.exists()
    assert show("research") == previous
    assert inspect() == clipboard_before

    print("PASS: Conflicting destinations reject execution")

    for name in (
        "research",
        "normalized",
        "binary",
    ):
        invoke("--batch", name, "--clear")

    invoke("--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete report and clipboard release")

print("===== COMMAND DESTINATION ACCEPTANCE PASSED =====")
