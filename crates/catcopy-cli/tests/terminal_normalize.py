#!/usr/bin/env python3

"""Compare native report normalization with legacy behavior."""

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
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)

legacy_source = Path("bin/c").read_text()

start = legacy_source.index(
    "clean_terminal_output() {"
)

end = legacy_source.index(
    "\n}",
    start,
) + 2

legacy_function = legacy_source[start:end]

marker = b"\n===== OUTPUT =====\n"


def legacy(data):
    return subprocess.run(
        [
            "/bin/bash",
            "-c",
            legacy_function
            + "\nclean_terminal_output",
        ],
        input=data,
        capture_output=True,
        check=True,
        timeout=5,
    ).stdout


with tempfile.TemporaryDirectory(
    prefix="catcopy-normalize-",
) as temporary:

    store = Path(temporary) / "store"
    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", status=0):
        result = subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == status, (
            args,
            result.returncode,
            result.stderr,
        )

        return result.stdout

    def capture(data, raw=False, status=0):
        invoke(
            "--batch", "report", "--clear",
        )

        arguments = [
            "--batch", "report",
        ]

        if raw:
            arguments.append("--raw")

        arguments.extend([
            "--",
            sys.executable,
            "-c",
            (
                "import sys; "
                "sys.stdout.buffer.write("
                "sys.stdin.buffer.read()); "
                f"sys.exit({status})"
            ),
        ])

        invoke(
            *arguments,
            data=data,
            status=status,
        )

        report = invoke(
            "--batch", "report", "--show",
        )

        assert (
            b"\n===== EXIT STATUS =====\n"
            + str(status).encode()
            + b"\n"
        ) in report

        assert marker in report

        output = report.split(marker, 1)[1]

        assert output.endswith(b"\n")

        return output[:-1]

    cases = {
        "empty": b"",
        "plain": b"plain output\n",
        "unterminated": b"last line",
        "utf8": "Swedish: åäö\n".encode(),
        "ansi-color": b"\x1b[31mred\x1b[0m\n",
        "ansi-cursor": b"\x1b[2K\x1b[1Gline\n",
        "osc-bel": b"\x1b]0;title\x07visible\n",
        "osc-st": b"\x1b]0;title\x1b\\visible\n",
        "dcs": b"\x1bPhidden\x1b\\visible\n",
        "privacy-string": b"\x1b^hidden\x1b\\text",
        "application-string": b"\x1b_hidden\x1b\\text",
        "crlf": b"first\r\nsecond\r\n",
        "progress": b"10%\r50%\r100%\n",
        "controls": b"a\x08b\x0bc\x0cd\n",
        "spinner": "⠋".encode().replace(
            "⠋".encode(),
            "⠙".encode(),
        ) + b"  working\n",
        "spinner-tab": "⠹\tworking\n".encode(),
        "non-spinner": "⣿ unchanged\n".encode(),
        "multiple-lines": (
            "⠙ working\n"
            "⠹ finishing\n"
            "complete\n"
        ).encode(),
        "binary-without-controls": b"a\x00\xffb\n",
        "escape-boundary": (
            b"A" * 65535
            + b"\x1b[31mred\x1b[0m\n"
        ),
        "large-line": b"A" * (4 * 1048576),
    }

    invoke("--copy", data=b"user clipboard")

    original = invoke("--inspect")

    for name, data in cases.items():
        expected = legacy(data)
        observed = capture(data)

        assert observed == expected, (
            name,
            repr(expected[:256]),
            repr(observed[:256]),
        )

        assert capture(data, raw=True) == data

        print(
            f"PASS: {name}; "
            f"{len(data)} input bytes"
        )

    # Deliberate improvement: successive CR progress
    # updates followed by CRLF keep the latest update.
    # The legacy function retains earlier progress text
    # in this particular case.

    progress = b"10%\r50%\r100%\r\n"

    assert capture(progress) == b"100%\n"
    assert capture(progress, raw=True) == progress

    print("PASS: Repeated CR updates ending in CRLF")

    # Unterminated control strings are discarded in
    # normal mode rather than leaked as terminal bytes.

    incomplete = b"visible\x1b]incomplete"

    assert capture(incomplete) == b"visible"
    assert capture(incomplete, raw=True) == incomplete

    print("PASS: Incomplete terminal control string handling")

    failed = b"\x1b[31mfailed\x1b[0m\n"

    assert capture(
        failed,
        status=37,
    ) == b"failed\n"

    print("PASS: Normalized failed command retained")

    assert invoke("--inspect") == original
    assert invoke("--paste") == b"user clipboard"

    print("PASS: User clipboard identity preserved")

    invoke("--batch", "report", "--clear")
    invoke("--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete preparation and report release")

print("===== TERMINAL NORMALIZATION ACCEPTANCE PASSED =====")
