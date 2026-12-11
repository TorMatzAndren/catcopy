#!/usr/bin/env python3

"""Native clipboard metadata projection acceptance."""

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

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
    prefix="catcopy-inspect-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *map(str, args)],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
        )

        if success:
            assert result.returncode == 0, result.stderr
            assert not result.stderr, result.stderr
        else:
            assert result.returncode != 0
            assert result.stderr
            assert result.stdout == b""

        return result.stdout

    def inspect(*args):
        observed = json.loads(
            invoke("--inspect", *args)
        )

        assert observed["schema_version"] == 1
        assert observed["verified"] is False
        assert re.fullmatch(
            r"[0-9a-f]{32}",
            observed["id"],
        )

        entries = observed["representations"]

        assert entries
        assert entries[0]["default"] is True

        assert all(
            item["default"] is False
            for item in entries[1:]
        )

        return observed

    def assert_representation(
        metadata,
        declaration,
        payload,
    ):
        assert metadata["mime_type"] == declaration

        assert metadata["byte_count"] == len(payload)

        assert metadata["sha256"] == (
            hashlib.sha256(payload).hexdigest()
        )

    invoke("--inspect", success=False)

    print("PASS: Missing selection reported")

    content = bytes(range(256)) * 4096 + b"\x00\xff"

    invoke("--copy", data=content)

    first = inspect()

    assert first["selection"] == "clipboard"

    assert_representation(
        first["representations"][0],
        "application/octet-stream",
        content,
    )

    assert invoke("--paste") == content

    print("PASS: Exact binary metadata")

    assert inspect() == first

    print("PASS: Inspection preserves publication identity")

    invoke("--copy", data=content)

    second = inspect()

    assert first["id"] != second["id"]

    assert (
        first["representations"]
        == second["representations"]
    )

    print("PASS: Repeated content retains distinct copy identity")

    declaration = r'text/plain; name="a\"b.txt"'

    text = "Jarri Research — Åäö\n".encode()

    invoke(
        "--copy",
        "--selection", "research",
        "--mime", declaration,
        data=text,
    )

    named = inspect(
        "--selection", "research",
    )

    assert named["selection"] == "research"

    assert_representation(
        named["representations"][0],
        declaration,
        text,
    )

    assert inspect() == second

    print("PASS: Named selection and JSON escaping")

    plain = root / "plain.txt"
    html = root / "document.html"

    plain.write_bytes(b"Jarri Research")
    html.write_bytes(b"<b>Jarri Research</b>")

    invoke(
        "--copy",
        "--representation", "text/plain", plain,
        "--representation", "text/html", html,
    )

    bundle = inspect()
    entries = bundle["representations"]

    assert len(entries) == 2

    assert_representation(
        entries[0],
        "text/plain",
        plain.read_bytes(),
    )

    assert_representation(
        entries[1],
        "text/html",
        html.read_bytes(),
    )

    assert invoke("--paste") == plain.read_bytes()

    print("PASS: Complete ordered bundle metadata")

    invoke(
        "--copy",
        "--mime", "text/plain",
        data=b"",
    )

    empty = inspect()

    assert_representation(
        empty["representations"][0],
        "text/plain",
        b"",
    )

    print("PASS: Empty representation metadata")

    for arguments in (
        ("--inspect", "--copy"),
        ("--inspect", "--mime", "text/plain"),
        ("--inspect", "--selection", "../outside"),
        ("--inspect", "--representation", "text/plain", plain),
    ):
        invoke(*arguments, success=False)

    assert inspect() == empty

    print("PASS: Invalid inspection arguments preserve content")

    # Demonstrate the explicit verification boundary.
    invoke("--copy", data=b"original")

    original = inspect()

    path = store / ".selection-name-clipboard"

    stored = bytearray(path.read_bytes())
    stored[64] ^= 0xff

    path.write_bytes(stored)

    observed = inspect()

    assert observed == original

    assert observed["verified"] is False

    assert hashlib.sha256(
        invoke("--paste")
    ).hexdigest() != (
        observed["representations"][0]["sha256"]
    )

    print("PASS: Inspection distinguishes declared integrity from verification")

    invoke("--clear")

    invoke(
        "--clear",
        "--selection", "research",
    )

    assert not list(store.iterdir())

    print("PASS: Inspection creates no retained entries")

print("===== INSPECTION CLI ACCEPTANCE PASSED =====")
