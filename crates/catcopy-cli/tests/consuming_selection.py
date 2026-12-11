#!/usr/bin/env python3

"""Atomic native consuming retrieval acceptance."""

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
    prefix="catcopy-consuming-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def execute(*args, data=b""):
        return subprocess.run(
            [binary, *map(str, args)],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
        )

    def invoke(*args, data=b"", success=True):
        result = execute(*args, data=data)

        if success:
            assert result.returncode == 0, result.stderr
            assert not result.stderr, result.stderr
        else:
            assert result.returncode != 0
            assert result.stderr
            assert result.stdout == b""

        return result.stdout

    def identity():
        return json.loads(
            invoke("--inspect")
        )["id"]

    payload = bytes(range(256)) * 4096 + b"\x00\xff"

    invoke("--copy", data=payload)

    assert invoke("--paste") == payload
    assert invoke("--paste") == payload

    print("PASS: Ordinary paste remains non-consuming")

    assert invoke("--paste", "--once") == payload

    invoke("--paste", success=False)
    invoke("--paste", "--once", success=False)

    assert not list(store.iterdir())

    print("PASS: Exact consuming binary retrieval")
    print("PASS: Consumed selection is unavailable")

    invoke("--copy", data=b"first")

    old = identity()

    invoke("--copy", data=b"second")

    current = identity()

    invoke(
        "--paste", "--once", "--id", old,
        success=False,
    )

    assert identity() == current

    assert invoke(
        "--once", "--id", current, "--paste",
    ) == b"second"

    print("PASS: Identity-bound consumption")
    print("PASS: Stale identity preserves selection")
    print("PASS: Flexible argument ordering")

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

    invoke(
        "--paste", "--once", "--mime", "image/png",
        success=False,
    )

    assert identity() == bundle_id

    assert invoke(
        "--paste", "--once",
        "--mime", "text/html",
        "--id", bundle_id,
    ) == html.read_bytes()

    invoke("--types", success=False)

    print("PASS: MIME constraints preserve unmatched bundles")
    print("PASS: Consuming one representation releases bundle")

    invoke(
        "--copy",
        "--selection", "research",
        data=b"research",
    )

    invoke("--copy", data=b"ordinary")

    assert invoke(
        "--paste", "--once",
    ) == b"ordinary"

    assert invoke(
        "--paste", "--selection", "research",
    ) == b"research"

    print("PASS: Independent named selection lifecycle")

    invoke("--copy", data=b"")

    assert invoke("--paste", "--once") == b""

    invoke("--inspect", success=False)

    print("PASS: Empty publication consumption")

    invoke("--copy", data=b"protected")

    before = identity()

    for args in (
        ("--once",),
        ("--copy", "--once"),
        ("--clear", "--once"),
        ("--inspect", "--once"),
        ("--types", "--once"),
        ("--watch", "--once"),
        ("--paste", "--once", "--once"),
    ):
        invoke(*args, success=False)

    assert identity() == before

    print("PASS: Invalid consumption arguments preserve content")

    # Actual independent competing processes.
    for round_number in range(8):
        invoke("--copy", data=payload)

        expected = identity()

        def consumer():
            return execute(
                "--paste",
                "--once",
                "--id", expected,
            )

        with concurrent.futures.ThreadPoolExecutor(
            max_workers=16,
        ) as executor:

            results = list(
                executor.map(
                    lambda _: consumer(),
                    range(16),
                )
            )

        winners = [
            result for result in results
            if result.returncode == 0
        ]

        losers = [
            result for result in results
            if result.returncode != 0
        ]

        assert len(winners) == 1
        assert len(losers) == 15

        assert winners[0].stdout == payload
        assert not winners[0].stderr

        assert all(
            result.stdout == b""
            and result.stderr
            for result in losers
        )

        invoke("--inspect", success=False)

    print("Competing consumers: 128")
    print("Successful claims: 8")
    print("Rejected claims: 120")

    print("PASS: Exactly one consumer per publication")

    # Linux's /dev/full provides a deterministic output
    # failure without depending on pipe timing.
    invoke("--copy", data=payload)

    with open("/dev/full", "wb") as destination:
        failure = subprocess.run(
            [binary, "--paste", "--once"],
            stdout=destination,
            stderr=subprocess.PIPE,
            env=environment,
            timeout=5,
        )

    assert failure.returncode != 0

    invoke("--inspect", success=False)

    print("PASS: Failed output does not restore consumed content")

    invoke(
        "--clear",
        "--selection", "research",
    )

    assert not list(store.iterdir())

    print("PASS: No residual consumed payload entries")

print("===== CONSUMPTION CLI ACCEPTANCE PASSED =====")
