#!/usr/bin/env python3

"""Native file classification and URI qualification."""

import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())


with tempfile.TemporaryDirectory(
    prefix="catcopy-file-source-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    environment = os.environ.copy()
    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *args],
            cwd=root,
            env=environment,
            input=data,
            capture_output=True,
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

    fixtures = {
        "empty.txt": b"",
        "plain.txt": b"plain text\n",
        "unicode.txt": "åäö\n😀\n".encode(),
        "crlf.txt": b"first\r\nsecond\r\n",
        "binary.dat": bytes(range(256)),
        "nul.dat": b"a\x00b",
        "invalid.dat": b"\xff\x80",
        "truncated.dat": b"\xe2\x82",
        "spaces #%.txt": b"file name\n",
        "utf8-boundary.txt": (
            b"a" * 65538 + "€".encode()
        ),
        "large.txt": b"A" * (16 * 1048576),
    }

    for name, data in fixtures.items():
        (root / name).write_bytes(data)

    invoke("--copy", data=b"user clipboard")

    before = invoke("--inspect")

    for name in (
        "empty.txt",
        "plain.txt",
        "unicode.txt",
        "crlf.txt",
        "utf8-boundary.txt",
        "large.txt",
    ):
        assert invoke(
            "--classify-files", name,
        ) == b"text\n"

        print(f"PASS: Native text classification: {name}")

    for name in (
        "binary.dat",
        "nul.dat",
        "invalid.dat",
        "truncated.dat",
    ):
        assert invoke(
            "--classify-files", name,
        ) == b"file-reference\n"

        print(f"PASS: Native binary classification: {name}")

    assert invoke(
        "--classify-files",
        "plain.txt",
        "binary.dat",
    ) == b"file-reference\n"

    print("PASS: Mixed selections use file references")

    names = [
        "plain.txt",
        "unicode.txt",
        "spaces #%.txt",
        "binary.dat",
        "plain.txt",
    ]

    expected = b"".join(
        (root / name).as_uri().encode("ascii")
        + b"\r\n"
        for name in names
    )

    assert invoke(
        "--file-uris", *names,
    ) == expected

    print("PASS: Exact URI encoding and operand ordering")

    raw_name = b"non-utf8-\xff.dat"

    raw_path = (
        os.fsencode(root)
        + b"/"
        + raw_name
    )

    with open(raw_path, "wb") as stream:
        stream.write(b"\xff")

    expected = (
        Path(os.fsdecode(raw_path))
        .as_uri()
        .encode("ascii")
        + b"\r\n"
    )

    assert invoke(
        "--file-uris", raw_name,
    ) == expected

    print("PASS: Non-UTF-8 filename URI encoding")

    (root / "link.txt").symlink_to(
        root / "plain.txt"
    )

    assert invoke(
        "--classify-files", "link.txt",
    ) == b"text\n"

    assert invoke(
        "--file-uris", "link.txt",
    ) == (
        (root / "link.txt")
        .as_uri()
        .encode("ascii")
        + b"\r\n"
    )

    print("PASS: Regular-file symlink compatibility")

    fifo = root / "fifo"

    os.mkfifo(fifo)

    for name in (
        "missing",
        ".",
        "fifo",
    ):
        for operation in (
            "--classify-files",
            "--file-uris",
            "--stdout",
        ):
            assert invoke(
                operation,
                "plain.txt",
                name,
                success=False,
            ) == b""

    print("PASS: Invalid file sources rejected before output")
    print("PASS: FIFO sources rejected without blocking")

    assert invoke("--inspect") == before

    assert invoke("--paste") == b"user clipboard"

    print("PASS: File preparation preserves clipboard identity")

    invoke("--clear")

    assert not list(store.iterdir())

    print("PASS: Complete selection release")

print("===== NATIVE FILE SOURCE ACCEPTANCE PASSED =====")
