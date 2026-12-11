#!/usr/bin/env python3

"""Qualify automatic storage using an isolated selection."""

import os
import subprocess
import sys
import uuid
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

uid = os.geteuid()
runtime = Path(f"/run/user/{uid}")

expected = (
    runtime / "catcopy"
    if runtime.is_dir()
    else Path(f"/tmp/catcopy-native-{uid}")
)

name = f"qualification-{uuid.uuid4().hex}"

entry = expected / f".selection-name-{name}"

payload = bytes(range(256)) * 4096 + b"\x00\xff"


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


def clipboard(operation, **kwargs):
    return invoke(
        operation,
        "--selection",
        name,
        **kwargs,
    )


try:
    assert clipboard("--copy", data=payload) == b""
    assert clipboard("--paste") == payload

    print("PASS: Automatic headless clipboard")

    stat = expected.stat()

    assert stat.st_uid == uid
    assert stat.st_mode & 0o7777 == 0o700

    assert entry.is_file()
    assert entry.stat().st_size == len(payload) + 64

    print(f"PASS: Correct native location: {expected}")
    print("PASS: Private ownership and permissions")

    assert invoke(
        "--store", expected,
        "--selection", name,
        "--paste",
    ) == payload

    print("PASS: Explicit and automatic store interoperability")

    alternate_environment = environment.copy()

    alternate_environment.update({
        "XDG_RUNTIME_DIR": "/nonexistent-session-directory",
        "DISPLAY": ":invalid",
        "WAYLAND_DISPLAY": "invalid",
    })

    assert clipboard(
        "--paste",
        env=alternate_environment,
    ) == payload

    print("PASS: Session-independent discovery")

    assert clipboard("--clear") == b""

    clipboard("--paste", success=False)

    assert not entry.exists()

    print("PASS: Qualification selection released")

finally:
    if entry.exists():
        invoke(
            "--store", expected,
            "--selection", name,
            "--clear",
        )

print("===== DEFAULT CLIPBOARD ACCEPTANCE PASSED =====")
