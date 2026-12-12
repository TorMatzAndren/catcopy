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
native = str(Path(sys.argv[2]).resolve())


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

        import json
        import hashlib

        def cc(*arguments, data=b""):
            return subprocess.run(
                [native, *arguments],
                input=data,
                env=env,
                capture_output=True,
                check=True,
                timeout=5,
            ).stdout

        def inspect():
            return json.loads(
                cc("--inspect")
            )

        def imported():
            line = event(
                lambda line: line.startswith(
                    b"imported "
                ),
                timeout=10,
            )

            identity = line.split()[1].decode()

            assert inspect()["id"] == identity

            return identity

        def exact(media, payload):
            assert cc(
                "--paste",
                "--mime", media,
            ) == payload

            print(
                "PASS: Exact incoming",
                media,
                len(payload),
                "bytes",
                hashlib.sha256(payload).hexdigest(),
            )

        cc(
            "--copy",
            "--mime", "text/plain",
            data=b"Retained native baseline",
        )

        policy = (
            Path(env["CATCOPY_STORE"])
            / ".observation-policy"
        )

        policy.write_bytes(
            b"CCOR1 67108864 256\n"
        )

        policy.chmod(0o600)

        initial = "Existing graphical offer — åäö\n".encode()

        owner = copy(
            initial,
            "text/plain;charset=utf-8",
        )

        deadline = time.monotonic() + 5

        while True:
            try:
                if paste(
                    "text/plain;charset=utf-8"
                ) == initial:
                    break

            except subprocess.CalledProcessError:
                pass

            assert owner.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        with diagnostics.open("wb") as output:
            observer = start(
                [adapter, "--acquire"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=output,
                bufsize=0,
            )

        event(lambda line: line == b"ready")

        initial_id = imported()

        exact(
            "text/plain;charset=utf-8",
            initial,
        )

        exact("text/plain", initial)

        assert owner.poll() is None

        print("PASS: Existing graphical offer acquired")
        print("PASS: Multi-MIME text acquired atomically")

        for size in (0, 65536, 16777216):
            payload = (
                bytes(range(256))
                * ((size + 255) // 256)
            )[:size]

            started = time.monotonic()

            owner = copy(
                payload,
                "application/octet-stream",
            )

            identity = imported()

            elapsed = time.monotonic() - started

            assert identity != initial_id

            exact(
                "application/octet-stream",
                payload,
            )

            assert owner.poll() is None

            print(
                f"Acquisition elapsed: "
                f"{size} bytes, {elapsed:.6f}s"
            )

        # A deliberate identical copy must still
        # be a distinct native publication.
        payload = b"Repeated identical graphical publication"

        first = copy(
            payload,
            "application/octet-stream",
        )

        first_id = imported()

        second = copy(
            payload,
            "application/octet-stream",
        )

        second_id = imported()

        assert first_id != second_id

        exact(
            "application/octet-stream",
            payload,
        )

        print("PASS: Identical copies retain distinct identities")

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

        assert inspect()["id"] == second_id

        print("PASS: Primary selection remains independent")

        # Acquire-only mode must never replace
        # graphical ownership after a native copy.
        native_payload = b"Independent native publication"

        cc(
            "--copy",
            "--private",
            "--mime", "text/plain",
            data=native_payload,
        )

        native_id = inspect()["id"]

        assert paste(
            "application/octet-stream"
        ) == payload

        time.sleep(0.1)

        assert inspect()["id"] == native_id

        assert cc("--paste") == native_payload

        print("PASS: Native copy does not alter graphical ownership")

        command("wl-copy", "--clear")

        event(
            lambda line: (
                line.startswith(b"selection ")
                and b"present=false" in line
            )
        )

        assert inspect()["id"] == native_id

        print("PASS: Graphical clear preserves native selection")

        assert cc("--pending") == b""

        print("PASS: Graphical acquisition creates no history")

        time.sleep(0.1)

        before_cpu, before_switches, _ = sample()

        time.sleep(2)

        after_cpu, after_switches, status = sample()

        assert before_cpu == after_cpu
        assert before_switches == after_switches
        assert status["Threads"].strip() == "1"

        print("Idle CPU ticks: 0")
        print("Idle context switches: 0")
        print("Threads:", status["Threads"].strip())
        print("RSS:", status["VmRSS"].strip())

        proc = Path("/proc") / str(observer.pid)

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():
            if line.startswith(
                ("Pss:", "Private_Dirty:")
            ):
                print(line)

        terminate(compositor)

        observer.wait(timeout=5)

        assert observer.returncode != 0

        print("PASS: Compositor loss terminates acquisition")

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

print("===== ACTUAL WAYLAND ACQUISITION ACCEPTED =====")
