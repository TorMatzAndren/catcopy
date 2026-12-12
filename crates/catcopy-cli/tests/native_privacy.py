"""Publication-scoped native clipboard privacy acceptance."""

import concurrent.futures
import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path


binary = sys.argv[1]


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    root.chmod(0o700)

    store = root / "store"
    store.mkdir(mode=0o700)

    policy = store / ".observation-policy"
    policy.write_text("CCOR1 67108864 256\n")
    policy.chmod(0o600)

    environment = os.environ.copy()
    environment["CATCOPY_STORE"] = str(store)

    def native(*arguments, data=b"", success=True):
        result = subprocess.run(
            [binary, *arguments],
            input=data,
            env=environment,
            capture_output=True,
            timeout=10,
        )

        if success:
            assert result.returncode == 0, (
                arguments,
                result.stderr,
            )
        else:
            assert result.returncode != 0, arguments

        return result.stdout

    def pending():
        return native("--pending").decode().splitlines()

    def current():
        return json.loads(native("--inspect"))

    def assert_private(content, *arguments):
        before = pending()

        native(
            "--copy",
            "--private",
            *arguments,
            data=content,
        )

        identity = current()["id"]

        assert native("--paste") == content
        assert pending() == before
        assert identity not in pending()

        assert not (
            store / f".observation-pending-{identity}"
        ).exists()

        assert not (
            store / f".observation-time-{identity}"
        ).exists()

        native(
            "--pending-inspect",
            identity,
            success=False,
        )

        return identity

    print("===== CONFIGURED HISTORY BASELINE =====")

    native("--copy", data=b"Historical fixture")

    original = current()["id"]

    assert pending() == [original]

    print("PASS: Configured history remains enabled")

    print("===== PRIVATE UNTYPED PUBLICATION =====")

    assert_private(b"Synthetic private binary\x00\xff")

    print("PASS: Private bytes readable but not retained")

    print("===== PRIVATE TYPED PUBLICATION =====")

    assert_private(
        b'{"private_fixture":true}\n',
        "--mime",
        "application/json",
    )

    assert native(
        "--paste",
        "--mime",
        "application/json",
    ) == b'{"private_fixture":true}\n'

    print("PASS: Private typed content preserves MIME")

    print("===== PRIVATE EMPTY PUBLICATION =====")

    assert_private(b"")

    print("PASS: Empty private publication supported")

    print("===== PRIVATE REPRESENTATION BUNDLE =====")

    plain = root / "plain.txt"
    html = root / "formatted.html"

    plain.write_bytes(b"Synthetic private text")
    html.write_bytes(b"<b>Synthetic private text</b>")

    native(
        "--copy",
        "--private",
        "--representation",
        "text/plain",
        str(plain),
        "--representation",
        "text/html",
        str(html),
    )

    identity = current()["id"]

    assert native(
        "--paste",
        "--mime",
        "text/plain",
    ) == plain.read_bytes()

    assert native(
        "--paste",
        "--mime",
        "text/html",
    ) == html.read_bytes()

    assert pending() == [original]

    assert not (
        store / f".observation-time-{identity}"
    ).exists()

    print("PASS: All private bundle representations readable")
    print("PASS: Private bundle excluded from history")

    print("===== PRIVACY DOES NOT CHANGE GLOBAL POLICY =====")

    native("--copy", data=b"Subsequent public fixture")

    second = current()["id"]

    assert pending() == [original, second]

    assert policy.read_text() == "CCOR1 67108864 256\n"

    assert native(
        "--pending-paste",
        original,
    ) == b"Historical fixture"

    print("PASS: Previous historical evidence preserved")
    print("PASS: Subsequent ordinary publication retained")

    print("===== CONCURRENT PUBLIC AND PRIVATE PUBLICATIONS =====")

    before = pending()

    def publish(index):
        arguments = ["--copy"]

        if index % 2:
            arguments.append("--private")

        native(
            *arguments,
            data=f"Concurrent fixture {index}".encode(),
        )

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8
    ) as executor:
        list(executor.map(publish, range(32)))

    after = pending()

    assert after[:len(before)] == before

    added = after[len(before):]

    assert len(added) == 16

    assert {
        native("--pending-paste", identity)
        for identity in added
    } == {
        f"Concurrent fixture {index}".encode()
        for index in range(0, 32, 2)
    }

    print("PASS: All 16 ordinary publications retained")
    print("PASS: All 16 private publications excluded")

    print("===== FAIL-CLOSED ARGUMENT QUALIFICATION =====")

    previous = current()
    previous_pending = pending()

    for arguments in (
        ("--paste", "--private"),
        ("--clear", "--private"),
        ("--inspect", "--private"),
        ("--pending", "--private"),
        ("--watch", "--private"),
        ("--copy", "--private", "--private"),
    ):
        native(*arguments, success=False)

    marker = root / "unexpected-command-execution"

    native(
        "--copy",
        "--private",
        "--",
        "/usr/bin/touch",
        str(marker),
        success=False,
    )

    assert not marker.exists()
    assert current() == previous
    assert pending() == previous_pending

    print("PASS: Invalid privacy combinations rejected")
    print("PASS: Unsupported private command never executed")
    print("PASS: Existing clipboard and history preserved")

    print("===== PRIVATE PUBLICATION CONSUMPTION =====")

    identity = assert_private(
        b"Private one-time retrieval fixture"
    )

    assert native(
        "--paste",
        "--once",
        "--id",
        identity,
    ) == b"Private one-time retrieval fixture"

    native("--paste", success=False)

    assert pending() == previous_pending

    print("PASS: Private one-time retrieval preserves history")

print("===== NATIVE PRIVACY ACCEPTED =====")
