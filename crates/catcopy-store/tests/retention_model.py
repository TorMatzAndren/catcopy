"""Filesystem transaction model for retained observations.

This fixture qualifies namespace ordering and process
termination recovery independently of production Rust.

It does not replace the native storage implementation.
"""

import fcntl
import os
import signal
import subprocess
import sys
import tempfile
import uuid

from contextlib import contextmanager
from pathlib import Path


SELECTION = ".selection-name-clipboard"
STAGING = ".selection-staging"
PREPARED = ".observation-prepared"


@contextmanager
def locked(root):
    descriptor = os.open(
        root,
        os.O_RDONLY
        | os.O_DIRECTORY
        | os.O_CLOEXEC,
    )

    try:
        fcntl.flock(
            descriptor,
            fcntl.LOCK_EX,
        )

        yield

    finally:
        os.close(descriptor)


def pending(root, identity):
    return root / (
        ".observation-pending-" + identity
    )


def recover(root):
    """Caller holds the selection mutation lock."""

    prepared = root / PREPARED
    selection = root / SELECTION
    staging = root / STAGING

    if prepared.exists():
        committed = (
            selection.exists()
            and os.path.samefile(
                prepared,
                selection,
            )
        )

        if committed:
            identity = (
                prepared.read_bytes()[:32]
                .decode("ascii")
            )

            destination = pending(
                root,
                identity,
            )

            assert not destination.exists()

            os.rename(
                prepared,
                destination,
            )

        else:
            prepared.unlink()

    staging.unlink(missing_ok=True)


def interrupt(boundary, requested):
    if boundary == requested:
        os.kill(
            os.getpid(),
            signal.SIGKILL,
        )


def publish(
    root,
    identity,
    payload,
    crash_at=None,
    retain=True,
    selection_name=SELECTION,
):
    selection = root / selection_name

    with locked(root):
        recover(root)

        descriptor = os.open(
            root,
            os.O_TMPFILE
            | os.O_RDWR
            | os.O_CLOEXEC,
            0o600,
        )

        try:
            with os.fdopen(
                os.dup(descriptor),
                "wb",
            ) as output:
                output.write(
                    identity.encode("ascii")
                )

                output.write(payload)
                output.flush()

                os.fsync(
                    output.fileno()
                )

            interrupt(
                "anonymous",
                crash_at,
            )

            descriptor_path = (
                f"/proc/self/fd/{descriptor}"
            )

            # Python's link implementation needs
            # explicit directory descriptors for
            # linkat's symbolic-link-following form.
            directory = os.open(
                root,
                os.O_RDONLY | os.O_DIRECTORY,
            )

            try:
                os.link(
                    descriptor_path,
                    STAGING,
                    dst_dir_fd=directory,
                    follow_symlinks=True,
                )
            finally:
                os.close(directory)

            interrupt(
                "staging",
                crash_at,
            )

            eligible = (
                retain
                and selection_name == SELECTION
            )

            if eligible:
                os.link(
                    root / STAGING,
                    root / PREPARED,
                )

            interrupt(
                "prepared",
                crash_at,
            )

            os.replace(
                root / STAGING,
                selection,
            )

            interrupt(
                "committed",
                crash_at,
            )

            if eligible:
                os.rename(
                    root / PREPARED,
                    pending(root, identity),
                )

            interrupt(
                "promoted",
                crash_at,
            )

        finally:
            os.close(descriptor)


def clear(root):
    with locked(root):
        recover(root)

        (root / SELECTION).unlink(
            missing_ok=True
        )


def acknowledge(root, identity):
    with locked(root):
        recover(root)

        pending(
            root,
            identity,
        ).unlink(missing_ok=True)


def read(path):
    data = path.read_bytes()

    return (
        data[:32].decode("ascii"),
        data[32:],
    )


def identity():
    return uuid.uuid4().hex


def retained(root):
    return sorted(
        root.glob(
            ".observation-pending-*"
        )
    )


if len(sys.argv) > 1:
    root = Path(sys.argv[1])

    publish(
        root,
        sys.argv[2],
        b"interrupted fixture",
        crash_at=sys.argv[3],
    )

    sys.exit(0)


with tempfile.TemporaryDirectory(
    prefix="catcopy-retention-model-",
    dir=f"/run/user/{os.getuid()}",
) as temporary:

    base = Path(temporary)

    print("===== PROCESS TERMINATION MATRIX =====")

    for boundary in (
        "anonymous",
        "staging",
        "prepared",
        "committed",
        "promoted",
    ):
        root = base / boundary
        root.mkdir(mode=0o700)

        previous = identity()
        candidate = identity()

        publish(
            root,
            previous,
            b"previous publication",
        )

        result = subprocess.run(
            [
                sys.executable,
                "-B",
                __file__,
                str(root),
                candidate,
                boundary,
            ],
            timeout=5,
        )

        assert result.returncode == (
            -signal.SIGKILL
        )

        with locked(root):
            recover(root)

        committed = boundary in (
            "committed",
            "promoted",
        )

        expected = (
            candidate
            if committed
            else previous
        )

        assert read(
            root / SELECTION
        )[0] == expected

        assert pending(
            root,
            candidate,
        ).exists() == committed

        assert pending(
            root,
            previous,
        ).exists()

        assert not (
            root / PREPARED
        ).exists()

        assert not (
            root / STAGING
        ).exists()

        print(
            "PASS: SIGKILL after",
            boundary,
            "— committed" if committed
            else "— not committed",
        )

    print("===== RAPID PUBLICATION RETENTION =====")

    root = base / "rapid"
    root.mkdir(mode=0o700)

    expected = {}

    for number in range(128):
        current = identity()

        payload = (
            f"publication {number}"
        ).encode()

        publish(
            root,
            current,
            payload,
        )

        expected[current] = payload

    assert len(retained(root)) == 128

    for publication in retained(root):
        current, payload = read(
            publication
        )

        assert payload == expected[current]

    print("PASS: 128 publications retained without a consumer")

    latest = read(root / SELECTION)[0]

    assert os.path.samefile(
        root / SELECTION,
        pending(root, latest),
    )

    assert (
        root / SELECTION
    ).stat().st_nlink == 2

    print("PASS: Current and retained publication share one inode")

    for current in expected:
        acknowledge(
            root,
            current,
        )

    assert not retained(root)

    assert read(
        root / SELECTION
    )[0] == latest

    assert (
        root / SELECTION
    ).stat().st_nlink == 1

    print("PASS: Acknowledgement preserves current selection")
    print("PASS: Acknowledged superseded publications released")

    print("===== IDENTICAL PUBLICATION IDENTITY =====")

    first = identity()
    second = identity()

    for current in (first, second):
        publish(
            root,
            current,
            b"identical payload",
        )

    assert len(retained(root)) == 2

    assert read(
        pending(root, first)
    )[1] == read(
        pending(root, second)
    )[1]

    assert not os.path.samefile(
        pending(root, first),
        pending(root, second),
    )

    print("PASS: Identical intentional copies remain distinct")

    print("===== HISTORY EXCLUSION =====")

    sensitive = identity()

    publish(
        root,
        sensitive,
        b"synthetic excluded content",
        retain=False,
    )

    assert not pending(
        root,
        sensitive,
    ).exists()

    assert read(
        root / SELECTION
    )[0] == sensitive

    print("PASS: Explicitly excluded publication is not retained")

    internal = identity()

    publish(
        root,
        internal,
        b"internal message fixture",
        selection_name=(
            ".selection-name-internal"
        ),
    )

    assert not pending(
        root,
        internal,
    ).exists()

    assert read(
        root / SELECTION
    )[0] == sensitive

    print("PASS: Non-clipboard publication excluded")

    clear(root)

    assert not (
        root / SELECTION
    ).exists()

    assert len(retained(root)) == 2

    print("PASS: Clearing current clipboard preserves pending history")

    acknowledge(root, first)
    acknowledge(root, second)
    acknowledge(root, second)

    assert not retained(root)

    print("PASS: Acknowledgement is idempotent")

print("===== RETENTION TRANSACTION MODEL ACCEPTED =====")
