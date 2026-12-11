#!/usr/bin/env python3

"""Compare native explicit stdout with installed CatCopy."""

import hashlib
import os
import subprocess
import sys
import tempfile
from pathlib import Path

legacy = str(Path(sys.argv[1]).resolve())
native = str(Path(sys.argv[2]).resolve())

environment = os.environ.copy()

for name in (
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
):
    environment.pop(name, None)


def invoke(binary, arguments, directory, data=b""):
    return subprocess.run(
        [binary, *arguments],
        cwd=directory,
        input=data,
        capture_output=True,
        env=environment,
        timeout=5,
    )


def compare(label, arguments, directory, data=b""):
    old = invoke(
        legacy, arguments, directory, data,
    )

    new = invoke(
        native, arguments, directory, data,
    )

    if old.returncode != 0 or new.returncode != 0:
        raise AssertionError(
            f"{label}: unexpected exit status\n"
            f"legacy={old.returncode}: {old.stderr!r}\n"
            f"native={new.returncode}: {new.stderr!r}"
        )

    if old.stdout != new.stdout:
        print(f"FAIL: {label}")
        print(f"Legacy length: {len(old.stdout)}")
        print(f"Native length: {len(new.stdout)}")
        print(f"Legacy SHA256: {hashlib.sha256(old.stdout).hexdigest()}")
        print(f"Native SHA256: {hashlib.sha256(new.stdout).hexdigest()}")

        limit = min(len(old.stdout), len(new.stdout))

        offset = next(
            (
                index for index in range(limit)
                if old.stdout[index] != new.stdout[index]
            ),
            limit,
        )

        print(f"First different offset: {offset}")
        print(f"Legacy bytes: {old.stdout[offset:offset+160]!r}")
        print(f"Native bytes: {new.stdout[offset:offset+160]!r}")

        raise AssertionError("Output compatibility mismatch")

    assert old.stderr == new.stderr, (
        label,
        old.stderr,
        new.stderr,
    )

    print(
        f"PASS: {label}"
        f" ({len(new.stdout)} exact output bytes)"
    )


with tempfile.TemporaryDirectory(
    prefix="catcopy-legacy-stdout-",
) as temporary:

    root = Path(temporary)

    fixtures = {
        "empty.txt": b"",
        "plain.txt": b"first line\nsecond line\n",
        "unterminated.txt": b"no final newline",
        "spaces in name.txt": b"filename with spaces\n",
        "unicode.txt": "Åäö — CatCopy\n".encode(),
        "binary.bin": bytes(range(256)) * 4096,
        "crlf.txt": b"first\r\nsecond\r\n",
    }

    for name, content in fixtures.items():
        (root / name).write_bytes(content)

    compare(
        "Empty stdin",
        ["--stdout"],
        root,
    )

    compare(
        "Text stdin",
        ["--stdout"],
        root,
        b"Jarri native terminal transport\n",
    )

    compare(
        "Binary stdin",
        ["--stdout"],
        root,
        bytes(range(256)) * 4096,
    )

    compare(
        "UTF-8 stdin",
        ["--stdout"],
        root,
        "Åäö — native transport\n".encode(),
    )

    for name in fixtures:
        compare(
            f"Single file: {name}",
            ["--stdout", name],
            root,
        )

    compare(
        "Absolute file path",
        ["--stdout", str(root / "plain.txt")],
        root,
    )

    compare(
        "Multiple text files",
        [
            "--stdout",
            "plain.txt",
            "unterminated.txt",
            "empty.txt",
        ],
        root,
    )

    compare(
        "Mixed text and binary files",
        [
            "--stdout",
            "plain.txt",
            "binary.bin",
            "empty.txt",
        ],
        root,
    )

    compare(
        "Repeated file operand",
        ["--stdout", "plain.txt", "plain.txt"],
        root,
    )

    compare(
        "Explicit text framing",
        ["--stdout", "--text", "binary.bin"],
        root,
    )

    # Native extension: flexible option ordering.
    canonical = invoke(
        legacy,
        ["--stdout", "--text", "binary.bin"],
        root,
    )

    reversed_legacy = invoke(
        legacy,
        ["--text", "--stdout", "binary.bin"],
        root,
    )

    reversed_native = invoke(
        native,
        ["--text", "--stdout", "binary.bin"],
        root,
    )

    assert canonical.returncode == 0
    assert reversed_legacy.returncode != 0
    assert reversed_native.returncode == 0

    assert reversed_native.stdout == canonical.stdout
    assert reversed_native.stderr == canonical.stderr

    print(
        "PASS: Native extension: flexible option ordering"
    )

    for arguments in (
        ["--stdout", "missing.txt"],
        ["--stdout", "."],
    ):
        old = invoke(legacy, arguments, root)
        new = invoke(native, arguments, root)

        assert old.returncode != 0
        assert new.returncode != 0

        print(
            "PASS: Both implementations reject"
            f" {arguments[1]!r}"
        )

print("===== LEGACY STDOUT ACCEPTANCE PASSED =====")
