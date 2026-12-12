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
        import json
        import signal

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

        def identity():
            return json.loads(
                cc("--inspect")
            )["id"]

        def publish(payload):
            cc(
                "--copy",
                "--private",
                "--mime", "application/octet-stream",
                data=payload,
            )

            return identity()

        def verify(expected_id, payload):
            assert identity() == expected_id
            assert cc("--paste") == payload

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while not predicate():
                assert time.monotonic() < deadline
                time.sleep(0.02)

        def process_state(process):
            text = (
                Path("/proc")
                / str(process.pid)
                / "status"
            ).read_text()

            return next(
                line.split()[1]
                for line in text.splitlines()
                if line.startswith("State:")
            )

        suspended = {}

        def suspend(process):
            assert process.poll() is None

            process.send_signal(signal.SIGSTOP)

            suspended[process.pid] = process

            eventually(
                lambda: process_state(process)
                in ("T", "t")
            )

        def resume(process):
            if process.pid in suspended:
                if process.poll() is None:
                    process.send_signal(signal.SIGCONT)

                suspended.pop(process.pid, None)

        def graphical(payload):
            process = copy(
                payload,
                "application/octet-stream",
            )

            def available():
                assert process.poll() is None

                try:
                    return paste(
                        "application/octet-stream"
                    ) == payload

                except (
                    subprocess.CalledProcessError,
                    subprocess.TimeoutExpired,
                ):
                    return False

            eventually(available)

            return process

        def staging_inodes():
            directory = (
                Path("/proc")
                / str(observer.pid)
                / "fd"
            )

            store = str(
                Path(env["CATCOPY_STORE"]).resolve()
            )

            matches = []

            for descriptor in directory.iterdir():
                try:
                    target = os.readlink(descriptor)

                except FileNotFoundError:
                    continue

                if (
                    target.startswith(store + "/#")
                    and target.endswith(" (deleted)")
                ):
                    matches.append(target)

            return matches

        def await_staging():
            eventually(
                lambda: bool(staging_inodes())
            )

        def await_no_staging():
            eventually(
                lambda: not staging_inodes()
            )

        def imported(payload):
            line = event(
                lambda line: line.startswith(
                    b"imported "
                ),
                timeout=10,
            )

            expected = line.split()[1].decode()

            verify(expected, payload)

            return expected

        def await_live_offer():
            event(
                lambda line: (
                    line.startswith(b"selection ")
                    and b"initial=false" in line
                    and b"present=true" in line
                )
            )

        baseline = b"Accepted native baseline"

        baseline_id = publish(baseline)

        policy = (
            Path(env["CATCOPY_STORE"])
            / ".observation-policy"
        )

        policy.write_bytes(
            b"CCOR1 67108864 256\n"
        )

        policy.chmod(0o600)

        try:
            print("===== STALLED STARTUP ACQUISITION =====")

            first = graphical(
                b"Suspended graphical startup source"
            )

            suspend(first)

            with diagnostics.open("wb") as output:
                observer = start(
                    [adapter, "--acquire"],
                    stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE,
                    stderr=output,
                    bufsize=0,
                )

            event(lambda line: line == b"ready")

            await_staging()

            verify(baseline_id, baseline)

            print(
                "PASS: Incomplete graphical acquisition "
                "preserves native selection"
            )

            before_cpu, before_switches, _ = sample()

            time.sleep(1)

            after_cpu, after_switches, status = sample()

            assert before_cpu == after_cpu
            assert before_switches == after_switches
            assert status["Threads"].strip() == "1"

            print(
                "PASS: Stalled source produces "
                "no observed CPU ticks or context switches"
            )

            print("===== CONCURRENT NATIVE REPLACEMENT =====")

            replacement = b"Newer native publication"

            replacement_id = publish(replacement)

            event(
                lambda line: line ==
                b"acquisition cancelled: native selection changed"
            )

            await_no_staging()

            verify(
                replacement_id,
                replacement,
            )

            resume(first)

            time.sleep(0.2)

            verify(
                replacement_id,
                replacement,
            )

            print(
                "PASS: Native replacement cancels "
                "stale graphical acquisition"
            )

            print(
                "PASS: Resumed stale source "
                "cannot overwrite newer native publication"
            )

            print("===== GRAPHICAL GENERATION REPLACEMENT =====")

            # Suspend the observer temporarily so we can
            # establish ownership before the new acquisition
            # requests its data.
            suspend(observer)

            second = graphical(
                b"Second suspended graphical source"
            )

            suspend(second)

            resume(observer)

            await_live_offer()

            await_staging()

            verify(
                replacement_id,
                replacement,
            )

            latest = b"Newest graphical generation"

            # Establish the replacement without first
            # introducing an additional paste consumer.
            third = copy(
                latest,
                "application/octet-stream",
            )

            try:
                await_live_offer()

                latest_id = imported(latest)

            except Exception:
                print(
                    "===== OWNERSHIP REPLACEMENT DIAGNOSTICS ====="
                )

                for label, process in (
                    ("First source", first),
                    ("Suspended second source", second),
                    ("Replacement source", third),
                    ("CatCopy acquisition", observer),
                    ("Compositor", compositor),
                ):
                    print(
                        label,
                        "pid=", process.pid,
                        "exit=", process.poll(),
                    )

                    proc = Path("/proc") / str(process.pid)

                    if proc.exists():
                        for name in ("status", "wchan"):
                            try:
                                value = (
                                    proc / name
                                ).read_text()

                                if name == "status":
                                    value = "\\n".join(
                                        line
                                        for line in value.splitlines()
                                        if line.startswith((
                                            "State:",
                                            "Threads:",
                                            "PPid:",
                                            "SigPnd:",
                                            "ShdPnd:",
                                        ))
                                    )

                                print(name, value.strip())

                            except OSError as error:
                                print(name, error)

                print(
                    "Native selection:",
                    identity(),
                )

                print(
                    "Anonymous staging:",
                    staging_inodes(),
                )

                # Preserve the failed assertion.
                # Cleanup resumes all suspended sources.
                raise

            assert paste(
                "application/octet-stream"
            ) == latest

            print(
                "PASS: Independent graphical paste "
                "after replacement acquisition"
            )

            assert latest_id != replacement_id

            await_no_staging()

            resume(second)

            time.sleep(0.2)

            verify(
                latest_id,
                latest,
            )

            assert third.poll() is None

            print(
                "PASS: New graphical generation "
                "supersedes stalled acquisition"
            )

            print(
                "PASS: Superseded staging inode released"
            )

            print("===== ACTUAL INACTIVITY EXPIRY =====")

            suspend(observer)

            fourth = graphical(
                b"Source exceeding inactivity deadline"
            )

            suspend(fourth)

            resume(observer)

            await_staging()

            started = time.monotonic()

            verify(
                latest_id,
                latest,
            )

            event(
                lambda line: line ==
                b"acquisition expired",
                timeout=40,
            )

            elapsed = time.monotonic() - started

            assert 25 <= elapsed <= 40, elapsed

            await_no_staging()

            verify(
                latest_id,
                latest,
            )

            print(
                f"PASS: Actual inactivity expiry "
                f"after {elapsed:.3f}s"
            )

            resume(fourth)

            final = b"Healthy publication after expiry"

            fifth = graphical(final)

            final_id = imported(final)

            assert final_id != latest_id
            assert fifth.poll() is None

            await_no_staging()

            print(
                "PASS: Acquisition remains operational "
                "after timeout"
            )

            assert cc("--pending") == b""

            print(
                "PASS: Interrupted acquisitions "
                "create no historical observations"
            )

            verify(final_id, final)

            print(
                "===== CONTROLLED INTERRUPTION ACCEPTED ====="
            )

        finally:
            # SIGTERM alone cannot reliably release
            # a deliberately suspended fixture process.
            for process in list(suspended.values()):
                resume(process)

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

print("===== ACTUAL WAYLAND INTERRUPTION ACCEPTED =====")
