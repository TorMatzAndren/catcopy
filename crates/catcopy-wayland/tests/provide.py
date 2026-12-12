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

        def cc(*arguments, data=b""):
            return subprocess.run(
                [native, *arguments],
                input=data,
                env=env,
                capture_output=True,
                check=True,
                timeout=5,
            ).stdout

        def expect_payload(media, payload):
            deadline = time.monotonic() + 5

            while time.monotonic() < deadline:
                assert observer.poll() is None

                try:
                    result = paste(media)

                    if result == payload:
                        return

                except subprocess.CalledProcessError:
                    pass

                time.sleep(0.02)

            raise AssertionError(
                "Expected graphical payload unavailable"
            )

        initial = "Native Wayland publication — åäö\n".encode()

        cc(
            "--copy",
            "--mime", "text/plain;charset=utf-8",
            data=initial,
        )

        with diagnostics.open("wb") as output:
            observer = start(
                [adapter, "--provide"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=output,
                bufsize=0,
            )

        event(lambda line: line == b"ready")

        expect_payload(
            "text/plain;charset=utf-8",
            initial,
        )

        assert cc("--paste") == initial

        print("PASS: Initial native publication exposed")

        for size in (0, 65536, 16777216):
            payload = (
                bytes(range(256))
                * ((size + 255) // 256)
            )[:size]

            cc(
                "--copy",
                "--mime", "application/octet-stream",
                data=payload,
            )

            event(
                lambda line: line.startswith(
                    b"published "
                )
            )

            started = time.monotonic()

            expect_payload(
                "application/octet-stream",
                payload,
            )

            elapsed = time.monotonic() - started

            assert cc("--paste") == payload

            print(
                f"PASS: Exact outgoing binary "
                f"{size} bytes, {elapsed:.6f}s"
            )

        plain = root / "plain"
        html = root / "html"

        plain.write_bytes(b"Plain representation\n")
        html.write_bytes(b"<b>HTML representation</b>")

        cc(
            "--copy",
            "--representation",
            "text/plain", str(plain),
            "--representation",
            "text/html", str(html),
        )

        event(
            lambda line: line.startswith(
                b"published "
            )
        )

        expect_payload(
            "text/plain",
            plain.read_bytes(),
        )

        expect_payload(
            "text/html",
            html.read_bytes(),
        )

        print("PASS: Exact multi-MIME publication")

        # External replacement is not imported
        # by an outgoing-only adapter.
        external = b"Independent external publication"

        owner = copy(external, "text/plain")

        expect_payload("text/plain", external)

        assert cc("--paste") == plain.read_bytes()
        assert owner.poll() is None

        print("PASS: External replacement not imported")

        replacement = b"Native replacement"

        cc(
            "--copy",
            "--mime", "text/plain",
            data=replacement,
        )

        event(
            lambda line: line.startswith(
                b"published "
            )
        )

        expect_payload("text/plain", replacement)

        print("PASS: Native event reclaims selection")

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

        cc("--clear")

        deadline = time.monotonic() + 5

        while True:
            result = subprocess.run(
                ["wl-paste", "--list-types"],
                env=env,
                capture_output=True,
                timeout=2,
            )

            if result.returncode != 0:
                break

            assert time.monotonic() < deadline
            time.sleep(0.02)

        print("PASS: Native clear propagated")


        private = b"Synthetic private fixture"

        history_before = cc("--pending")

        cc(
            "--copy",
            "--private",
            "--mime", "text/plain",
            data=private,
        )

        event(
            lambda line: line.startswith(
                b"published "
            )
        )

        expect_payload("text/plain", private)

        expect_payload(
            "application/x-kde-passwordManagerHint",
            b"secret",
        )

        expect_payload(
            "application/x-jarri-catcopy-private",
            b"exclude",
        )

        assert cc("--paste") == private

        assert cc("--pending") == history_before

        assert observer.poll() is None

        print("PASS: Private outgoing payload remains usable")
        print("PASS: Both privacy indications delivered exactly")
        print("PASS: Private publication creates no history")

        # Deliberately publish identical ordinary bytes.
        cc(
            "--copy",
            "--mime", "text/plain",
            data=private,
        )

        event(
            lambda line: line.startswith(
                b"published "
            )
        )

        deadline = time.monotonic() + 5

        while True:
            types = command(
                "wl-paste",
                "--list-types",
            ).splitlines()

            if (
                b"text/plain" in types
                and b"application/x-kde-passwordManagerHint"
                    not in types
                and b"application/x-jarri-catcopy-private"
                    not in types
            ):
                break

            assert observer.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        expect_payload("text/plain", private)

        print("PASS: Later ordinary copy carries no stale privacy")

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

print("===== ACTUAL WAYLAND PROVIDER ACCEPTED =====")
