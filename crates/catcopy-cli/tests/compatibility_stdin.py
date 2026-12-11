#!/usr/bin/env python3

"""Native compatibility entry-point qualification."""

import json
import os
import pty
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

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
    prefix="catcopy-compatibility-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    commands = root / "bin"
    commands.mkdir(mode=0o700)

    for name in ("c", "catcopy"):
        (commands / name).symlink_to(binary)

    environment["CATCOPY_STORE"] = str(store)

    environment["PATH"] = (
        str(commands)
        + os.pathsep
        + environment.get("PATH", "")
    )

    def invoke(
        executable,
        *args,
        data=b"",
        status=0,
    ):
        result = subprocess.run(
            [str(executable), *args],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=5,
        )

        assert result.returncode == status, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def paste():
        return invoke(
            binary,
            "--paste",
        ).stdout

    def inspect():
        return json.loads(
            invoke(binary, "--inspect").stdout
        )

    for name in ("c", "catcopy"):
        executable = commands / name

        result = invoke(
            executable,
            data=b"native compatibility stdin\n",
        )

        assert result.stdout == b""
        assert result.stderr == b""

        assert paste() == (
            b"native compatibility stdin\n"
        )

        print(f"PASS: {name} default headless capture")

    fixture = bytes(range(256)) * 4096

    result = invoke(
        commands / "c",
        data=fixture,
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste() == fixture

    print("PASS: Exact 1 MiB binary stdin capture")

    invoke(commands / "c")

    assert paste() == b""

    print("PASS: Empty stdin publication")

    result = invoke(
        commands / "c",
        "--verbose",
        data=b"verbose capture",
    )

    assert result.stdout == b""

    assert result.stderr == (
        b"Copied to clipboard\n"
        b"Captured stdin\n"
    )

    assert paste() == b"verbose capture"

    print("PASS: Legacy verbose stdin confirmations")

    result = invoke(
        commands / "c",
        "--quiet",
        "--clipboard",
        data=b"quiet capture",
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste() == b"quiet capture"

    print("PASS: Explicit quiet clipboard capture")

    before = inspect()

    for options in (
        ("--stdout",),
        ("--quiet", "--stdout"),
        ("--stdout", "--quiet"),
    ):
        result = invoke(
            commands / "c",
            *options,
            data=fixture,
        )

        assert result.stdout == fixture
        assert result.stderr == b""
        assert inspect() == before

    print("PASS: Exact stdout transport without clipboard mutation")

    result = invoke(
        commands / "c",
        "--stdout",
        "--verbose",
        data=b"stdout capture",
    )

    assert result.stdout == b"stdout capture"
    assert result.stderr == b"Captured stdin\n"
    assert inspect() == before

    print("PASS: Verbose stdout transport")

    # Native explicit operations remain accessible
    # using the familiar executable names.
    invoke(
        commands / "catcopy",
        "--copy",
        data=b"explicit native copy",
    )

    assert invoke(
        commands / "c",
        "--paste",
    ).stdout == b"explicit native copy"

    assert invoke(
        commands / "c",
        "--inspect",
    ).stdout == invoke(
        binary,
        "--inspect",
    ).stdout

    print("PASS: Native selection operations share compatibility storage")

    # Verify the established shell process-substitution
    # workflow, including combined stdout and stderr.
    payload = b"stdout line\nstderr line\n"

    previous_id = inspect()["id"]

    result = invoke(
        "/bin/bash",
        "-c",
        (
            "{ printf 'stdout line\\n'; "
            "printf 'stderr line\\n' >&2; } "
            "2>&1 | tee >(c)"
        ),
    )

    assert result.stdout == payload
    assert result.stderr == b""

    deadline = time.monotonic() + 3

    while inspect()["id"] == previous_id:
        assert time.monotonic() < deadline
        time.sleep(0.005)

    assert paste() == payload

    print("PASS: Real tee process-substitution workflow")

    before = inspect()

    for options in (
        ("--stdout", "--clipboard"),
        ("--quiet", "--verbose"),
        ("--not-supported",),
        ("--to", "invalid host"),
        ("--batch", "report", "--unknown"),
    ):
        result = invoke(
            commands / "c",
            *options,
            data=b"must not replace clipboard",
            status=1,
        )

        assert result.stdout == b""
        assert result.stderr
        assert inspect() == before

    print("PASS: Unsupported and conflicting operations fail closed")

    master, slave = pty.openpty()

    try:
        result = subprocess.run(
            [str(commands / "c")],
            stdin=slave,
            capture_output=True,
            env=environment,
            timeout=5,
        )

        assert result.returncode == 1
        assert result.stdout == b""
        assert b"Usage:" in result.stderr
        assert inspect() == before

    finally:
        os.close(master)
        os.close(slave)

    print("PASS: Interactive invocation without input shows help")

    assert b"Usage:" in invoke(
        commands / "c",
        "--help",
    ).stdout

    assert b"catcopy 1.0.0-alpha.1" in invoke(
        commands / "catcopy",
        "--version",
    ).stdout

    print("PASS: Compatibility help and version")

    # The explicit native interface keeps its existing
    # destination-free behaviour.
    result = invoke(binary)

    assert b"CatCopy native data exchange" in result.stdout
    assert inspect() == before

    print("PASS: Native entry-point semantics preserved")

    invoke(commands / "c", "--clear")

    assert not list(store.iterdir())

    print("PASS: Complete native selection release")

print("===== COMPATIBILITY STDIN ACCEPTANCE PASSED =====")
