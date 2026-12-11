#!/usr/bin/env python3
"""Verify clipboard backend descriptor isolation."""

import os
import subprocess
import tempfile
from pathlib import Path

C = Path(__file__).resolve().parents[1] / "bin/c"

BACKENDS = ("xclip", "xsel", "wl-copy", "pbcopy")

MOCK = """#!/usr/bin/env python3
import os
import sys
import time

payload = sys.stdin.buffer.read()

with open(os.environ["CAPTURE"], "wb") as stream:
    stream.write(payload)

if os.environ.get("BACKEND_FAIL") == "1":
    print("backend failure fixture", file=sys.stderr)
    sys.exit(23)

print("backend stdout fixture", flush=True)
print("backend stderr fixture", file=sys.stderr, flush=True)

if os.fork() == 0:
    # Simulate persistent clipboard ownership.
    # A finite lifetime ensures test cleanup.
    time.sleep(2)
    os._exit(0)

os._exit(0)
"""

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    mock = root / "mock"
    mock.mkdir()

    for backend in BACKENDS:
        path = mock / backend
        path.write_text(MOCK)
        path.chmod(0o700)

    env = os.environ.copy()
    env.update({
        "PATH": str(mock) + ":" + env["PATH"],
        "TMPDIR": str(root),
        "DISPLAY": ":fixture",
        "WAYLAND_DISPLAY": "fixture",
        "CAPTURE": str(root / "payload"),
    })

    payload = b"Jarri lifecycle fixture\n"

    for backend in BACKENDS:
        args = [
            str(C),
            "--clipboard",
            "--backend", backend,
        ]

        result = subprocess.run(
            args,
            input=payload,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=env,
            timeout=1.5,
        )

        assert result.returncode == 0, backend
        assert (root / "payload").read_bytes() == payload
        assert b"backend stdout fixture" in result.stdout
        assert b"backend stderr fixture" in result.stderr

        print(
            f"PASS: {backend} payload, diagnostics, "
            "persistent descendant and EOF",
            flush=True,
        )

        failure = subprocess.run(
            args,
            input=payload,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env={**env, "BACKEND_FAIL": "1"},
            timeout=1.5,
        )

        assert failure.returncode == 23, (
            backend, failure.returncode
        )
        assert b"backend failure fixture" in failure.stderr

        print(
            f"PASS: {backend} failure status and diagnostics",
            flush=True,
        )

print("PASS: All backend lifecycle tests")
