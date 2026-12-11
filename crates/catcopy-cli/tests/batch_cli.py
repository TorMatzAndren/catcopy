#!/usr/bin/env python3

"""Native batch transport acceptance."""

import concurrent.futures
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


with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-cli-",
) as temporary:

    store = Path(temporary) / "store"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
            start_new_session=True,
        )

        if success:
            assert result.returncode == 0, (
                args,
                result.stderr,
            )
        else:
            assert result.returncode != 0, args

        return result

    def append(name, data):
        result = invoke(
            "--batch", name, "--append",
            data=data,
        )

        assert result.stdout == b""

    def show(name):
        return invoke(
            "--batch", name, "--show",
        ).stdout

    def clear(name):
        invoke(
            "--batch", name, "--clear",
        )

    invoke(
        "--copy",
        data=b"independent user clipboard",
    )

    clipboard_before = json.loads(
        invoke("--inspect").stdout
    )

    append(
        "report",
        b"first record\n",
    )

    append(
        "report",
        b"\x00\xffsecond record\n",
    )

    assert show("report") == (
        b"first record\n"
        b"\x00\xffsecond record\n"
    )

    print("PASS: Exact binary report accumulation")

    append(
        "other",
        b"independent report",
    )

    assert show("other") == (
        b"independent report"
    )

    print("PASS: Independent named reports")

    append("empty", b"")

    assert show("empty") == b""

    print("PASS: Empty report supported")

    namespace = store / ".batches"

    original = show("report")

    entries_before = sorted(
        p.name for p in namespace.iterdir()
    )

    for arguments in (
        ("--batch", "../invalid", "--append"),
        ("--batch", ".", "--append"),
        ("--batch", "report", "--unknown"),
        ("--batch", "report"),
        ("--batch", "report", "--clear", "extra"),
    ):
        result = invoke(
            *arguments,
            data=b"must not be published",
            success=False,
        )

        assert result.stdout == b""

    assert show("report") == original

    assert sorted(
        p.name for p in namespace.iterdir()
    ) == entries_before

    print("PASS: Invalid operations preserve reports")

    missing = invoke(
        "--batch", "missing", "--show",
        success=False,
    )

    assert missing.stdout == b""

    print("PASS: Missing reports emit no bytes")

    # Prepare a report whose input stream remains open.
    # An unrelated invocation must still be able to
    # read and append to the existing report.

    process = subprocess.Popen(
        [
            binary,
            "--batch",
            "report",
            "--append",
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=environment,
        start_new_session=True,
    )

    try:
        process.stdin.write(
            b"pending input",
        )
        process.stdin.flush()

        # Observe the anonymous preparation descriptor
        # rather than assuming a fixed startup delay.
        deadline = time.monotonic() + 3

        prepared = False

        while time.monotonic() < deadline:
            fd_directory = Path(
                f"/proc/{process.pid}/fd"
            )

            try:
                for descriptor in fd_directory.iterdir():
                    try:
                        target = os.readlink(
                            descriptor
                        )
                    except (
                        FileNotFoundError,
                        ProcessLookupError,
                    ):
                        continue

                    if (
                        str(store) in target
                        and "(deleted)" in target
                    ):
                        prepared = True
                        break

            except (
                FileNotFoundError,
                ProcessLookupError,
            ):
                break

            if prepared:
                break

            time.sleep(0.005)

        assert prepared, (
            "Anonymous report preparation not observed"
        )

        assert process.poll() is None

        assert show("report") == original

        append(
            "report",
            b"concurrent committed record",
        )

        expected = (
            original
            + b"concurrent committed record"
        )

        assert show("report") == expected

        print(
            "PASS: Pending stdin does not hold batch lock"
        )

        process.kill()
        process.communicate(timeout=3)

        assert process.returncode == -signal.SIGKILL

        assert show("report") == expected

        print(
            "PASS: Interrupted input leaves report unchanged"
        )

    finally:
        if process.poll() is None:
            process.kill()
            process.communicate(timeout=3)

    records = [
        bytes([index]) * 65536
        for index in range(16)
    ]

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=16,
    ) as executor:

        list(executor.map(
            lambda record: append(
                "concurrent",
                record,
            ),
            records,
        ))

    output = show("concurrent")

    assert len(output) == (
        16 * 65536
    )

    observed = [
        output[offset:offset + 65536]
        for offset in range(
            0, len(output), 65536
        )
    ]

    assert sorted(observed) == sorted(records)

    print(
        "PASS: Concurrent CLI appends preserve complete records"
    )

    large = (
        bytes(range(256)) * 65536
    )

    assert len(large) == 16 * 1048576

    append("large", large)

    assert show("large") == large

    print("PASS: Exact 16 MiB report transport")

    # Batch and clipboard names may coincide without
    # sharing publication or storage state.

    append(
        "clipboard",
        b"report, not clipboard",
    )

    assert json.loads(
        invoke("--inspect").stdout
    ) == clipboard_before

    assert invoke("--paste").stdout == (
        b"independent user clipboard"
    )

    print("PASS: User clipboard identity preserved")

    clear("report")
    clear("report")
    clear("missing")

    assert show("other") == (
        b"independent report"
    )

    print("PASS: Independent idempotent clearing")

    for name in (
        "other",
        "empty",
        "concurrent",
        "large",
        "clipboard",
    ):
        clear(name)

    assert not list(namespace.iterdir())

    assert json.loads(
        invoke("--inspect").stdout
    ) == clipboard_before

    invoke("--clear")

    assert list(store.iterdir()) == [
        namespace
    ]

    print("PASS: Complete report release")
    print("PASS: No abandoned preparation files")

print("===== NATIVE BATCH CLI ACCEPTANCE PASSED =====")
