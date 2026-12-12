#!/usr/bin/env python3

"""Compatibility stdin and file SSH destinations."""

import json
import os
import socket
import subprocess
import sys
import tempfile

from pathlib import Path

binary = Path(sys.argv[1]).resolve()

with tempfile.TemporaryDirectory(
    prefix="catcopy-compatibility-remote-",
) as temporary:

    root = Path(temporary)

    local = root / "local"
    remote = root / "remote"
    commands = root / "bin"

    for directory in (local, remote, commands):
        directory.mkdir(mode=0o700)

    executable = commands / "c"
    executable.symlink_to(binary)

    environment = os.environ.copy()

    environment.update({
        "CATCOPY_STORE": str(local),
        "TEST_REMOTE_STORE": str(remote),
        "TEST_BINARY": str(binary),
        "TEST_SSH_LOG": str(root / "ssh.log"),
        "TEST_SSH_MODE": "normal",
        "PATH": (
            str(commands)
            + os.pathsep
            + environment.get("PATH", "")
        ),
    })

    ssh = commands / "ssh"

    ssh.write_text(
        f"#!{sys.executable}\n"
        + r'''
import json
import os
import re
import subprocess
import sys

from pathlib import Path

args = sys.argv[1:]

log = Path(os.environ["TEST_SSH_LOG"])

with log.open("a") as stream:
    stream.write(json.dumps(args) + "\n")

assert len(args) == 6, args
assert args[:4] == [
    "-o", "BatchMode=yes", "-T", "--"
]

operation = re.fullmatch(
    r"catcopy-native --receive-clipboard ([0-9]+)",
    args[5],
)

assert operation is not None

if os.environ["TEST_SSH_MODE"] == "failure":
    raise SystemExit(255)

environment = os.environ.copy()

environment["CATCOPY_STORE"] = (
    environment["TEST_REMOTE_STORE"]
)

result = subprocess.run(
    [
        environment["TEST_BINARY"],
        "--receive-clipboard",
        operation.group(1),
    ],
    env=environment,
)

raise SystemExit(result.returncode)
'''
    )

    ssh.chmod(0o700)

    def invoke(
        program,
        *args,
        store=local,
        data=b"",
        success=True,
    ):
        env = environment.copy()
        env["CATCOPY_STORE"] = str(store)

        result = subprocess.run(
            [str(program), *args],
            cwd=root,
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

    def c(*args, **kwargs):
        return invoke(
            executable,
            *args,
            **kwargs,
        )

    def native(*args, **kwargs):
        return invoke(
            binary,
            *args,
            **kwargs,
        ).stdout

    def inspect(store):
        return native(
            "--inspect",
            store=store,
        )

    def paste(store):
        return native(
            "--paste",
            store=store,
        )

    native("--copy", data=b"local sentinel")

    native(
        "--copy",
        store=remote,
        data=b"remote sentinel",
    )

    local_before = inspect(local)

    fixture = bytes(range(256)) * 4096

    result = c(
        "--to", "test-host",
        data=fixture,
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste(remote) == fixture
    assert inspect(local) == local_before

    print("PASS: Remote stdin exact binary delivery")

    result = c(
        "--verbose",
        "--to", "test-host",
        data=b"verbose remote",
    )

    assert result.stdout == b""

    assert result.stderr == (
        b"Copied to remote clipboard: test-host\n"
        b"Captured stdin\n"
    )

    assert paste(remote) == b"verbose remote"

    print("PASS: Remote verbose status")

    c("--to", "test-host")

    assert paste(remote) == b""

    print("PASS: Empty remote stdin")

    (root / "plain.txt").write_bytes(b"plain text\n")

    (root / "unicode.txt").write_bytes(
        "åäö\n".encode()
    )

    (root / "binary.dat").write_bytes(fixture)

    for arguments in (
        ("--to", "test-host", "plain.txt"),
        ("plain.txt", "--to", "test-host"),
    ):
        result = c(*arguments)

        assert result.stdout == b""

        assert paste(remote) == native(
            "--stdout", "plain.txt",
        )

        assert inspect(local) == local_before

    print("PASS: Remote file capture with flexible option ordering")

    result = c(
        "--quiet",
        "--to", "user@test-host",
        "plain.txt", "unicode.txt",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert paste(remote) == native(
        "--stdout", "plain.txt", "unicode.txt",
    )

    print("PASS: Multiple remote framed files")

    c(
        "--to", "test-host",
        "--text", "binary.dat",
    )

    assert paste(remote) == native(
        "--stdout", "binary.dat",
    )

    assert inspect(local) == local_before

    print("PASS: Explicit binary framing over SSH")

    remote_before = inspect(remote)

    log = root / "ssh.log"
    previous_log = log.read_bytes()

    for arguments in (
        ("--to",),
        ("--to", "invalid host"),
        ("--to", "test-host", "--stdout"),
        ("--clipboard", "--to", "test-host"),
        ("--to", "test-host", "--clipboard"),
        ("--to", "test-host", "--to", "other"),
        ("--to", "test-host", "binary.dat"),
        (
            "--to", "test-host",
            "plain.txt", "binary.dat",
        ),
        (
            "--to", "test-host",
            "--file", "plain.txt",
        ),
        (
            "--to", "test-host",
            "plain.txt", "missing.txt",
        ),
        (
            "--to", "test-host", "--stdout",
            "--", "/bin/touch", "sentinel",
        ),
        (
            "--to", "test-host", "--file",
            "--", "/bin/touch", "sentinel",
        ),
        (
            "--to", "test-host",
            "--batch", "report", "--append",
        ),
    ):
        result = c(
            *arguments,
            data=b"invalid operation",
            success=False,
        )

        assert result.stdout == b""
        assert result.stderr
        assert log.read_bytes() == previous_log
        assert inspect(local) == local_before
        assert inspect(remote) == remote_before

    assert not (root / "sentinel").exists()

    print("PASS: Invalid remote operations fail before transport")

    environment["TEST_SSH_MODE"] = "failure"

    result = c(
        "--to", "test-host",
        data=b"failed delivery",
        success=False,
    )

    assert b"delivery failed" in result.stderr

    assert inspect(local) == local_before
    assert inspect(remote) == remote_before

    print("PASS: Transport failure preserves local publication")

    environment["TEST_SSH_MODE"] = "normal"

    previous_log = log.read_bytes()

    for host in (
        "localhost",
        "127.0.0.1",
        socket.gethostname(),
    ):
        c(
            "--to", host,
            data=b"local destination",
        )

        assert paste(local) == b"local destination"
        assert inspect(remote) == remote_before
        assert log.read_bytes() == previous_log

    print("PASS: Local destinations bypass SSH")

    c(
        "--to", "localhost",
        "--file", "plain.txt",
    )

    assert paste(local) == native(
        "--file-uris", "plain.txt",
    )

    assert log.read_bytes() == previous_log

    print("PASS: Local destination supports typed file references")

    c(
        "--to", "user@localhost",
        data=b"explicit SSH identity",
    )

    assert paste(remote) == b"explicit SSH identity"

    recorded = json.loads(
        log.read_text().splitlines()[-1]
    )

    assert recorded[4] == "user@localhost"

    print("PASS: User-qualified destinations retain SSH semantics")

    # Restore a known local selection before remote
    # command qualification.
    native("--copy", data=b"local command sentinel")

    local_before = inspect(local)

    def command(*args, expected=0, data=b""):
        result = subprocess.run(
            [
                str(executable),
                "--to", "test-host",
                *args,
            ],
            cwd=root,
            env=environment,
            input=data,
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == expected, (
            args,
            result.returncode,
            result.stderr,
        )

        assert inspect(local) == local_before

        return result

    result = command(
        "--", "/bin/printf", "%s",
        "remote command output",
    )

    assert result.stdout == b""

    assert b"Copied to remote clipboard: test-host" in (
        result.stderr
    )

    assert paste(remote) == b"remote command output"

    print("PASS: Successful remote command publication")

    result = command(
        "--quiet", "--",
        sys.executable, "-c",
        "import os; "
        "os.write(1, b'captured stdout'); "
        "os.write(2, b'independent stderr')",
    )

    assert result.stdout == b""
    assert result.stderr == b"independent stderr"
    assert paste(remote) == b"captured stdout"

    print("PASS: Remote command stderr remains local")

    result = command(
        "--quiet", "--",
        sys.executable, "-c",
        "import os; os.write(1, b'failure diagnostic'); "
        "raise SystemExit(37)",
        expected=37,
    )

    assert result.stdout == b""
    assert result.stderr == b""
    assert paste(remote) == b"failure diagnostic"

    print("PASS: Failed remote command publishes diagnostics and retains status")

    remote_before = inspect(remote)
    previous_log = log.read_bytes()

    command(
        "--quiet", "--",
        sys.executable, "-c",
        "raise SystemExit(42)",
        expected=42,
    )

    assert inspect(remote) == remote_before
    assert log.read_bytes() == previous_log

    print("PASS: Empty failed command does not initiate SSH")

    command(
        "--quiet", "--", "/bin/true",
    )

    assert paste(remote) == b""

    print("PASS: Successful empty remote command publishes")

    command(
        "--quiet", "--", "/bin/cat",
        data=fixture,
    )

    assert paste(remote) == fixture

    print("PASS: Exact binary command output delivered remotely")

    remote_before = inspect(remote)
    previous_log = log.read_bytes()

    command(
        "--quiet", "--",
        str(root / "missing-executable"),
        expected=127,
    )

    assert inspect(remote) == remote_before
    assert log.read_bytes() == previous_log

    print("PASS: Command launch failure does not initiate SSH")

    argument = "$(touch sentinel); --to other --stdout"

    command(
        "--quiet", "--",
        "/bin/printf", "%s", argument,
    )

    assert paste(remote) == argument.encode()
    assert not (root / "sentinel").exists()

    print("PASS: Literal command arguments preserved")

    command(
        "--quiet", "--",
        "/bin/touch", "local-execution",
    )

    assert (root / "local-execution").is_file()

    print("PASS: Source command executes locally")

    remote_before = inspect(remote)

    environment["TEST_SSH_MODE"] = "failure"

    result = command(
        "--quiet", "--",
        "/bin/printf", "%s", "failed delivery",
        expected=1,
    )

    assert b"delivery failed" in result.stderr
    assert inspect(remote) == remote_before

    print("PASS: Transport failure takes precedence over command success")

    environment["TEST_SSH_MODE"] = "normal"

    previous_log = log.read_bytes()

    c(
        "--quiet", "--to", "localhost",
        "--", "/bin/printf", "%s",
        "direct local command",
    )

    assert paste(local) == b"direct local command"
    assert log.read_bytes() == previous_log
    assert inspect(remote) == remote_before

    print("PASS: Local command destination bypasses SSH")

    # Qualify remote export from committed local batches.
    batch = "remote-research"

    native("--copy", data=b"local batch sentinel")

    local_before = inspect(local)

    def report():
        return native(
            "--batch", batch, "--show",
        )

    def batch_command(
        *arguments,
        expected=0,
    ):
        result = subprocess.run(
            [
                str(executable),
                "--to", "test-host",
                "--batch", batch,
                *arguments,
            ],
            cwd=root,
            env=environment,
            input=b"",
            capture_output=True,
            start_new_session=True,
            timeout=10,
        )

        assert result.returncode == expected, (
            arguments,
            result.returncode,
            result.stderr,
        )

        assert inspect(local) == local_before

        return result

    native(
        "--batch", batch, "--append",
        data=b"independent initial record\n",
    )

    remote_before = inspect(remote)

    assert inspect(local) == local_before

    print("PASS: Initial batch accumulation remains independent")

    result = batch_command(
        "--", "/bin/printf", "%s",
        "first remote batch command",
    )

    committed = report()

    assert result.stdout == b""

    assert b"Copied to remote clipboard: test-host" in (
        result.stderr
    )

    assert committed.startswith(
        b"independent initial record\n"
    )

    assert committed.endswith(
        b"===== OUTPUT =====\n"
        b"first remote batch command\n"
    )

    assert paste(remote) == committed

    print("PASS: Remote batch command delivers complete committed report")

    previous = committed

    result = batch_command(
        "--quiet", "--raw", "--",
        sys.executable, "-c",
        "import os; "
        "os.write(2, b'failed batch diagnostic'); "
        "raise SystemExit(37)",
        expected=37,
    )

    committed = report()

    assert result.stdout == b""
    assert result.stderr == b""
    assert committed.startswith(previous)

    assert committed.endswith(
        b"===== EXIT STATUS =====\n37\n"
        b"===== OUTPUT =====\n"
        b"failed batch diagnostic\n"
    )

    assert paste(remote) == committed

    print("PASS: Failed batch diagnostics delivered with original exit status")

    remote_before = inspect(remote)

    environment["TEST_SSH_MODE"] = "failure"

    previous = committed

    result = batch_command(
        "--quiet", "--",
        sys.executable, "-c",
        "from pathlib import Path; "
        "p = Path('executions'); "
        "p.write_bytes("
        "(p.read_bytes() if p.exists() else b'') + b'x'"
        "); "
        "print('retained after transport failure'); "
        "raise SystemExit(42)",
        expected=1,
    )

    assert b"delivery failed" in result.stderr

    committed = report()

    assert committed.startswith(previous)

    assert committed.endswith(
        b"===== OUTPUT =====\n"
        b"retained after transport failure\n\n"
    )

    assert inspect(remote) == remote_before

    assert (
        root / "executions"
    ).read_bytes() == b"x"

    print("PASS: Failed SSH delivery preserves committed batch")
    print("PASS: Infrastructure failure takes precedence over source status")

    environment["TEST_SSH_MODE"] = "normal"

    result = batch_command(
        "--quiet", "--show",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    assert paste(remote) == committed
    assert report() == committed

    assert (
        root / "executions"
    ).read_bytes() == b"x"

    print("PASS: Batch retry delivers without repeating source execution")

    # A missing executable still creates a diagnostic
    # report according to accepted batch semantics.
    result = batch_command(
        "--quiet", "--",
        str(root / "missing-batch-executable"),
        expected=127,
    )

    committed = report()

    assert paste(remote) == committed

    assert b"===== EXIT STATUS =====\n127\n" in (
        committed
    )

    print("PASS: Batch launch failure diagnostics delivered")

    # Preserve option-shaped command arguments.
    batch_command(
        "--quiet", "--raw", "--",
        "/bin/printf", "%s",
        "--to another-host --stdout",
    )

    committed = report()

    assert committed.endswith(
        b"===== OUTPUT =====\n"
        b"--to another-host --stdout\n"
    )

    assert paste(remote) == committed

    print("PASS: Batch command argument boundary preserved")

    remote_before = inspect(remote)
    previous_log = log.read_bytes()

    sentinel = root / "batch-invalid-sentinel"

    invalid_requests = (
        (
            "--to", "test-host", "--stdout",
            "--batch", batch, "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--clipboard",
            "--batch", batch,
            "--to", "test-host", "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--batch", batch,
            "--to", "test-host",
            "--to", "other-host",
            "--show",
        ),
        (
            "--to", "test-host",
            "--batch", batch, "--append",
        ),
        (
            "--to", "test-host",
            "--batch", batch, "--clear",
        ),
        (
            "--to", "test-host",
            "--batch", batch, "--path",
        ),
        (
            "--to", "invalid host",
            "--batch", batch, "--",
            "/bin/touch", str(sentinel),
        ),
        (
            "--to", "test-host",
            "--batch", "missing-batch", "--show",
        ),
    )

    for arguments in invalid_requests:
        result = c(
            *arguments,
            data=b"must not append",
            success=False,
        )

        assert result.stdout == b""
        assert result.stderr

        assert report() == committed
        assert inspect(local) == local_before
        assert inspect(remote) == remote_before
        assert log.read_bytes() == previous_log

    assert not sentinel.exists()

    print("PASS: Invalid remote batches rejected before execution or delivery")

    for host in ("test-host", "localhost"):
        invoke(
            binary,
            "--to", host,
            "--batch", batch, "--show",
            success=False,
        )

        assert inspect(local) == local_before
        assert inspect(remote) == remote_before
        assert log.read_bytes() == previous_log

    print("PASS: Native batch interface retains its explicit destination contract")

    c(
        "--quiet",
        "--batch", batch,
        "--to", "localhost",
        "--show",
    )

    assert paste(local) == committed
    assert log.read_bytes() == previous_log
    assert inspect(remote) == remote_before

    print("PASS: Local batch destination bypasses SSH")

    # Verify an active source command cannot publish
    # a partial batch when externally cancelled.
    import signal
    import time

    native("--copy", data=b"cancellation sentinel")

    local_before = inspect(local)
    remote_before = inspect(remote)

    previous_log = log.read_bytes()

    ready = root / "batch-ready"

    process = subprocess.Popen(
        [
            str(executable),
            "--quiet",
            "--to", "test-host",
            "--batch", batch,
            "--raw", "--",
            sys.executable, "-c",
            (
                "import os, sys, time; "
                "from pathlib import Path; "
                "os.write(1, b'partial report'); "
                "Path(sys.argv[1]).write_text('ready'); "
                "time.sleep(30)"
            ),
            str(ready),
        ],
        cwd=root,
        env=environment,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        start_new_session=True,
    )

    try:
        deadline = time.monotonic() + 3

        while not ready.exists():
            assert process.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.005)

        assert report() == committed

        process.send_signal(signal.SIGTERM)

        stdout, _ = process.communicate(timeout=6)

        assert process.returncode == 143
        assert stdout == b""

        assert report() == committed
        assert inspect(local) == local_before
        assert inspect(remote) == remote_before
        assert log.read_bytes() == previous_log

        print("PASS: External cancellation prevents remote batch append and delivery")

    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGTERM)

            try:
                process.communicate(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate(timeout=3)

    native("--batch", batch, "--clear")

    assert not list(
        (local / ".batches").iterdir()
    )

    print("PASS: Complete committed batch release")

    native("--clear")
    native("--clear", store=remote)

    assert sorted(
        p.name for p in local.iterdir()
    ) == [".batches"]

    assert not list(
        (local / ".batches").iterdir()
    )

    assert not list(remote.iterdir())

    print("PASS: Complete preparation and selection release")

print("===== COMPATIBILITY REMOTE ACCEPTANCE PASSED =====")
