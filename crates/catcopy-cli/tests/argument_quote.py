#!/usr/bin/env python3

"""Differential command argument presentation qualification."""

import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())

environment = os.environ.copy()
environment["LC_ALL"] = "C"

for key in (
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


def reference(arguments):
    result = subprocess.run(
        [
            b"/bin/bash",
            b"-c",
            b"""printf '%q ' "$@" """,
            b"qualification",
            *arguments,
        ],
        env=environment,
        capture_output=True,
        check=True,
        timeout=5,
    )

    return result.stdout


with tempfile.TemporaryDirectory(
    prefix="catcopy-argument-quote-",
) as temporary:

    store = Path(temporary) / "store"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*arguments, data=b""):
        result = subprocess.run(
            [binary, *arguments],
            input=data,
            capture_output=True,
            env=environment,
            check=True,
            start_new_session=True,
            timeout=5,
        )

        return result.stdout

    def native(arguments):
        invoke(
            "--batch", "quote", "--clear",
        )

        invoke(
            "--batch", "quote",
            "--raw", "--",
            *arguments,
        )

        report = invoke(
            "--batch", "quote", "--show",
        )

        prefix = b"===== COMMAND =====\n"
        boundary = b"\n===== EXIT STATUS =====\n"

        assert report.startswith(prefix)

        assert boundary in report

        header = report[len(prefix):].split(
            boundary,
            1,
        )[0]

        return header

    fixtures = {
        "ordinary": [
            b"ls",
            b"-lah",
            b"/home/user",
        ],
        "empty": [b""],
        "spaces": [
            b"two words",
            b" leading",
            b"trailing ",
        ],
        "quotes": [
            b"single'quote",
            b'double"quote',
            b"back\\slash",
        ],
        "metacharacters": [
            b"$(command)",
            b"`command`",
            b"a;b",
            b"a|b",
            b"a&b",
            b"a<b",
            b"a>b",
        ],
        "patterns": [
            b"*.txt",
            b"file?",
            b"[abc]",
            b"{a,b}",
            b"~user",
        ],
        "comments": [
            b"#comment",
            b"embedded#hash",
        ],
        "controls": [
            b"a\nb",
            b"a\tb",
            b"\x07\x08\x0b\x0c\r\x1b",
        ],
        "non-utf8": [
            b"\xff\x80",
            b"\x01\x7f",
        ],
        "utf8-in-c-locale": [
            "åäö".encode(),
            "⠙".encode(),
        ],
    }

    for name, fixture in fixtures.items():
        arguments = [
            b"/bin/true",
            *fixture,
        ]

        expected = reference(arguments)
        observed = native(arguments)

        assert observed == expected, (
            name,
            repr(expected),
            repr(observed),
        )

        print(f"PASS: {name}")

    print("===== INDIVIDUAL BYTE DIFFERENTIAL =====")

    # Unix argv excludes NUL. Test every other byte,
    # including bytes that do not form valid UTF-8.
    arguments = [
        b"/bin/true",
        *(
            bytes([value])
            for value in range(1, 256)
        ),
    ]

    expected = reference(arguments)
    observed = native(arguments)

    assert expected == observed, (
        repr(expected),
        repr(observed),
    )

    print("PASS: All 255 non-NUL argument bytes")

    for label, prefix, suffix in (
        ("leading", b"", b"Z"),
        ("embedded", b"A", b"Z"),
        ("trailing", b"A", b""),
    ):
        arguments = [
            b"/bin/true",
            *(
                prefix + bytes([value]) + suffix
                for value in range(1, 256)
            ),
        ]

        expected = reference(arguments)
        observed = native(arguments)

        assert expected == observed, (
            label,
            repr(expected),
            repr(observed),
        )

        print(
            f"PASS: All 255 non-NUL bytes in {label} context"
        )


    invoke(
        "--batch", "quote", "--clear",
    )

    assert not list(
        (store / ".batches").iterdir()
    )

    print("PASS: Complete report release")

print("===== ARGUMENT PRESENTATION ACCEPTANCE PASSED =====")
