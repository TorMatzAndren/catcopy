"""Publication-scoped privacy for explicitly retained batches."""

import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path


binary = Path(sys.argv[1]).resolve()


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    root.chmod(0o700)

    store = root / "store"
    store.mkdir(mode=0o700)

    compatibility = root / "c"
    compatibility.symlink_to(binary)

    policy = store / ".observation-policy"
    policy.write_text("CCOR1 67108864 256\n")
    policy.chmod(0o600)

    environment = os.environ.copy()
    environment["CATCOPY_STORE"] = str(store)

    def invoke(executable, *args, data=b"", status=0):
        result = subprocess.run(
            [str(executable), *args],
            env=environment,
            input=data,
            capture_output=True,
            timeout=10,
        )

        if status is None:
            assert result.returncode != 0, args
        else:
            assert result.returncode == status, (
                args,
                result.returncode,
                result.stderr,
            )

        return result.stdout

    def native(*args, **kwargs):
        return invoke(binary, *args, **kwargs)

    def c(*args, **kwargs):
        return invoke(compatibility, *args, **kwargs)

    def pending():
        return native("--pending").decode().splitlines()

    def current():
        return json.loads(native("--inspect"))

    def report():
        return native(
            "--batch", "fixture", "--show",
        )

    native("--copy", data=b"Original history")
    original = pending()

    assert len(original) == 1

    def verify_private_export():
        identity = current()["id"]

        assert native("--paste") == report()
        assert pending() == original
        assert identity not in pending()

        assert not (
            store / f".observation-time-{identity}"
        ).exists()

    print("===== PREPARE EXPLICIT BATCH STORAGE =====")

    content = b"First retained batch fixture\n"

    native(
        "--batch", "fixture", "--append",
        data=content,
    )

    assert report() == content
    assert pending() == original

    print("PASS: Batch storage independent of clipboard history")

    print("===== PRIVATE BATCH EXPORT =====")

    for arguments in (
        (
            "--private",
            "--batch", "fixture",
            "--show",
        ),
        (
            "--batch", "fixture",
            "--private", "--show",
        ),
        (
            "--batch", "fixture",
            "--clipboard", "--show",
            "--private",
        ),
    ):
        c(*arguments)

        verify_private_export()
        assert report() == content

    native(
        "--batch", "fixture",
        "--clipboard", "--private", "--show",
    )

    verify_private_export()

    print("PASS: Native and compatibility batch exports remain private")
    print("PASS: Export does not mutate retained batch")

    print("===== PRIVATE BATCH COMMAND =====")

    c(
        "--private",
        "--batch", "fixture",
        "--raw", "--",
        "/usr/bin/printf",
        "%s", "Second retained fixture",
    )

    verify_private_export()

    assert b"Second retained fixture" in report()
    assert report().startswith(content)

    print("PASS: Command output committed to batch")
    print("PASS: Accumulated clipboard export excluded from history")

    print("===== FAILED PRIVATE BATCH COMMAND =====")

    c(
        "--private",
        "--batch", "fixture",
        "--raw", "--",
        "/bin/sh", "-c",
        "printf 'Partial failure fixture'; exit 7",
        status=7,
    )

    verify_private_export()

    assert b"Partial failure fixture" in report()

    print("PASS: Failed command status preserved")
    print("PASS: Failed command report remains private")

    print("===== PRIVATE LOCAL DESTINATION ALIAS =====")

    c(
        "--private",
        "--to", "localhost",
        "--batch", "fixture",
        "--show",
    )

    verify_private_export()

    print("PASS: Local alias preserves batch privacy")

    print("===== INVALID PRIVACY COMBINATIONS =====")

    before_report = report()
    before_current = current()

    marker = root / "unexpected-command"

    for arguments in (
        (
            "--batch", "fixture",
            "--private", "--append",
        ),
        (
            "--batch", "fixture",
            "--private", "--clear",
        ),
        (
            "--batch", "fixture",
            "--private", "--path",
        ),
        (
            "--batch", "fixture",
            "--private", "--stdout", "--show",
        ),
        (
            "--batch", "fixture",
            "--private", "--private", "--show",
        ),
        (
            "--private",
            "--to", "invalid-host",
            "--batch", "fixture",
            "--", "/usr/bin/touch", str(marker),
        ),
        (
            "--private",
            "--stdout",
            "--batch", "fixture",
            "--", "/usr/bin/touch", str(marker),
        ),
    ):
        c(*arguments, status=None)

        assert not marker.exists()
        assert current() == before_current
        assert report() == before_report
        assert pending() == original

    native(
        "--private",
        "--batch", "fixture",
        "--show",
        status=None,
    )

    native(
        "--private",
        "--batch", "fixture",
        "--", "/usr/bin/touch", str(marker),
        status=None,
    )

    assert not marker.exists()
    assert current() == before_current
    assert report() == before_report
    assert pending() == original

    print("PASS: Unsupported private operations rejected")
    print("PASS: Source commands never executed")
    print("PASS: Clipboard and batch state unchanged")

    print("===== COMMAND ARGUMENT BOUNDARY =====")

    c(
        "--batch", "fixture",
        "--private", "--raw", "--",
        "/usr/bin/printf", "%s", "--private",
    )

    verify_private_export()

    assert b"--private" in report()

    print("PASS: Command arguments remain uninterpreted")

    print("===== ORDINARY BATCH EXPORT REGRESSION =====")

    c("--batch", "fixture", "--show")

    identities = pending()

    assert len(identities) == 2
    assert identities[0] == original[0]

    assert native(
        "--pending-paste",
        identities[-1],
    ) == report()

    assert policy.read_text() == "CCOR1 67108864 256\n"

    print("PASS: Ordinary batch export remains historical")
    print("PASS: Retention configuration unchanged")

    print("===== EXPLICIT BATCH CLEAR =====")

    native("--batch", "fixture", "--clear")

    assert pending() == identities

    print("PASS: Batch clearing does not erase historical observations")

print("===== BATCH PRIVACY ACCEPTED =====")
