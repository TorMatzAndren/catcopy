#!/usr/bin/env python3

"""Committed batch snapshot qualification."""

import os
import stat
import subprocess
import sys
import tempfile

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
environment = os.environ.copy()

with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-path-",
) as temporary:

    root = Path(temporary)

    store = root / "store with spaces"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    namespace = store / ".batches"

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
            start_new_session=True,
        )

        assert (
            result.returncode == 0
        ) == success, (
            args,
            result.returncode,
            result.stderr,
        )

        return result.stdout

    def export(name):
        output = invoke(
            "--batch", name, "--path",
        )

        assert output.endswith(b"\n")

        return Path(
            os.fsdecode(output[:-1])
        )

    def show(name):
        return invoke(
            "--batch", name, "--show",
        )

    invoke("--copy", data=b"user clipboard")

    clipboard_before = invoke("--inspect")

    invoke(
        "--batch", "report", "--append",
        data=b"original\x00\xff",
    )

    path = export("report")

    assert path.is_absolute()
    assert path.is_file()
    assert not path.is_symlink()

    metadata = path.stat()

    assert metadata.st_uid == os.getuid()
    assert stat.S_IMODE(metadata.st_mode) == 0o600
    assert metadata.st_nlink == 1

    assert path.read_bytes() == b"original\x00\xff"

    print("PASS: Private committed report snapshot")

    raw_path = namespace / "batch-report"

    assert path != raw_path

    assert path.stat().st_ino != (
        raw_path.stat().st_ino
    )

    print("PASS: Mutable transaction data not exposed")

    with raw_path.open("ab") as stream:
        stream.write(b"uncommitted")

    assert export("report").read_bytes() == (
        b"original\x00\xff"
    )

    print("PASS: Uncommitted tail excluded")

    invoke(
        "--batch", "report", "--append",
        data=b"-appended",
    )

    assert path.read_bytes() == b"original\x00\xff"

    with path.open("rb") as retained:
        assert export("report") == path

        assert retained.read() == (
            b"original\x00\xff"
        )

    assert path.read_bytes() == (
        b"original\x00\xff-appended"
    )

    print("PASS: Atomic snapshot refresh")

    assert len(list(namespace.iterdir())) == 3

    print("PASS: One retained export per batch")

    path.write_bytes(b"modified export")

    assert show("report") == (
        b"original\x00\xff-appended"
    )

    assert export("report").read_bytes() == (
        b"original\x00\xff-appended"
    )

    print("PASS: Export modification cannot mutate report")

    assert invoke(
        "--batch", "missing", "--path",
        success=False,
    ) == b""

    print("PASS: Missing report emits no misleading path")

    invoke("--batch", "empty", "--append")

    empty = export("empty")

    assert empty.read_bytes() == b""

    print("PASS: Empty report export")

    for arguments in (
        (
            "--batch", "report",
            "--path", "--clipboard",
        ),
        (
            "--batch", "report",
            "--path", "--show",
        ),
        (
            "--batch", "report",
            "--raw", "--path",
        ),
    ):
        assert invoke(
            *arguments,
            success=False,
        ) == b""

    print("PASS: Conflicting operations rejected")

    assert invoke("--inspect") == clipboard_before
    assert invoke("--paste") == b"user clipboard"

    print("PASS: User clipboard identity preserved")

    invoke("--batch", "report", "--clear")
    invoke("--batch", "empty", "--clear")

    assert not path.exists()
    assert not empty.exists()

    assert not list(namespace.iterdir())

    invoke("--clear")

    print("PASS: Complete snapshot and report release")

print("===== SAFE BATCH PATH ACCEPTANCE PASSED =====")
