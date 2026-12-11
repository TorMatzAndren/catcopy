#!/usr/bin/env python3

"""Identity-bound native clipboard retrieval."""

import concurrent.futures
import json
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
    prefix="catcopy-conditional-",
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

    def identity(*args):
        return json.loads(
            invoke("--inspect", *args)
        )["id"]

    original = bytes(range(256)) * 4096

    invoke("--copy", data=original)

    first = identity()

    assert invoke(
        "--paste", "--id", first,
    ) == original

    assert invoke(
        "--id", first, "--paste",
    ) == original

    print("PASS: Exact identity-bound binary retrieval")
    print("PASS: Flexible argument ordering")

    invoke("--copy", data=original)

    second = identity()

    assert first != second

    invoke(
        "--paste", "--id", first,
        success=False,
    )

    assert invoke(
        "--paste", "--id", second,
    ) == original

    print("PASS: Repeated content retains independent identity")
    print("PASS: Stale identity rejected before payload output")

    invoke(
        "--copy",
        "--selection", "research",
        data=original,
    )

    named = identity(
        "--selection", "research",
    )

    invoke(
        "--paste", "--id", named,
        success=False,
    )

    assert invoke(
        "--paste",
        "--selection", "research",
        "--id", named,
    ) == original

    print("PASS: Named selection identity isolation")

    plain = root / "plain.txt"
    html = root / "document.html"

    plain.write_bytes(b"Jarri")
    html.write_bytes(b"<b>Jarri</b>")

    invoke(
        "--copy",
        "--representation", "text/plain", plain,
        "--representation", "text/html", html,
    )

    bundle_id = identity()

    assert invoke(
        "--paste",
        "--id", bundle_id,
        "--mime", "text/html",
    ) == html.read_bytes()

    invoke(
        "--paste",
        "--id", bundle_id,
        "--mime", "image/png",
        success=False,
    )

    print("PASS: Identity-bound representation retrieval")

    for args in (
        ("--paste", "--id"),
        ("--paste", "--id", "invalid"),
        ("--paste", "--id", "A" * 32),
        ("--paste", "--id", bundle_id, "--id", bundle_id),
        ("--copy", "--id", bundle_id),
        ("--clear", "--id", bundle_id),
        ("--types", "--id", bundle_id),
        ("--inspect", "--id", bundle_id),
        ("--watch", "--id", bundle_id),
    ):
        invoke(*args, success=False)

    assert identity() == bundle_id

    print("PASS: Invalid identity options preserve selection")

    # Competing writers and readers.
    #
    # Successful conditional retrieval must always
    # correspond to the identity inspected by that reader.

    payloads = [
        b"A" * 65539,
        b"B" * 65539,
        b"C" * 65539,
    ]

    import hashlib

    invoke("--copy", data=payloads[0])

    def writer(index):
        invoke(
            "--copy",
            data=payloads[index % len(payloads)],
        )

    def reader():
        metadata = json.loads(invoke("--inspect"))
        expected = metadata["representations"][0]

        result = subprocess.run(
            [
                binary,
                "--paste",
                "--id",
                metadata["id"],
            ],
            capture_output=True,
            env=environment,
            timeout=5,
        )

        if result.returncode == 0:
            assert not result.stderr

            assert len(result.stdout) == (
                expected["byte_count"]
            )

            assert hashlib.sha256(
                result.stdout
            ).hexdigest() == expected["sha256"]

            return "matched"

        assert result.stdout == b""

        assert (
            b"no longer current"
            in result.stderr
        ), result.stderr

        return "stale"

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8,
    ) as executor:

        writes = []
        reads = []

        for index in range(64):
            writes.append(
                executor.submit(writer, index)
            )

            reads.append(
                executor.submit(reader)
            )

        for future in writes:
            future.result()

        results = [
            future.result()
            for future in reads
        ]

    print(
        "Concurrent conditional reads: "
        f"{results.count('matched')} matched, "
        f"{results.count('stale')} rejected as stale"
    )

    print("PASS: Concurrent retrieval preserves identity integrity")

    last = identity()

    invoke("--clear")

    invoke(
        "--paste", "--id", last,
        success=False,
    )

    invoke(
        "--clear",
        "--selection", "research",
    )

    assert not list(store.iterdir())

    print("PASS: Complete release without residual entries")

print("===== CONDITIONAL CLI ACCEPTANCE PASSED =====")
