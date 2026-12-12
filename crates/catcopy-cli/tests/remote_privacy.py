"""Actual native sender and receiver through isolated SSH fixture."""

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

    local = root / "local"
    remote = root / "remote"
    tools = root / "bin"

    for path in (local, remote, tools):
        path.mkdir(mode=0o700)

    for store in (local, remote):
        policy = store / ".observation-policy"
        policy.write_text("CCOR1 67108864 256\n")
        policy.chmod(0o600)

    compatibility = root / "c"
    compatibility.symlink_to(binary)

    ssh = tools / "ssh"

    ssh.write_text(
        "#!" + sys.executable + "\n"
        + '''
import os
import sys

from pathlib import Path

arguments = sys.argv[1:]

assert arguments[:-2] == [
    "-o", "BatchMode=yes", "-T", "--"
]

assert arguments[-2] == "fixture-remote"

command = arguments[-1].split()

assert len(command) == 3
assert command[0] == "catcopy-native"

operation, size = command[1:]

assert operation in (
    "--receive-clipboard",
    "--receive-private-clipboard",
)

assert size.isdecimal()

with Path(os.environ["TEST_SSH_LOG"]).open("a") as log:
    log.write(operation + "\\n")

if (
    os.environ.get("TEST_LEGACY_RECEIVER") == "1"
    and operation == "--receive-private-clipboard"
):
    sys.exit(2)

environment = os.environ.copy()
environment["CATCOPY_STORE"] = environment["TEST_REMOTE_STORE"]

binary = environment["TEST_NATIVE_BINARY"]

os.execve(
    binary,
    [binary, operation, size],
    environment,
)
'''
    )

    ssh.chmod(0o700)

    log = root / "ssh.log"

    environment = os.environ.copy()

    environment.update({
        "PATH": str(tools) + ":" + environment["PATH"],
        "CATCOPY_STORE": str(local),
        "TEST_REMOTE_STORE": str(remote),
        "TEST_NATIVE_BINARY": str(binary),
        "TEST_SSH_LOG": str(log),
    })

    def invoke(
        executable,
        *arguments,
        data=b"",
        status=0,
        store=local,
        overrides=None,
    ):
        env = environment.copy()
        env["CATCOPY_STORE"] = str(store)

        if overrides:
            env.update(overrides)

        result = subprocess.run(
            [str(executable), *arguments],
            input=data,
            env=env,
            capture_output=True,
            timeout=10,
        )

        if status is None:
            assert result.returncode != 0, arguments
        else:
            assert result.returncode == status, (
                arguments,
                result.returncode,
                result.stderr,
            )

        return result.stdout

    def native(*args, **kwargs):
        return invoke(binary, *args, **kwargs)

    def c(*args, **kwargs):
        return invoke(compatibility, *args, **kwargs)

    def pending(store):
        return native(
            "--pending",
            store=store,
        ).decode().splitlines()

    def current(store):
        return json.loads(
            native("--inspect", store=store)
        )

    def paste(store):
        return native("--paste", store=store)

    native("--copy", data=b"Local historical fixture")

    native(
        "--copy",
        store=remote,
        data=b"Remote historical fixture",
    )

    original_local = pending(local)
    original_remote = pending(remote)

    local_current = current(local)

    def verify(expected=None):
        metadata = current(remote)

        assert current(local) == local_current
        assert pending(local) == original_local
        assert pending(remote) == original_remote

        identity = metadata["id"]

        assert identity not in pending(remote)

        assert not (
            remote / f".observation-time-{identity}"
        ).exists()

        if expected is not None:
            assert paste(remote) == expected

    print("===== PRIVATE NATIVE TRANSPORT =====")

    content = b"Private remote binary\x00\xff"

    native(
        "--send-private-clipboard",
        "fixture-remote",
        data=content,
    )

    verify(content)

    print("PASS: Exact private remote bytes")

    print("===== PRIVATE COMPATIBILITY STDIN =====")

    c(
        "--private",
        "--to", "fixture-remote",
        data=b"Private remote stdin",
    )

    verify(b"Private remote stdin")

    c(
        "--to", "fixture-remote",
        "--private",
        data=b"",
    )

    verify(b"")

    print("PASS: Private stdin and empty transfer")

    print("===== PRIVATE FRAMED FILE CAPTURE =====")

    fixture = root / "fixture.txt"
    fixture.write_bytes(b"Private remote file fixture\n")

    for options in ((), ("--text",)):
        c(
            "--private",
            "--to", "fixture-remote",
            *options,
            str(fixture),
        )

        verify()
        assert fixture.read_bytes() in paste(remote)

    print("PASS: Private framed file transport")

    print("===== PRIVATE REMOTE COMMAND CAPTURE =====")

    c(
        "--private",
        "--to", "fixture-remote",
        "--", "/usr/bin/printf",
        "%s", "Private remote command",
    )

    verify(b"Private remote command")

    c(
        "--private",
        "--to", "fixture-remote",
        "--", "/bin/sh", "-c",
        "printf partial; exit 7",
        status=7,
    )

    verify(b"partial")

    before = current(remote)

    c(
        "--private",
        "--to", "fixture-remote",
        "--", "/bin/sh", "-c",
        "exit 7",
        status=7,
    )

    assert current(remote) == before

    print("PASS: Remote command privacy and failure semantics")

    print("===== PRIVATE REMOTE BATCH EXPORT =====")

    native(
        "--batch", "fixture", "--append",
        data=b"Retained report\n",
    )

    c(
        "--private",
        "--to", "fixture-remote",
        "--batch", "fixture", "--show",
    )

    verify(b"Retained report\n")

    c(
        "--private",
        "--to", "fixture-remote",
        "--batch", "fixture",
        "--raw", "--",
        "/usr/bin/printf", "%s", "Additional report",
    )

    report = native(
        "--batch", "fixture", "--show",
    )

    verify(report)

    assert b"Additional report" in report

    print("PASS: Remote batch privacy and local retention")

    print("===== RECEIVER LENGTH VALIDATION =====")

    before = current(remote)

    for size, data in (
        ("9", b"short"),
        ("2", b"excess"),
        ("invalid", b"fixture"),
    ):
        native(
            "--receive-private-clipboard",
            size,
            store=remote,
            data=data,
            status=None,
        )

        assert current(remote) == before
        assert pending(remote) == original_remote

    print("PASS: Invalid lengths rejected")

    print("===== UNSUPPORTED RECEIVER =====")

    before_calls = log.read_text().splitlines()

    c(
        "--private",
        "--to", "fixture-remote",
        data=b"Unsupported receiver fixture",
        status=None,
        overrides={
            "TEST_LEGACY_RECEIVER": "1",
        },
    )

    after_calls = log.read_text().splitlines()

    assert after_calls[len(before_calls):] == [
        "--receive-private-clipboard"
    ]

    assert current(remote) == before
    assert pending(remote) == original_remote

    print("PASS: Unsupported receiver fails without fallback")

    print("===== ORDINARY REMOTE REGRESSION =====")

    c(
        "--to", "fixture-remote",
        data=b"Ordinary remote publication",
    )

    identities = pending(remote)

    assert len(identities) == 2
    assert identities[0] == original_remote[0]

    assert native(
        "--pending-paste",
        identities[-1],
        store=remote,
    ) == b"Ordinary remote publication"

    assert pending(local) == original_local
    assert current(local) == local_current

    assert log.read_text().splitlines()[-1] == (
        "--receive-clipboard"
    )

    print("PASS: Ordinary remote history preserved")
    print("PASS: Sender clipboard and history unchanged")

print("===== REMOTE PRIVACY ACCEPTED =====")
