#!/usr/bin/env python3

"""Independent-process multi-representation acceptance."""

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
    prefix="catcopy-bundle-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    plain = root / "plain.txt"
    html = root / "document.html"
    binary_file = root / "binary.dat"

    plain.write_bytes(b"Jarri Research")
    html.write_bytes(b"<b>Jarri Research</b>")

    binary_payload = bytes(range(256)) * 4096

    binary_file.write_bytes(binary_payload)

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

    bundle = (
        "--copy",
        "--representation", "text/plain", plain,
        "--representation", "text/html", html,
        "--representation",
        "application/octet-stream", binary_file,
    )

    invoke(*bundle)

    assert invoke("--types") == (
        b"text/plain\n"
        b"text/html\n"
        b"application/octet-stream\n"
    )

    print("PASS: Ordered representation discovery")

    assert invoke("--paste") == plain.read_bytes()

    print("PASS: First representation is default")

    assert invoke(
        "--paste", "--mime", "text/html",
    ) == html.read_bytes()

    assert invoke(
        "--mime", "application/octet-stream", "--paste",
    ) == binary_payload

    print("PASS: Exact direct representation retrieval")

    invoke("--paste", "--mime", "image/png", success=False)

    print("PASS: Missing representation emits no payload")

    for arguments in (
        (
            "--copy",
            "--representation", "text/plain", plain,
            "--representation", "TEXT/PLAIN", html,
        ),
        (
            "--copy",
            "--representation", "text/plain", plain,
            "--representation", "text/html", root / "missing",
        ),
        (
            "--copy",
            "--representation", "text/plain", root,
        ),
        (
            "--copy", "--mime", "text/plain",
            "--representation", "text/plain", plain,
        ),
        (
            "--paste",
            "--representation", "text/plain", plain,
        ),
    ):
        invoke(*arguments, success=False)

    assert invoke("--paste") == plain.read_bytes()

    print("PASS: Invalid bundle publication preserves clipboard")

    assert len(list(store.iterdir())) == 1

    print("PASS: Complete bundle occupies one store entry")

    invoke("--copy", data=b"ordinary bytes")

    assert invoke("--types") == b"application/octet-stream\n"
    assert invoke("--paste") == b"ordinary bytes"

    invoke(*bundle)

    assert invoke("--paste") == plain.read_bytes()

    print("PASS: Single and bundle formats replace each other")

    invoke(
        "--selection", "research",
        *bundle,
    )

    invoke("--copy", data=b"independent selection")

    assert invoke(
        "--selection", "research",
        "--paste", "--mime", "text/html",
    ) == html.read_bytes()

    print("PASS: Independent named representation bundles")

    def writer(index):
        if index % 2:
            invoke(*bundle)
        else:
            invoke(
                "--copy",
                data=b"ordinary bytes",
            )

    def reader():
        observed = invoke("--paste")

        assert observed in (
            b"ordinary bytes",
            b"Jarri Research",
            b"independent selection",
        )

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8,
    ) as executor:

        futures = []

        for index in range(32):
            futures.append(
                executor.submit(writer, index)
            )

            futures.append(
                executor.submit(reader)
            )

        for future in futures:
            future.result()

    print("PASS: Concurrent cross-format replacement")

    assert len(list(store.iterdir())) == 2

    invoke("--clear")
    invoke("--clear", "--selection", "research")

    assert not list(store.iterdir())

    print("PASS: Complete bundle release")

print("===== BUNDLE CLI ACCEPTANCE PASSED =====")
