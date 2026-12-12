"""Actual Wayland data-device lifecycle qualification."""

import os
import selectors
import shutil
import signal
import subprocess
import sys
import tempfile
import time

from pathlib import Path

adapter = str(Path(sys.argv[1]).resolve())


def terminate(process):
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass

    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait(timeout=3)


with tempfile.TemporaryDirectory(
    prefix="catcopy-wayland-observe-",
    dir=f"/run/user/{os.getuid()}",
) as temporary:

    root = Path(temporary)
    env = os.environ.copy()

    for variable in (
        "DISPLAY",
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "WAYLAND_SOCKET",
        "DBUS_SESSION_BUS_ADDRESS",
        "DBUS_SESSION_BUS_PID",
        "SESSION_MANAGER",
        "KDE_FULL_SESSION",
        "KDE_SESSION_VERSION",
        "SWAYSOCK",
        "QT_QPA_PLATFORM",
    ):
        env.pop(variable, None)

    for variable, directory in (
        ("HOME", "home"),
        ("XDG_RUNTIME_DIR", "runtime"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("CATCOPY_STORE", "store"),
    ):
        path = root / directory
        path.mkdir(mode=0o700)
        env[variable] = str(path)

    env.update({
        "QT_QPA_PLATFORM": "offscreen",
        "NO_AT_BRIDGE": "1",
        "QT_ACCESSIBILITY": "0",
        "LIBGL_ALWAYS_SOFTWARE": "1",
        "XDG_SESSION_TYPE": "wayland",
        "XDG_CURRENT_DESKTOP": "KDE",
        "WAYLAND_DISPLAY": "wayland-catcopy",
    })

    socket = (
        Path(env["XDG_RUNTIME_DIR"])
        / env["WAYLAND_DISPLAY"]
    )

    processes = []
    observer = None
    pending = bytearray()

    def start(args, **options):
        process = subprocess.Popen(
            args,
            env=env,
            start_new_session=True,
            **options,
        )

        processes.append(process)

        return process

    def command(*args):
        return subprocess.run(
            args,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            check=True,
            timeout=5,
        ).stdout

    def event(predicate, timeout=5):
        deadline = time.monotonic() + timeout

        with selectors.DefaultSelector() as selector:
            selector.register(
                observer.stdout,
                selectors.EVENT_READ,
            )

            while time.monotonic() < deadline:
                while b"\n" in pending:
                    line, _, remaining = (
                        pending.partition(b"\n")
                    )

                    pending[:] = remaining
                    line = bytes(line)

                    print(
                        "Observer:",
                        line.decode(errors="replace"),
                    )

                    if predicate(line):
                        return line

                remaining = (
                    deadline - time.monotonic()
                )

                if remaining <= 0:
                    break

                assert selector.select(remaining), (
                    "Observer event timed out"
                )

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
            "Expected observer event missing"
        )

    def selection(generation, present):
        expected = (
            f"selection generation={generation} "
        ).encode()

        line = event(
            lambda line: line.startswith(expected)
        )

        fields = dict(
            field.split(b"=", 1)
            for field in line.split()[1:]
        )

        assert fields[b"present"] == (
            b"true" if present else b"false"
        )

        types = []

        for _ in range(int(fields[b"types"])):
            types.append(
                event(
                    lambda line: line.startswith(b"mime ")
                )
            )

        return fields, types

    def copy(payload, media, primary=False):
        fixture = root / "payload"
        fixture.write_bytes(payload)

        args = [
            "wl-copy",
            "--foreground",
            "--type", media,
        ]

        if primary:
            args.append("--primary")

        with fixture.open("rb") as source:
            return start(
                args,
                stdin=source,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

    def paste(media, primary=False):
        args = [
            "wl-paste",
            "--no-newline",
            "--type", media,
        ]

        if primary:
            args.append("--primary")

        return command(*args)

    def sample():
        proc = Path("/proc") / str(observer.pid)

        fields = (
            proc / "stat"
        ).read_text().rsplit(")", 1)[1].split()

        status = dict(
            line.split(":", 1)
            for line in (
                proc / "status"
            ).read_text().splitlines()
            if ":" in line
        )

        switches = (
            int(status["voluntary_ctxt_switches"])
            + int(status["nonvoluntary_ctxt_switches"])
        )

        cpu = int(fields[11]) + int(fields[12])

        return cpu, switches, status

    log = root / "kwin.log"
    diagnostics = root / "observer.log"

    with log.open("wb") as output:
        compositor = start(
            [
                "dbus-run-session",
                "--",
                "kwin_wayland",
                "--virtual",
                "--no-lockscreen",
                "--no-global-shortcuts",
                "--no-kactivities",
                "--socket", socket.name,
            ],
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=subprocess.STDOUT,
        )

    try:
        deadline = time.monotonic() + 5

        while not socket.is_socket():
            assert compositor.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.02)

        with diagnostics.open("wb") as output:
            observer = start(
                [adapter, "--observe"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=output,
                bufsize=0,
            )

        fields, _ = selection(1, False)

        assert fields[b"initial"] == b"true"

        event(lambda line: line == b"ready")

        print("PASS: Initial empty clipboard observed")

        text = "Wayland observation — åäö\n".encode()

        owner = copy(
            text,
            "text/plain;charset=utf-8",
        )

        fields, types = selection(2, True)

        assert fields[b"initial"] == b"false"
        assert any(
            b"text/plain;charset=utf-8" in line
            for line in types
        )

        assert paste(
            "text/plain;charset=utf-8"
        ) == text

        assert owner.poll() is None

        print("PASS: Exact external selection preserved")

        # Primary selection must not become an
        # ordinary clipboard generation.
        primary = copy(
            b"Independent primary selection",
            "text/plain",
            primary=True,
        )

        deadline = time.monotonic() + 5

        while True:
            try:
                if paste(
                    "text/plain",
                    primary=True,
                ) == b"Independent primary selection":
                    break

            except subprocess.CalledProcessError:
                pass

            assert primary.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        binary = bytes(range(256)) * 256

        owner = copy(
            binary,
            "application/octet-stream",
        )

        _, types = selection(3, True)

        assert any(
            b"application/octet-stream" in line
            for line in types
        )

        assert paste(
            "application/octet-stream"
        ) == binary

        print("PASS: Binary offer observed")
        print("PASS: Primary selection remains independent")

        # Repeated generations exercise object
        # replacement and destruction.
        proc = Path("/proc") / str(observer.pid)
        baseline_fds = len(list((proc / "fd").iterdir()))

        generation = 3

        for index in range(32):
            payload = f"Replacement {index}".encode()

            owner = copy(
                payload,
                "text/plain",
            )

            generation += 1

            selection(generation, True)

            assert paste("text/plain") == payload

        assert len(
            list((proc / "fd").iterdir())
        ) == baseline_fds

        print("PASS: 32 consecutive offer replacements")
        print("PASS: No observed descriptor accumulation")

        command("wl-copy", "--clear")

        generation += 1

        selection(generation, False)

        print("PASS: Clipboard clearing observed")

        assert not list(
            Path(env["CATCOPY_STORE"]).iterdir()
        )

        print("PASS: Native store remains untouched")

        time.sleep(0.1)

        before_cpu, before_switches, _ = sample()

        time.sleep(2)

        after_cpu, after_switches, status = sample()

        print(
            "Idle CPU ticks:",
            after_cpu - before_cpu,
        )

        print(
            "Idle context switches:",
            after_switches - before_switches,
        )

        print("Threads:", status["Threads"].strip())
        print("RSS:", status["VmRSS"].strip())

        assert before_cpu == after_cpu
        assert before_switches == after_switches
        assert status["Threads"].strip() == "1"

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():
            if line.startswith(
                ("Pss:", "Private_Dirty:")
            ):
                print(line)

        print("PASS: Single-threaded event-driven idle")

        terminate(compositor)

        observer.wait(timeout=5)

        assert observer.returncode != 0

        print("PASS: Compositor loss terminates observer")

    finally:
        for process in reversed(processes):
            terminate(process)

        # Portal activation may leave a disconnected
        # FUSE mount after the private D-Bus session exits.
        # Only release mounts inside this exact fixture.
        mount = Path(env["XDG_RUNTIME_DIR"]) / "doc"

        def mounted():
            return any(
                line.split()[4] == str(mount)
                for line in Path(
                    "/proc/self/mountinfo"
                ).read_text().splitlines()
            )

        if mounted():
            unmount = (
                shutil.which("fusermount3")
                or shutil.which("fusermount")
            )

            assert unmount, "FUSE cleanup utility unavailable"

            result = subprocess.run(
                [unmount, "-uz", str(mount)],
                timeout=5,
                capture_output=True,
            )

            # The portal may independently unmount
            # between the initial check and fusermount.
            # Actual mount absence is authoritative.
            deadline = time.monotonic() + 3

            while mounted():
                assert time.monotonic() < deadline, (
                    result.returncode,
                    result.stderr,
                )
                time.sleep(0.02)

            if result.returncode != 0:
                print(
                    "PASS: Fixture mount disappeared "
                    "during cleanup"
                )
            else:
                print(
                    "PASS: Fixture document mount released"
                )

        print("===== OBSERVER DIAGNOSTICS =====")

        if diagnostics.exists():
            print(
                diagnostics.read_text(
                    errors="replace"
                )[-2000:]
            )

        print("===== COMPOSITOR DIAGNOSTIC TAIL =====")

        print(
            log.read_text(
                errors="replace"
            )[-1000:]
        )

print("===== ACTUAL WAYLAND OBSERVATION ACCEPTED =====")
