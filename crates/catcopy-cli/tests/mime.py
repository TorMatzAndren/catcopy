#!/usr/bin/env python3

"""Native clipboard MIME acceptance."""

import concurrent.futures
import os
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
    prefix="catcopy-mime-",
) as temporary:

    store = Path(temporary)
    store.chmod(0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *args],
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

    payload = bytes(range(256)) * 4096 + b"\x00\xff"

    invoke("--copy", "--mime", "image/png", data=payload)

    assert invoke("--types") == b"image/png\n"

    assert invoke("--paste") == payload

    assert invoke(
        "--paste", "--mime", "image/png",
    ) == payload

    print("PASS: Typed binary copy, discovery and paste")

    invoke("--paste", "--mime", "image/jpeg", success=False)

    assert invoke("--paste") == payload

    print("PASS: MIME mismatch rejected before output")

    assert invoke(
        "--mime", "IMAGE/PNG", "--paste",
    ) == payload

    print("PASS: Case-insensitive type and subtype")

    declaration = 'text/plain; charset=UTF-8; name="report.txt"'

    text = "Jarri Research — Åäö\n".encode()

    invoke(
        "--mime", declaration,
        "--selection", "research",
        "--copy",
        data=text,
    )

    assert invoke(
        "--types", "--selection", "research",
    ) == (declaration + "\n").encode()

    assert invoke(
        "--selection", "research",
        "--paste", "--mime", declaration,
    ) == text

    assert invoke("--types") == b"image/png\n"

    print("PASS: Parameterized independent named selection")

    custom = "application/vnd.jarri.exec+json"

    invoke("--copy", "--mime", custom, data=b"{}")

    assert invoke("--types") == (custom + "\n").encode()

    assert invoke("--paste", "--mime", custom) == b"{}"

    print("PASS: Application-specific MIME declaration")

    for arguments in (
        ("--copy", "--mime", "invalid"),
        ("--copy", "--mime", "text/*"),
        ("--copy", "--mime"),
        ("--copy", "--mime", "text/plain",
         "--mime", "image/png"),
        ("--clear", "--mime", "text/plain"),
        ("--types", "--mime", "text/plain"),
    ):
        invoke(*arguments, success=False)

    assert invoke("--types") == (custom + "\n").encode()

    assert invoke("--paste") == b"{}"

    print("PASS: Invalid declarations preserve selection")

    invoke("--copy", data=payload)

    assert invoke("--types") == b"application/octet-stream\n"

    assert invoke(
        "--paste", "--mime", "application/octet-stream",
    ) == payload

    print("PASS: Original untyped format remains supported")

    invoke("--copy", "--mime", "text/plain", data=b"")

    assert invoke("--types") == b"text/plain\n"

    assert invoke("--paste") == b""

    print("PASS: Typed empty payload")

    # Verify atomic agreement between the declaration
    # and bytes through a single typed paste operation.
    representations = [
        ("application/vnd.jarri.fixture-a", b"A" * 65539),
        ("application/vnd.jarri.fixture-b", b"B" * 65539),
    ]

    invoke(
        "--copy", "--mime", representations[0][0],
        data=representations[0][1],
    )

    def writer(index):
        mime, content = representations[index % 2]

        invoke("--copy", "--mime", mime, data=content)

    def reader(index):
        mime, content = representations[index % 2]

        result = subprocess.run(
            [binary, "--paste", "--mime", mime],
            capture_output=True,
            env=environment,
            timeout=5,
        )

        if result.returncode == 0:
            assert result.stdout == content
            assert not result.stderr
        else:
            assert result.stdout == b""
            assert b"representation is unavailable" in result.stderr

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8,
    ) as executor:

        futures = []

        for index in range(32):
            futures.append(executor.submit(writer, index))
            futures.append(executor.submit(reader, index))

        for future in futures:
            future.result()

    print("PASS: Concurrent typed replacement and retrieval")

    assert len(list(store.iterdir())) == 2

    invoke("--clear")
    invoke("--clear", "--selection", "research")

    assert not list(store.iterdir())

    invoke("--types", success=False)

    print("PASS: Typed selections released")
    print("PASS: No residual metadata or payload files")

print("===== MIME CLI ACCEPTANCE PASSED =====")
