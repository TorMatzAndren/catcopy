"""Actual native publication chronology acceptance."""

import concurrent.futures
import json
import subprocess
import sys
import tempfile
import time

from pathlib import Path


binary = sys.argv[1]


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    root.chmod(0o700)

    policy = root / ".observation-policy"
    policy.write_text("CCOR1 67108864 256\n")
    policy.chmod(0o600)

    def native(*arguments, data=b"", success=True):
        result = subprocess.run(
            [
                binary,
                *arguments,
                "--store",
                str(root),
            ],
            input=data,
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

    def inspect(identity):
        return json.loads(
            native("--pending-inspect", identity)
        )

    def sequence(identity):
        return inspect(identity)["publication_sequence"]

    print("===== ORDERED RAPID PUBLICATIONS =====")

    expected = []

    for index in range(64):
        content = f"Publication {index}\n".encode()

        before = time.time_ns()

        native("--copy", data=content)

        after = time.time_ns()

        identity = json.loads(
            native("--inspect")
        )["id"]

        expected.append(identity)

        metadata = inspect(identity)

        assert metadata["publication_sequence"] == index + 1

        timestamp = (
            metadata["published_unix_seconds"]
            * 1_000_000_000
            + metadata["published_nanoseconds"]
        )

        assert before <= timestamp <= after

        # Explicitly qualify the on-disk encoding.
        assert (
            root / ".observation-sequence"
        ).read_bytes() == f"{index + 1}\n".encode()

        record = (
            root / f".observation-time-{identity}"
        ).read_bytes()

        assert record.endswith(b"\n")
        assert b"\\n" not in record

    assert pending() == expected

    print("PASS: Numeric metadata serialization verified")
    print("PASS: 64 publications retain exact commit order")
    print("PASS: Original UTC publication timestamps verified")

    native("--clear")

    assert pending() == expected

    for index, identity in enumerate(expected):
        assert native(
            "--pending-paste",
            identity,
        ) == f"Publication {index}\n".encode()

    print("PASS: Chronology survives clipboard clearing")

    print("===== SEQUENCE CONTINUITY =====")

    for identity in expected:
        native("--acknowledge", identity)

    assert not pending()

    native("--copy", data=b"Sequence continuity fixture")

    identity, = pending()

    assert sequence(identity) == 65

    native("--acknowledge", identity)

    assert native("--paste") == b"Sequence continuity fixture"

    assert not (
        root / f".observation-time-{identity}"
    ).exists()

    print("PASS: Acknowledgement removes chronology metadata")
    print("PASS: Empty queue does not reset sequence")

    print("===== CONCURRENT PUBLICATION CHRONOLOGY =====")

    def publish(index):
        native(
            "--copy",
            data=f"Concurrent {index}".encode(),
        )

    with concurrent.futures.ThreadPoolExecutor(
        max_workers=8
    ) as executor:
        list(executor.map(publish, range(32)))

    identities = pending()

    assert len(identities) == 32

    assert [
        sequence(identity)
        for identity in identities
    ] == list(range(66, 98))

    assert {
        native("--pending-paste", identity)
        for identity in identities
    } == {
        f"Concurrent {index}".encode()
        for index in range(32)
    }

    print("PASS: Concurrent publication sequences unique")
    print("PASS: Enumeration follows serialized publication order")

    for identity in identities:
        native("--acknowledge", identity)

    print("===== INTERRUPTED CHRONOLOGY PROMOTION =====")

    native("--copy", data=b"Committed preparation fixture")

    identity, = pending()

    original = inspect(identity)

    payload = root / f".observation-pending-{identity}"
    prepared = root / ".observation-prepared"

    chronology = root / f".observation-time-{identity}"
    time_prepared = root / ".observation-time-prepared"

    payload.rename(prepared)
    chronology.rename(time_prepared)

    assert pending() == [identity]
    assert inspect(identity) == original

    print("PASS: Recovery promotes chronology and payload")

    payload.rename(prepared)

    assert pending() == [identity]
    assert inspect(identity) == original

    print("PASS: Recovery resumes after chronology promotion")

    native("--acknowledge", identity)

    print("===== ORPHAN PREPARATION CLEANUP =====")

    time_prepared.write_text("synthetic orphan")
    time_prepared.chmod(0o600)

    assert not pending()
    assert not time_prepared.exists()

    print("PASS: Uncommitted chronology preparation reclaimed")

    print("===== CHRONOLOGY SUBSTITUTION REJECTION =====")

    native("--copy", data=b"Chronology substitution fixture")

    identity, = pending()

    chronology = root / f".observation-time-{identity}"

    original = chronology.read_text()

    wrong = "0" * 32

    assert wrong != identity

    chronology.write_text(
        original.replace(identity, wrong)
    )

    native("--pending-inspect", identity, success=False)
    native("--pending", success=False)
    native("--acknowledge", identity, success=False)

    assert (
        root / f".observation-pending-{identity}"
    ).exists()

    chronology.write_text(original)

    native("--acknowledge", identity)

    assert not pending()

    print("PASS: Incorrect chronology identity rejected")
    print("PASS: Corrupt metadata does not destroy evidence")

print("===== NATIVE PUBLICATION CHRONOLOGY ACCEPTED =====")
