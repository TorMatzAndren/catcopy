#!/usr/bin/env python3

"""Independent-process native CLI acceptance."""

import hashlib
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
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
):
    environment.pop(key, None)


def invoke(*args, data=b"", success=True):
    result = subprocess.run(
        [binary, *map(str, args)],
        input=data,
        capture_output=True,
        env=environment,
        timeout=5,
    )

    if success:
        assert result.returncode == 0, result.stderr
        assert not result.stderr, result.stderr
    else:
        assert result.returncode != 0
        assert result.stderr

    return result.stdout


def metadata(output):
    return dict(
        line.split("=", 1)
        for line in output.decode("ascii").splitlines()
    )


assert invoke("--version").startswith(b"catcopy-native ")
assert b"store DIRECTORY publish" in invoke("--help")

with tempfile.TemporaryDirectory(
    prefix="catcopy-cli-",
) as temporary:

    store = Path(temporary)
    store.chmod(0o700)

    def cli(*args, **kwargs):
        return invoke("store", store, *args, **kwargs)

    payload = bytes(range(256)) * 4096 + b"\x00\xff"
    digest = hashlib.sha256(payload).hexdigest()

    first = metadata(cli(
        "publish", "artifact", data=payload,
    ))

    assert first["kind"] == "artifact"
    assert first["size"] == str(len(payload))
    assert first["sha256"] == digest
    assert first["verified"] == "false"

    identity = first["id"]

    print("PASS: Native binary publication")

    assert cli("read", identity) == payload

    print("PASS: Exact binary retrieval across processes")

    assert metadata(cli("inspect", identity)) == first

    print("PASS: Independent metadata inspection")

    verified = metadata(cli("verify", identity))

    assert verified["verified"] == "true"
    assert verified["sha256"] == digest

    print("PASS: Independent integrity verification")

    second = metadata(cli(
        "import", "artifact",
        len(payload), digest,
        data=payload,
    ))

    assert second["verified"] == "true"
    assert second["id"] != identity
    assert cli("read", second["id"]) == payload

    print("PASS: Verified import")

    before = set(store.iterdir())

    for incorrect in (
        b"x" + payload[1:],
        payload[:-1],
        payload + b"x",
    ):
        cli(
            "import", "artifact",
            len(payload), digest,
            data=incorrect,
            success=False,
        )

        assert set(store.iterdir()) == before

    print("PASS: Corrupt, incomplete and oversized imports rejected")

    cli(
        "import", "artifact",
        len(payload), "invalid-digest",
        data=payload,
        success=False,
    )

    assert set(store.iterdir()) == before

    print("PASS: Malformed integrity argument rejected")

    assert cli("remove", identity) == b""

    cli("read", identity, success=False)

    assert cli("read", second["id"]) == payload

    cli("remove", second["id"])

    print("PASS: Independent publication release")

    empty = metadata(cli("publish", "bytes"))

    assert empty["size"] == "0"
    assert cli("read", empty["id"]) == b""

    cli("remove", empty["id"])

    print("PASS: Empty payload lifecycle")

    cli("read", "../invalid", success=False)
    cli("unknown", success=False)
    cli("publish", "invalid-kind", success=False)

    assert not list(store.iterdir())

    print("PASS: Invalid operations rejected")
    print("PASS: Complete release without residual entries")
    print("PASS: Graphical-session-independent execution")

print("===== CLI ACCEPTANCE PASSED =====")
