#!/usr/bin/env python3

"""Native headless process ownership acceptance."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())
python = sys.executable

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


def process_state(pid):
    try:
        source = Path(f"/proc/{pid}/stat").read_text()
    except FileNotFoundError:
        return None

    return source.rsplit(")", 1)[1].split()[0]


with tempfile.TemporaryDirectory(
    prefix="catcopy-process-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *map(str, args)],
            input=data,
            capture_output=True,
            env=environment,
            start_new_session=True,
            timeout=5,
        )

        if success:
            assert result.returncode == 0, result.stderr
        else:
            assert result.returncode != 0

        return result

    invoke("--copy", data=b"previous clipboard")

    invoke(
        "--copy", "--",
        python, "-c",
        """
import json
import os

print(json.dumps({
    "pid": os.getpid(),
    "pgid": os.getpgrp(),
    "sid": os.getsid(0),
    "parent": os.getppid(),
    "parent_group": os.getpgid(os.getppid()),
    "parent_session": os.getsid(os.getppid()),
}))
""",
    )

    identity = json.loads(
        invoke("--paste").stdout
    )

    assert identity["pid"] == identity["pgid"]

    assert (
        identity["pgid"]
        != identity["parent_group"]
    )

    assert (
        identity["sid"]
        == identity["parent_session"]
    )

    print("PASS: Independent command process group")
    print("PASS: Original process session preserved")

    invoke(
        "--copy", "--",
        python, "-c",
        """
import json
import os
import subprocess
import sys

descendant = subprocess.check_output([
    sys.executable,
    "-c",
    "import os; print(os.getpgrp())",
])

print(json.dumps({
    "group": os.getpgrp(),
    "descendant_group": int(descendant),
}))
""",
    )

    identity = json.loads(
        invoke("--paste").stdout
    )

    assert (
        identity["group"]
        == identity["descendant_group"]
    )

    print("PASS: Ordinary descendants inherit owned group")

    invoke("--copy", data=b"preserved payload")

    before = json.loads(
        invoke("--inspect").stdout
    )

    failure = invoke(
        "--copy", "--",
        python, "-c",
        """
import sys

print("must not be published")
sys.exit(37)
""",
        success=False,
    )

    assert failure.returncode == 37

    assert json.loads(
        invoke("--inspect").stdout
    ) == before

    print("PASS: Failed group command preserves publication")

    # Inject a real storage failure after command launch,
    # while the command and its descendant are still alive.
    #
    # Only the isolated qualification store is modified.

    assert os.geteuid() != 0, (
        "Run this qualification as an ordinary user"
    )

    evidence = root / "processes.json"

    child_code = r"""
import json
import os
import subprocess
import sys
import time

store = sys.argv[1]
evidence = sys.argv[2]

descendant = subprocess.Popen([
    sys.executable,
    "-c",
    "import time; time.sleep(20)",
])

with open(evidence, "w") as output:
    json.dump({
        "child": os.getpid(),
        "group": os.getpgrp(),
        "descendant": descendant.pid,
    }, output)

os.chmod(store, 0o500)

print("trigger storage failure", flush=True)

time.sleep(20)
"""

    process = subprocess.Popen(
        [
            binary,
            "--copy", "--",
            python, "-c", child_code,
            str(store), str(evidence),
        ],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=environment,
        start_new_session=True,
    )

    recorded = None

    try:
        output, error = process.communicate(
            timeout=5
        )

        assert evidence.is_file()

        recorded = json.loads(
            evidence.read_text()
        )

        assert process.returncode != 0
        assert output == b""
        assert error

        assert (
            recorded["child"]
            == recorded["group"]
        )

        deadline = time.monotonic() + 2

        while time.monotonic() < deadline:
            states = [
                process_state(recorded["child"]),
                process_state(recorded["descendant"]),
            ]

            if all(
                state in (None, "Z")
                for state in states
            ):
                break

            time.sleep(0.02)

        assert process_state(
            recorded["child"]
        ) is None, "Direct child was not reaped"

        assert process_state(
            recorded["descendant"]
        ) in (None, "Z"), (
            "Descendant remains alive"
        )

        print("PASS: Storage failure terminates owned group")
        print("PASS: Direct child reaped")
        print("PASS: Ordinary descendant no longer executing")

    finally:
        store.chmod(0o700)

        if recorded is None and evidence.is_file():
            recorded = json.loads(
                evidence.read_text()
            )

        if process.poll() is None:
            process.kill()

            # Cleanup only the recorded test processes.
            if recorded is not None:
                for key in ("child", "descendant"):
                    pid = recorded[key]

                    if process_state(pid) not in (
                        None, "Z"
                    ):
                        try:
                            os.kill(pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass

            process.communicate(timeout=3)

    assert invoke("--paste").stdout == (
        b"preserved payload"
    )

    assert json.loads(
        invoke("--inspect").stdout
    ) == before

    assert len(list(store.iterdir())) == 1

    print("PASS: Failed capture preserves old clipboard")
    print("PASS: No failed publication retained")

    invoke("--clear")

    assert not list(store.iterdir())

print("===== PROCESS LIFECYCLE ACCEPTANCE PASSED =====")
