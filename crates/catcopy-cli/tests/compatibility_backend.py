#!/usr/bin/env python3

"""Native compatibility backend policy qualification."""

import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-backend-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    executable = root / "c"
    executable.symlink_to(binary)

    environment = os.environ.copy()

    for key in (
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "CATCOPY_PRIORITY",
    ):
        environment.pop(key, None)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(program, *args, data=b"", status=0):
        result = subprocess.run(
            [str(program), *args],
            env=environment,
            cwd=root,
            input=data,
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == status, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def c(*args, **kwargs):
        return invoke(
            executable,
            *args,
            **kwargs,
        )

    def native(*args, **kwargs):
        return invoke(
            binary,
            *args,
            **kwargs,
        ).stdout

    # Diagnostics must not initialize a store or
    # consume a capture payload.
    result = c("--backends")

    assert result.stdout == b""

    for expected in (
        b"Native backend: available",
        b"Selected auto backend: native",
        b"Graphical session required: no",
        b"External clipboard utility required: no",
        b"Resident clipboard service required: no",
        b"xclip: not integrated",
        b"wl-copy: not integrated",
    ):
        assert expected in result.stderr

    assert not list(store.iterdir())

    print("PASS: Headless backend diagnostics without storage mutation")

    for backend in ("native", "auto"):
        result = c(
            "--backend", backend,
            data=backend.encode(),
        )

        assert result.stdout == b""
        assert result.stderr == b""

        assert native("--paste") == backend.encode()

        print(f"PASS: Explicit {backend} backend selection")

    environment["DISPLAY"] = ":9999"
    environment["WAYLAND_DISPLAY"] = "unavailable"
    environment["CATCOPY_PRIORITY"] = "xclip,wl-copy"

    c(
        "--backend", "auto",
        data=b"native regardless of display",
    )

    assert native("--paste") == (
        b"native regardless of display"
    )

    print("PASS: Graphical environment cannot redirect native capture")

    before = native("--inspect")

    for backend in (
        "xclip",
        "xsel",
        "wl-copy",
        "pbcopy",
        "unknown",
    ):
        result = c(
            "--backend", backend,
            data=b"must not replace selection",
            status=1,
        )

        assert result.stdout == b""
        assert result.stderr

        assert native("--inspect") == before

    print("PASS: Unavailable legacy backends fail without publication")

    result = c(
        "--stdout",
        "--backend", "native",
        data=b"stdout remains independent",
    )

    assert result.stdout == (
        b"stdout remains independent"
    )

    assert native("--inspect") == before

    print("PASS: Explicit stdout remains independent")

    c(
        "--quiet",
        "--backend", "native",
        "--", "/bin/printf", "%s",
        "--backend",
    )

    assert native("--paste") == b"--backend"

    print("PASS: Command arguments remain literal")

    c(
        "--backend", "auto",
        "--batch", "research",
        "--raw", "--",
        "/bin/printf", "%s", "--backends",
    )

    assert native("--paste").endswith(
        b"===== OUTPUT =====\n--backends\n"
    )

    print("PASS: Batch compatibility shares backend policy")

    # Native option values are not interpreted as
    # compatibility backend selectors.
    c(
        "--copy",
        "--selection", "--backends",
        "--backend", "native",
        data=b"named selection",
    )

    assert native(
        "--paste",
        "--selection", "--backends",
    ) == b"named selection"

    print("PASS: Native option operands remain intact")

    before = native("--inspect")

    sentinel = root / "sentinel"

    for arguments in (
        ("--backend",),
        ("--backend", "native", "--backend", "auto"),
        ("--backends", "--backends"),
        ("--backends", "--copy"),
        (
            "--backend", "xclip",
            "--", "/bin/touch", str(sentinel),
        ),
        (
            "--backends",
            "--", "/bin/touch", str(sentinel),
        ),
    ):
        result = c(
            *arguments,
            status=1,
        )

        assert result.stdout == b""
        assert result.stderr

        assert native("--inspect") == before

    assert not sentinel.exists()

    print("PASS: Invalid backend requests rejected before execution")

    result = c("--backend", "native", "--backends")

    assert result.stdout == b""
    assert b"Selected auto backend: native" in result.stderr

    assert native("--inspect") == before

    print("PASS: Explicit backend reporting preserves clipboard")

    native("--batch", "research", "--clear")
    native("--clear", "--selection", "--backends")
    native("--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete selection and report release")

print("===== COMPATIBILITY BACKEND ACCEPTANCE PASSED =====")
