#!/usr/bin/env python3

"""Native non-interactive command capture acceptance."""

import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
python = sys.executable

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
    prefix="catcopy-command-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", code=0):
        result = subprocess.run(
            [binary, *map(str, args)],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
        )

        assert result.returncode == code, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def identity():
        return json.loads(
            invoke("--inspect").stdout
        )["id"]

    invoke("--copy", data=b"previous")

    result = invoke(
        "--copy", "--",
        python, "-c",
        "import sys; sys.stdout.buffer.write(b'Jarri\\x00\\xff')",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert invoke("--paste").stdout == b"Jarri\x00\xff"

    print("PASS: Native binary command stdout capture")

    result = invoke(
        "--copy", "--",
        python, "-c",
        "import sys; print('output'); "
        "sys.stderr.write('diagnostic\\n')",
    )

    assert result.stdout == b""
    assert result.stderr == b"diagnostic\n"

    assert invoke("--paste").stdout == b"output\n"

    print("PASS: Command stderr remains independent")

    previous = identity()

    result = invoke(
        "--copy", "--",
        python, "-c",
        "import sys; print('failed output'); "
        "sys.stderr.write('failure\\n'); sys.exit(42)",
        code=42,
    )

    assert result.stdout == b""
    assert result.stderr == b"failure\n"

    assert identity() == previous

    assert invoke("--paste").stdout == b"output\n"

    print("PASS: Failed command preserves clipboard")
    print("PASS: Original command exit status preserved")

    invoke("--copy", "--", "/bin/true")

    assert identity() == previous

    invoke(
        "--copy", "--", "/bin/false",
        code=1,
    )

    assert identity() == previous

    print("PASS: Empty stdout preserves previous selection")

    invoke(
        "--copy", "--",
        root / "nonexistent-executable",
        code=127,
    )

    denied = root / "not-executable"

    denied.write_text("#!/bin/sh\nexit 0\n")
    denied.chmod(0o600)

    invoke(
        "--copy", "--", denied,
        code=126,
    )

    assert identity() == previous

    print("PASS: Missing and non-executable commands")

    invoke(
        "--copy", "--",
        python, "-c",
        "import os, signal; "
        "os.kill(os.getpid(), signal.SIGTERM)",
        code=143,
    )

    assert identity() == previous

    print("PASS: Signal termination exit status")

    payload = bytes(range(256)) * 4096

    invoke(
        "--copy", "--",
        python, "-c",
        "import sys; "
        "sys.stdout.buffer.write(sys.stdin.buffer.read())",
        data=payload,
    )

    assert invoke("--paste").stdout == payload

    print("PASS: Command inherits stdin")

    argument = "literal ; $HOME $(false) * --copy Å"

    invoke(
        "--copy", "--",
        python, "-c",
        "import sys; sys.stdout.write(sys.argv[1])",
        argument,
    )

    assert invoke("--paste").stdout == argument.encode()

    print("PASS: Literal argument transport without shell expansion")

    invoke(
        "--copy",
        "--selection", "research",
        "--mime", "text/plain",
        "--",
        "/bin/printf", "%s", "research output",
    )

    assert invoke(
        "--paste",
        "--selection", "research",
        "--mime", "text/plain",
    ).stdout == b"research output"

    assert invoke("--paste").stdout == argument.encode()

    print("PASS: Typed named command capture")

    previous = identity()

    marker = root / "must-not-exist"

    for args in (
        ("--copy", "--"),
        ("--paste", "--", "/bin/touch", marker),
        ("--copy", "--once", "--", "/bin/touch", marker),
        (
            "--copy", "--selection", "../outside",
            "--", "/bin/touch", marker,
        ),
    ):
        result = subprocess.run(
            [binary, *map(str, args)],
            capture_output=True,
            env=environment,
            timeout=5,
        )

        assert result.returncode != 0

    assert not marker.exists()
    assert identity() == previous

    print("PASS: Invalid operations rejected before command execution")

    size = 16 * 1024 * 1024

    invoke(
        "--copy", "--",
        python, "-c",
        "import sys; "
        "chunk = bytes(range(256)) * 256; "
        "[sys.stdout.buffer.write(chunk) for _ in range(256)]",
    )

    expected = bytes(range(256)) * (size // 256)

    assert invoke("--paste").stdout == expected

    print("PASS: Exact 16 MiB streaming command output")

    previous = identity()

    invoke(
        "--copy", "--",
        python, "-c",
        "import sys; "
        "chunk = b'X' * 65536; "
        "[sys.stdout.buffer.write(chunk) for _ in range(256)]; "
        "sys.exit(17)",
        code=17,
    )

    assert identity() == previous
    assert invoke("--paste").stdout == expected

    print("PASS: Large failed output never replaces clipboard")

    assert len(list(store.iterdir())) == 2

    invoke("--clear")

    invoke("--clear", "--selection", "research")

    assert not list(store.iterdir())

    print("PASS: No residual failed-command publications")

print("===== COMMAND CAPTURE CLI ACCEPTANCE PASSED =====")
