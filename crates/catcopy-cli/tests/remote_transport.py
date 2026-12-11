#!/usr/bin/env python3

"""Remote transport contract and isolated receiver tests."""

import os
import subprocess
import sys
import tempfile

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())

with tempfile.TemporaryDirectory(
    prefix="catcopy-remote-transport-",
) as temporary:

    root = Path(temporary)

    local = root / "local"
    remote = root / "remote"
    commands = root / "bin"

    for directory in (local, remote, commands):
        directory.mkdir(mode=0o700)

    environment = os.environ.copy()

    for key in (
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
    ):
        environment.pop(key, None)

    environment.update({
        "CATCOPY_STORE": str(local),
        "TEST_REMOTE_STORE": str(remote),
        "TEST_BINARY": binary,
        "TEST_SSH_LOG": str(root / "ssh.log"),
        "TEST_SSH_MODE": "normal",
        "PATH": (
            str(commands)
            + os.pathsep
            + environment.get("PATH", "")
        ),
    })

    # Test double for the SSH client. This validates
    # argument construction and runs the actual native
    # receiver in a separate storage namespace.
    #
    # It does NOT qualify real SSH authentication.
    ssh = commands / "ssh"

    ssh.write_text(
        f"#!{sys.executable}\n"
        + r'''
import json
import os
import subprocess
import sys

from pathlib import Path

args = sys.argv[1:]

Path(os.environ["TEST_SSH_LOG"]).write_text(
    json.dumps(args)
)

assert len(args) == 6, args
assert args[:4] == [
    "-o", "BatchMode=yes", "-T", "--"
]

operation = args[5].split()

assert operation[:2] == [
    "catcopy-native",
    "--receive-clipboard",
]

assert len(operation) == 3
assert operation[2].isdigit()

mode = os.environ["TEST_SSH_MODE"]

if mode == "failure":
    raise SystemExit(255)

environment = os.environ.copy()

environment["CATCOPY_STORE"] = (
    environment["TEST_REMOTE_STORE"]
)

command = [
    environment["TEST_BINARY"],
    "--receive-clipboard",
    operation[2],
]

if mode == "truncated":
    payload = sys.stdin.buffer.read()

    result = subprocess.run(
        command,
        input=payload[:-1],
        env=environment,
    )
else:
    result = subprocess.run(
        command,
        env=environment,
    )

raise SystemExit(result.returncode)
'''
    )

    ssh.chmod(0o700)

    def invoke(
        *args,
        store=local,
        data=b"",
        success=True,
    ):
        env = environment.copy()

        env["CATCOPY_STORE"] = str(store)

        result = subprocess.run(
            [binary, *args],
            env=env,
            input=data,
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert (
            result.returncode == 0
        ) == success, (
            args,
            result.returncode,
            result.stderr,
        )

        return result

    def inspect(store):
        return invoke(
            "--inspect",
            store=store,
        ).stdout

    def paste(store):
        return invoke(
            "--paste",
            store=store,
        ).stdout

    invoke(
        "--copy",
        store=local,
        data=b"local clipboard",
    )

    invoke(
        "--copy",
        store=remote,
        data=b"remote clipboard",
    )

    local_before = inspect(local)

    fixture = bytes(range(256)) * 4096

    result = invoke(
        "--send-clipboard", "test-host",
        data=fixture,
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert paste(remote) == fixture
    assert inspect(local) == local_before

    print("PASS: Exact 1 MiB remote payload delivery")
    print("PASS: Local clipboard identity preserved")

    import json

    args = json.loads(
        (root / "ssh.log").read_text()
    )

    assert args == [
        "-o",
        "BatchMode=yes",
        "-T",
        "--",
        "test-host",
        f"catcopy-native --receive-clipboard {len(fixture)}",
    ]

    print("PASS: Fixed remote operation and literal host argument")

    invoke(
        "--send-clipboard", "user@test-host",
        data=b"",
    )

    assert paste(remote) == b""

    print("PASS: Empty remote payload delivery")

    invoke(
        "--send-clipboard", "test-host",
        data=b"retained remote selection",
    )

    remote_before = inspect(remote)

    for size, data in (
        ("10", b"short"),
        ("2", b"excess"),
        ("0", b"unexpected"),
        ("-1", b""),
        ("+1", b"x"),
        ("18446744073709551616", b""),
        ("invalid", b""),
    ):
        result = invoke(
            "--receive-clipboard", size,
            store=remote,
            data=data,
            success=False,
        )

        assert result.stdout == b""
        assert result.stderr

        assert inspect(remote) == remote_before

    print("PASS: Malformed and incomplete transfers preserve destination")

    environment["TEST_SSH_MODE"] = "truncated"

    invoke(
        "--send-clipboard", "test-host",
        data=b"incomplete delivery",
        success=False,
    )

    assert inspect(remote) == remote_before
    assert inspect(local) == local_before

    print("PASS: End-to-end truncated transfer rejected")

    environment["TEST_SSH_MODE"] = "failure"

    invoke(
        "--send-clipboard", "test-host",
        data=b"failed connection",
        success=False,
    )

    assert inspect(remote) == remote_before
    assert inspect(local) == local_before

    print("PASS: SSH failure reported without local publication")

    environment["TEST_SSH_MODE"] = "normal"

    log = root / "ssh.log"

    previous_log = log.read_bytes()

    for host in (
        "",
        "-oProxyCommand=invalid",
        "host;touch sentinel",
        "host with spaces",
        "host\ncommand",
        "$(touch sentinel)",
    ):
        invoke(
            "--send-clipboard", host,
            data=b"invalid request",
            success=False,
        )

        assert log.read_bytes() == previous_log

        assert inspect(local) == local_before
        assert inspect(remote) == remote_before

    print("PASS: Invalid host arguments rejected before SSH launch")

    large = b"A" * (16 * 1048576)

    invoke(
        "--send-clipboard", "test-host",
        data=large,
    )

    assert paste(remote) == large
    assert inspect(local) == local_before

    print("PASS: Exact 16 MiB streaming remote delivery")

    invoke("--clear", store=local)
    invoke("--clear", store=remote)

    assert not list(local.iterdir())
    assert not list(remote.iterdir())

    print("PASS: Complete preparation and selection release")

print("===== REMOTE TRANSPORT ACCEPTANCE PASSED =====")
