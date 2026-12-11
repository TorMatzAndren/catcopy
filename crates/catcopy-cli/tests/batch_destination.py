#!/usr/bin/env python3

"""Explicit batch destination and option ordering qualification."""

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
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-destination-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    other = root / "other"

    store.mkdir(mode=0o700)
    other.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *args],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=5,
        )

        if success:
            assert result.returncode == 0, (
                args,
                result.stderr,
            )
        else:
            assert result.returncode != 0, args

        return result.stdout

    def inspect():
        return json.loads(invoke("--inspect"))

    def paste():
        return invoke("--paste")

    original = b"original user clipboard"

    invoke("--copy", data=original)

    before = inspect()

    report = b"first record\n\x00\xffsecond record\n"

    invoke(
        "--append", "--batch", "research",
        data=report,
    )

    assert invoke(
        "--batch", "research", "--show",
    ) == report

    assert inspect() == before

    print("PASS: Default batch retrieval remains independent")

    for arguments in (
        ("--stdout", "--batch", "research", "--show"),
        ("--batch", "research", "--stdout", "--show"),
        ("--show", "--stdout", "--batch", "research"),
        ("--batch", "research", "--show", "--stdout"),
    ):
        assert invoke(*arguments) == report
        assert inspect() == before

    print("PASS: Flexible explicit stdout destination")

    for arguments in (
        ("--clipboard", "--batch", "research", "--show"),
        ("--batch", "research", "--clipboard", "--show"),
        ("--show", "--clipboard", "--batch", "research"),
        ("--batch", "research", "--show", "--clipboard"),
    ):
        previous = inspect()

        assert invoke(*arguments) == b""

        assert paste() == report

        current = inspect()

        assert current["id"] != previous["id"]

        assert invoke(
            "--batch", "research", "--show",
        ) == report

    print("PASS: Explicit clipboard export preserves report")
    print("PASS: Every export has independent publication identity")

    current = inspect()

    assert invoke(
        "--clipboard", "--batch", "missing", "--show",
        success=False,
    ) == b""

    assert inspect() == current

    print("PASS: Missing report preserves clipboard")

    invoke("--batch", "empty", "--append")

    invoke(
        "--batch", "empty", "--show", "--clipboard",
    )

    assert paste() == b""

    print("PASS: Explicit empty report export")

    invoke(
        "--store", str(other),
        "--batch", "research", "--append",
        data=b"separate storage",
    )

    assert invoke(
        "--batch", "research",
        "--store", str(other), "--show",
    ) == b"separate storage"

    assert invoke(
        "--batch", "research", "--show",
    ) == report

    print("PASS: Explicit store overrides environment")

    assert invoke(
        "--store", str(root / "missing"),
        "--batch", "research", "--show",
        success=False,
    ) == b""

    assert invoke(
        "--batch", "research", "--show",
    ) == report

    print("PASS: Invalid explicit store does not fall back")

    sentinel = root / "invalid-command-sentinel"

    current = inspect()

    for arguments in (
        (
            "--batch", "research",
            "--show", "--clipboard", "--stdout",
        ),
        (
            "--batch", "research",
            "--show", "--clear",
        ),
        (
            "--batch", "research",
            "--batch", "other", "--show",
        ),
        (
            "--store", str(store),
            "--store", str(other),
            "--batch", "research", "--show",
        ),
        (
            "--batch", "research", "--raw", "--show",
        ),
        (
            "--batch", "research", "--clipboard", "--append",
        ),
        (
            "--batch", "research", "--clipboard", "--stdout",
            "--", "/bin/touch", str(sentinel),
        ),
        (
            "--batch", "research", "--",
        ),
    ):
        invoke(*arguments, success=False)

        assert inspect() == current

    assert not sentinel.exists()

    print("PASS: Invalid combinations rejected before side effects")

    # Tokens following -- are command arguments.
    # They must not be interpreted by the batch parser.

    invoke(
        "--batch", "literal", "--raw", "--",
        "/bin/printf", "%s",
        "--clipboard --store --batch --show",
    )

    assert invoke(
        "--batch", "literal", "--show",
    ).endswith(
        b"--clipboard --store --batch --show\n"
    )

    assert inspect() == current

    print("PASS: Command argument boundary preserved")

    # Ordinary command capture must also retain --batch
    # as a literal argument following its separator.

    invoke(
        "--copy", "--",
        "/bin/printf", "%s", "--batch",
    )

    assert paste() == b"--batch"

    print("PASS: Ordinary command dispatch remains independent")

    for name in (
        "research",
        "empty",
        "literal",
    ):
        invoke("--batch", name, "--clear")

    invoke(
        "--store", str(other),
        "--batch", "research", "--clear",
    )

    invoke("--clear")

    assert not list((store / ".batches").iterdir())
    assert not list((other / ".batches").iterdir())

    print("PASS: Complete independent batch release")

print("===== BATCH DESTINATION ACCEPTANCE PASSED =====")
