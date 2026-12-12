#!/usr/bin/env python3

"""Isolated native and X11 descriptor-driven observation."""

import os
import selectors
import subprocess
import sys
import tempfile
import time

from pathlib import Path

native = str(Path(sys.argv[1]).resolve())
adapter = str(Path(sys.argv[2]).resolve())

with tempfile.TemporaryDirectory(
    prefix="catcopy-x11-events-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    read_fd, write_fd = os.pipe()

    xvfb = subprocess.Popen(
        [
            "Xvfb",
            "-displayfd", str(write_fd),
            "-screen", "0", "800x600x24",
            "-nolisten", "tcp",
        ],
        pass_fds=(write_fd,),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )

    os.close(write_fd)

    observer = None
    owners = []

    try:
        with os.fdopen(read_fd, "rb") as stream:
            with selectors.DefaultSelector() as selector:
                selector.register(
                    stream,
                    selectors.EVENT_READ,
                )

                assert selector.select(5)

                display = (
                    ":"
                    + stream.readline().decode().strip()
                )

        environment = os.environ.copy()

        environment.pop("XAUTHORITY", None)
        environment.pop("WAYLAND_DISPLAY", None)

        environment.update({
            "DISPLAY": display,
            "CATCOPY_STORE": str(store),
        })

        def command(*args, data=b""):
            result = subprocess.run(
                args,
                env=environment,
                input=data,
                capture_output=True,
                timeout=5,
            )

            assert result.returncode == 0, (
                args,
                result.stderr,
            )

            return result.stdout

        observer = subprocess.Popen(
            [adapter, "--observe"],
            env=environment,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )

        pending = bytearray()

        def wait_event(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            with selectors.DefaultSelector() as selector:
                selector.register(
                    observer.stdout,
                    selectors.EVENT_READ,
                )

                while time.monotonic() < deadline:
                    while b"\n" in pending:
                        line, _, remaining = pending.partition(
                            b"\n"
                        )

                        pending[:] = remaining

                        if predicate(line):
                            return line

                    remaining = (
                        deadline - time.monotonic()
                    )

                    if remaining <= 0:
                        break

                    if not selector.select(remaining):
                        break

                    data = os.read(
                        observer.stdout.fileno(),
                        65536,
                    )

                    assert data, (
                        "Observer disconnected",
                        observer.poll(),
                    )

                    pending.extend(data)

            raise AssertionError(
                "Expected observer event not received"
            )

        wait_event(lambda line: line == b"ready")

        print("PASS: Optional X11 observer ready")

        command(
            native,
            "--copy",
            data=b"native event fixture",
        )

        wait_event(
            lambda line: line == b"native changed"
        )

        assert command(
            native, "--paste"
        ) == b"native event fixture"

        print("PASS: Native selection notification delivered")

        command(native, "--clear")

        wait_event(
            lambda line: line == b"native cleared"
        )

        print("PASS: Native clear notification delivered")

        owner = subprocess.Popen(
            [
                "xclip",
                "-selection", "clipboard",
                "-in",
                "-quiet",
            ],
            env=environment,
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        owners.append(owner)

        owner.stdin.write(b"graphical event fixture")
        owner.stdin.close()

        wait_event(
            lambda line: (
                line.startswith(b"x11 owner=")
                and not line.startswith(b"x11 owner=0 ")
            )
        )

        print("PASS: XFixes ownership notification delivered")

        assert command(
            "xclip",
            "-selection", "clipboard",
            "-out",
        ) == b"graphical event fixture"

        assert not list(store.iterdir())

        print("PASS: Observer does not acquire or publish clipboard content")

        owner.terminate()
        owner.wait(timeout=5)

        wait_event(
            lambda line: line.startswith(
                b"x11 owner=0 "
            )
        )

        print("PASS: X11 ownership release notification delivered")

        # Measure actual process state during a
        # deliberately idle interval.
        time.sleep(0.1)

        proc = Path("/proc") / str(observer.pid)

        def sample():
            stat = (
                proc / "stat"
            ).read_text()

            fields = stat.rsplit(")", 1)[1].split()

            cpu = int(fields[11]) + int(fields[12])

            status = {}

            for line in (
                proc / "status"
            ).read_text().splitlines():
                key, _, value = line.partition(":")

                status[key] = value.strip()

            switches = (
                int(status["voluntary_ctxt_switches"])
                + int(status["nonvoluntary_ctxt_switches"])
            )

            return cpu, switches, status

        before_cpu, before_switches, _ = sample()

        time.sleep(2)

        after_cpu, after_switches, status = sample()

        cpu_delta = after_cpu - before_cpu
        switch_delta = after_switches - before_switches

        print("Idle CPU ticks:", cpu_delta)
        print("Idle context switches:", switch_delta)
        print("Threads:", status["Threads"])
        print("RSS:", status["VmRSS"])

        assert cpu_delta == 0
        assert switch_delta == 0
        assert status["Threads"] == "1"

        print("PASS: No observed idle CPU or periodic wakeups")

        if (proc / "smaps_rollup").exists():
            for line in (
                proc / "smaps_rollup"
            ).read_text().splitlines():
                if line.startswith(
                    ("Pss:", "Private_Dirty:")
                ):
                    print(line)

        observer.terminate()
        observer.wait(timeout=5)

        print("PASS: Optional observer released")

    finally:
        for process in [observer, *owners, xvfb]:
            if (
                process is not None
                and process.poll() is None
            ):
                process.terminate()

                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=3)

print("===== OPTIONAL X11 EVENT ACCEPTANCE PASSED =====")
