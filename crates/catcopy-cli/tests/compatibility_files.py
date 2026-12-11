#!/usr/bin/env python3

"""Compatibility file-source publication qualification."""

import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-files-",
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

    fixtures = {
        "plain.txt": b"plain text\n",
        "unicode.txt": "åäö\n".encode(),
        "empty.txt": b"",
        "binary.dat": bytes(range(256)),
        "spaces #%.txt": b"special filename",
        "large.txt": b"A" * (16 * 1048576),
    }

    for name, data in fixtures.items():
        (root / name).write_bytes(data)

    def invoke(program, *args, data=b"", success=True):
        result = subprocess.run(
            [str(program), *args],
            cwd=root,
            env=environment,
            input=data,
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert (
            result.returncode == 0
        ) == success, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def capture(*args, **kwargs):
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

    def paste():
        return native("--paste")

    def inspect():
        return json.loads(native("--inspect"))

    def types():
        return native("--types").splitlines()

    def framed(*files):
        return native("--stdout", *files)

    def uris(*files):
        return native("--file-uris", *files)

    for name in (
        "plain.txt",
        "unicode.txt",
        "empty.txt",
        "spaces #%.txt",
    ):
        result = capture(name)

        assert result.stdout == b""

        assert result.stderr == (
            b"Copied to clipboard\n"
            b"Captured file(s): "
            + os.fsencode(name)
            + b"\n"
        )

        assert paste() == framed(name)

        assert types() == [
            b"text/plain;charset=utf-8"
        ]

        print(f"PASS: Automatic text publication: {name}")

    result = capture(
        "plain.txt",
        "unicode.txt",
        "plain.txt",
    )

    assert result.stdout == b""

    assert paste() == framed(
        "plain.txt",
        "unicode.txt",
        "plain.txt",
    )

    print("PASS: Multiple text operands preserve order")

    result = capture("binary.dat")

    assert result.stdout == b""

    assert result.stderr == (
        b"Copied file reference(s): binary.dat\n"
    )

    assert paste() == uris("binary.dat")
    assert types() == [b"text/uri-list"]

    assert native(
        "--paste", "--mime", "text/uri-list",
    ) == paste()

    print("PASS: Automatic binary file-reference publication")

    capture(
        "plain.txt",
        "binary.dat",
        "spaces #%.txt",
    )

    assert paste() == uris(
        "plain.txt",
        "binary.dat",
        "spaces #%.txt",
    )

    assert types() == [b"text/uri-list"]

    print("PASS: Mixed selections preserve every file reference")

    capture(
        "--file",
        "plain.txt",
        "empty.txt",
    )

    assert paste() == uris(
        "plain.txt",
        "empty.txt",
    )

    assert types() == [b"text/uri-list"]

    print("PASS: Explicit file-reference override")

    capture(
        "--text",
        "binary.dat",
    )

    assert paste() == framed("binary.dat")

    assert types() == [
        b"application/octet-stream"
    ]

    print("PASS: Forced text framing preserves arbitrary bytes")

    capture(
        "--text",
        "plain.txt",
    )

    assert types() == [
        b"text/plain;charset=utf-8"
    ]

    print("PASS: Valid forced text retains textual MIME")

    before = inspect()

    for arguments in (
        ("--stdout", "binary.dat"),
        ("binary.dat", "--stdout"),
        ("--text", "--stdout", "binary.dat"),
        ("--stdout", "--text", "binary.dat"),
    ):
        result = capture(*arguments)

        assert result.stdout == framed("binary.dat")

        assert result.stderr == (
            b"Captured file(s): binary.dat\n"
        )

        assert inspect() == before

    print("PASS: Legacy explicit stdout file transport")

    result = capture(
        "--quiet",
        "plain.txt",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert paste() == framed("plain.txt")

    print("PASS: Quiet file publication")

    before = inspect()

    result = capture(
        "--stdout", "--quiet",
        "plain.txt",
    )

    assert result.stdout == framed("plain.txt")
    assert result.stderr == b""
    assert inspect() == before

    print("PASS: Quiet stdout transport")

    capture(
        "large.txt",
        "--clipboard",
        "--quiet",
    )

    assert paste() == framed("large.txt")

    print("PASS: Exact 16 MiB file capture")

    raw_name = b"invalid-name-\xff.txt"

    raw_path = (
        os.fsencode(root)
        + b"/"
        + raw_name
    )

    with open(raw_path, "wb") as stream:
        stream.write(b"text content")

    capture(raw_name)

    assert paste() == framed(raw_name)

    assert types() == [
        b"application/octet-stream"
    ]

    capture(
        "--file",
        raw_name,
    )

    assert paste() == uris(raw_name)
    assert types() == [b"text/uri-list"]

    print("PASS: Non-UTF-8 filename bytes preserved")

    before = inspect()

    os.mkfifo(root / "fifo")

    for arguments in (
        ("--file",),
        ("--text",),
        ("--file", "--text", "plain.txt"),
        ("--file", "--stdout", "plain.txt"),
        ("plain.txt", "missing"),
        ("plain.txt", "."),
        ("plain.txt", "fifo"),
        ("--clipboard", "--stdout", "plain.txt"),
        ("--quiet", "--verbose", "plain.txt"),
    ):
        result = capture(
            *arguments,
            success=False,
        )

        assert result.stdout == b""
        assert result.stderr

        assert inspect() == before

    print("PASS: Invalid file requests preserve clipboard")

    # The source files themselves must remain untouched.
    for name, expected in fixtures.items():
        assert (
            root / name
        ).read_bytes() == expected

    print("PASS: Original source files unchanged")

    native("--clear")

    assert not list(store.iterdir())

    print("PASS: Complete publication and preparation release")

print("===== COMPATIBILITY FILE ACCEPTANCE PASSED =====")
