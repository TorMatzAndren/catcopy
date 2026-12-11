#!/usr/bin/env python3

"""Native clipboard acceptance across independent processes."""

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


def invoke(*args, data=b"", success=True, env=None):
    result = subprocess.run(
        [binary, *map(str, args)],
        input=data,
        capture_output=True,
        env=environment if env is None else env,
        timeout=5,
    )

    if success:
        assert result.returncode == 0, result.stderr
        assert not result.stderr, result.stderr
    else:
        assert result.returncode != 0
        assert result.stderr

    return result.stdout


with tempfile.TemporaryDirectory(
    prefix="catcopy-native-clipboard-",
) as temporary:

    store = Path(temporary)
    store.chmod(0o700)

    invalid_environment = environment.copy()

    invalid_environment["CATCOPY_STORE"] = str(
        store / "missing"
    )

    invoke(
        "--copy",
        data=b"invalid configuration",
        success=False,
        env=invalid_environment,
    )

    assert not list(store.iterdir())

    print("PASS: Invalid explicit store fails without fallback")

    environment["CATCOPY_STORE"] = str(store)

    text = "Hello Jarri — Åäö\n".encode()

    assert invoke("--copy", data=text) == b""
    assert invoke("--paste") == text

    print("PASS: Native headless copy and paste")

    payload = bytes(range(256)) * 4096 + b"\x00\xff"

    assert invoke("--copy", data=payload) == b""
    assert invoke("--paste") == payload

    print("PASS: Arbitrary binary clipboard content")

    assert len(list(store.iterdir())) == 1

    print("PASS: Previous clipboard content released")

    assert invoke(
        "--selection", "research", "--copy",
        data=b"manuscript",
    ) == b""

    assert invoke(
        "--copy", "--selection", "engineering",
        data=b"build log",
    ) == b""

    assert invoke(
        "--paste", "--selection", "research",
    ) == b"manuscript"

    assert invoke(
        "--selection", "engineering", "--paste",
    ) == b"build log"

    assert invoke("--paste") == payload

    print("PASS: Independent named selections")
    print("PASS: Flexible option ordering")

    for arguments in (
        ("--copy", "--paste"),
        ("--copy", "--copy"),
        ("--selection", "research"),
        ("--selection", "../outside", "--copy"),
        ("--copy", "--selection"),
        ("--paste", "--unknown"),
        ("--copy", "--selection", "a", "--selection", "b"),
        ("--copy", "--store"),
    ):
        invoke(*arguments, success=False)

    assert invoke("--paste") == payload

    print("PASS: Invalid operations preserve existing content")

    with tempfile.TemporaryDirectory(
        prefix="catcopy-explicit-store-",
    ) as explicit:

        Path(explicit).chmod(0o700)

        assert invoke(
            "--store", explicit, "--copy",
            data=b"separate store",
        ) == b""

        assert invoke(
            "--paste", "--store", explicit,
        ) == b"separate store"

        assert invoke("--paste") == payload

        invoke("--clear", "--store", explicit)

        assert not list(Path(explicit).iterdir())

    print("PASS: Explicit store overrides environment")

    assert invoke("--copy", data=b"") == b""
    assert invoke("--paste") == b""

    print("PASS: Empty clipboard payload supported")

    # Real independent writer and reader processes.
    values = [
        bytes([value]) * 65539
        for value in range(17)
    ]

    invoke("--copy", data=values[0])

    def writer(value):
        assert invoke(
            "--copy",
            data=value,
        ) == b""

    def reader():
        content = invoke("--paste")

        assert len(content) == 65539
        assert content == bytes([content[0]]) * len(content)
        assert content[0] < len(values)

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8,
    ) as executor:

        futures = []

        for value in values[1:]:
            futures.append(
                executor.submit(writer, value)
            )

            for _ in range(3):
                futures.append(
                    executor.submit(reader)
                )

        for future in futures:
            future.result()

    assert len(list(store.iterdir())) == 3

    print("PASS: Concurrent independent process replacement")
    print("PASS: Concurrent readers receive complete payloads")
    print("PASS: No accumulation after concurrent replacement")

    assert invoke("--clear") == b""
    assert invoke("--clear") == b""

    invoke("--paste", success=False)

    assert invoke(
        "--paste", "--selection", "research",
    ) == b"manuscript"

    print("PASS: Clearing default leaves named selections intact")

    invoke("--clear", "--selection", "research")
    invoke("--selection", "engineering", "--clear")

    assert not list(store.iterdir())

    print("PASS: All selections released")
    print("PASS: No residual clipboard entries")

print("===== NATIVE CLIPBOARD ACCEPTANCE PASSED =====")
