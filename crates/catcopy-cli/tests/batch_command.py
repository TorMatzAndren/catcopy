#!/usr/bin/env python3

"""Raw native command report acceptance."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
environment = os.environ.copy()

for key in (
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "CATCOPY_STORE",
):
    environment.pop(key, None)


with tempfile.TemporaryDirectory(
    prefix="catcopy-batch-command-",
) as temporary:

    root = Path(temporary)
    store = root / "store"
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

        return result

    def execute(name, *args, status=0):
        return invoke(
            "--batch", name,
            "--raw", "--",
            *args,
            status=status,
        )

    def show(name):
        return invoke(
            "--batch", name, "--show",
        ).stdout

    invoke("--copy", data=b"user clipboard")

    original = invoke("--inspect").stdout

    result = execute(
        "report",
        sys.executable,
        "-c",
        """
import os
os.write(1, b'first stdout\\n')
os.write(2, b'second stderr\\n')
os.write(1, b'third stdout\\n')
""",
    )

    assert result.stdout == b""
    assert result.stderr == b""

    report = show("report")

    assert report.endswith(
        b"===== EXIT STATUS =====\n"
        b"0\n===== OUTPUT =====\n"
        b"first stdout\n"
        b"second stderr\n"
        b"third stdout\n\n"
    )

    print("PASS: Ordered combined stdout and stderr")

    execute(
        "report",
        sys.executable,
        "-c",
        """
import os
os.write(2, b'failed diagnostic\\n')
raise SystemExit(37)
""",
        status=37,
    )

    combined = show("report")

    assert combined.startswith(report)

    assert combined.endswith(
        b"===== EXIT STATUS =====\n"
        b"37\n===== OUTPUT =====\n"
        b"failed diagnostic\n\n"
    )

    print("PASS: Failed command retained with exact status")

    nonexistent = root / "missing-executable"

    result = execute(
        "launch-failure",
        str(nonexistent),
        status=127,
    )

    assert result.stdout == b""

    missing_report = show("launch-failure")

    assert (
        b"===== EXIT STATUS =====\n127\n"
        in missing_report
    )

    assert (
        b"command launch failed"
        in missing_report
    )

    print("PASS: Missing executable retained as status 127")

    nonexecutable = root / "nonexecutable"

    nonexecutable.write_bytes(b"not executable")
    nonexecutable.chmod(0o600)

    execute(
        "launch-failure",
        str(nonexecutable),
        status=126,
    )

    failure_report = show("launch-failure")

    assert failure_report.startswith(
        missing_report
    )

    assert (
        b"===== EXIT STATUS =====\n126\n"
        in failure_report
    )

    print("PASS: Permission-denied launch retained as status 126")

    execute("empty", "/bin/true")

    assert show("empty").endswith(
        b"0\n===== OUTPUT =====\n\n"
    )

    print("PASS: Empty command still produces report")

    execute(
        "binary",
        sys.executable,
        "-c",
        "import os; os.write(1, bytes(range(256)))",
    )

    assert show("binary").endswith(
        bytes(range(256)) + b"\n"
    )

    print("PASS: Raw binary output preserved")

    execute(
        "environment",
        sys.executable,
        "-c",
        """
import os
print(os.environ["TERM"])
print(os.environ["NO_COLOR"])
print(os.environ["COLUMNS"])
""",
    )

    assert show("environment").endswith(
        b"dumb\n1\n100000\n\n"
    )

    print("PASS: Legacy command environment retained")

    sentinel = root / "must-not-exist"

    argument = f"$(touch {sentinel})"

    execute(
        "literal",
        "/bin/printf",
        "%s",
        argument,
    )

    assert show("literal").endswith(
        argument.encode() + b"\n"
    )

    assert not sentinel.exists()

    print("PASS: Literal arguments without shell evaluation")

    result = invoke(
        "--batch", "stdin",
        "--raw", "--",
        "/bin/cat",
        data=b"inherited input",
    )

    assert result.stdout == b""

    assert show("stdin").endswith(
        b"inherited input\n"
    )

    print("PASS: Command inherits stdin")

    # A running command must not hold the mutation lock.
    # Cancelling it must not append an incomplete record.

    previous = show("report")
    ready = root / "ready"

    process = subprocess.Popen(
        [
            binary,
            "--batch", "report",
            "--raw", "--",
            sys.executable,
            "-c",
            """
import os
import sys
import time
from pathlib import Path

os.write(1, b"uncommitted output")

Path(sys.argv[1]).write_text("ready")

time.sleep(30)
""",
            str(ready),
        ],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=environment,
        start_new_session=True,
    )

    try:
        deadline = time.monotonic() + 3

        while not ready.exists():
            assert process.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.005)

        assert show("report") == previous

        invoke(
            "--batch", "report", "--append",
            data=b"concurrent report contribution\n",
        )

        expected = (
            previous
            + b"concurrent report contribution\n"
        )

        assert show("report") == expected

        os.kill(process.pid, signal.SIGTERM)

        process.communicate(timeout=6)

        assert process.returncode == 143

        assert show("report") == expected

        print("PASS: Running commands do not hold batch lock")
        print("PASS: Cancelled commands do not append partial reports")

    finally:
        if process.poll() is None:
            process.send_signal(signal.SIGTERM)

            try:
                process.communicate(timeout=6)
            except subprocess.TimeoutExpired:
                process.kill()
                process.communicate(timeout=3)

    execute(
        "large",
        sys.executable,
        "-c",
        """
import os
for _ in range(256):
    os.write(1, b'A' * 65536)
""",
    )

    assert show("large").endswith(
        b"A" * (16 * 1048576) + b"\n"
    )

    print("PASS: Exact 16 MiB streaming command report")

    assert invoke("--inspect").stdout == original

    assert invoke("--paste").stdout == b"user clipboard"

    print("PASS: User clipboard identity preserved")

    for name in (
        "report",
        "launch-failure",
        "empty",
        "binary",
        "environment",
        "literal",
        "stdin",
        "large",
    ):
        invoke("--batch", name, "--clear")

    assert not list(
        (store / ".batches").iterdir()
    )

    invoke("--clear")

    assert sorted(
        p.name for p in store.iterdir()
    ) == [".batches"]

    print("PASS: Complete report and preparation release")

print("===== RAW BATCH COMMAND ACCEPTANCE PASSED =====")
