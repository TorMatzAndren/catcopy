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
        import hashlib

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

        def pending_entries():
            return set(
                cc("--pending").splitlines()
            )

        def verify_retained(expected_id, before):
            after = pending_entries()

            assert before <= after

            added = after - before

            assert len(added) == 1, added

            assert expected_id.encode() in next(iter(added))

        def identity():
            return json.loads(
                cc("--inspect")
            )["id"]

        def verify(expected_id, payload):
            assert identity() == expected_id
            assert cc("--paste") == payload

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while not predicate():
                assert observer.poll() is None
                assert time.monotonic() < deadline
                time.sleep(0.02)

        def publish(payload):
            cc(
                "--copy",
                "--mime", "application/octet-stream",
                data=payload,
            )

            return identity()

        def expect_publication(expected_id):
            expected = (
                f"published {expected_id}".encode()
            )

            event(
                lambda line: line == expected,
                timeout=10,
            )

        def expect_import(payload):
            line = event(
                lambda line: line.startswith(
                    b"imported "
                ),
                timeout=10,
            )

            result = line.split()[1].decode()

            verify(result, payload)

            return result

        def expect_echo_suppression():
            event(
                lambda line: line ==
                b"graphical echo suppressed",
                timeout=10,
            )

        def graphical_exact(payload):
            def available():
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

        def settled(expected_id, payload):
            time.sleep(0.2)

            verify(expected_id, payload)

            assert observer.poll() is None

        print("===== STARTUP WITH NATIVE CONTENT =====")

        initial = b"Initial native synchronization"

        initial_id = publish(initial)

        policy = (
            Path(env["CATCOPY_STORE"])
            / ".observation-policy"
        )

        policy.write_bytes(
            b"CCOR1 67108864 256\n"
        )

        policy.chmod(0o600)

        with diagnostics.open("wb") as output:
            observer = start(
                [adapter, "--sync"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=output,
                bufsize=0,
            )

        expect_publication(initial_id)

        event(lambda line: line == b"ready")

        expect_echo_suppression()

        graphical_exact(initial)

        settled(initial_id, initial)

        assert cc("--pending") == b""

        print("PASS: Initial native publication synchronized")
        print("PASS: Initial graphical echo suppressed")

        print("===== EXTERNAL REPLACEMENT =====")

        history_before = pending_entries()

        external = b"External graphical replacement"

        owner = copy(
            external,
            "application/octet-stream",
        )

        external_id = expect_import(external)

        assert external_id != initial_id

        settled(external_id, external)

        assert owner.poll() is None

        graphical_exact(external)

        verify_retained(
            external_id,
            history_before,
        )

        print("PASS: Ordinary external publication retained")
        print("PASS: External acquisition synchronized")
        print("PASS: Native notification does not reclaim ownership")

        print("===== IDENTICAL EXTERNAL COPIES =====")

        history_before = pending_entries()

        repeated = copy(
            external,
            "application/octet-stream",
        )

        repeated_id = expect_import(external)

        assert repeated_id != external_id

        settled(repeated_id, external)

        assert repeated.poll() is None

        verify_retained(
            repeated_id,
            history_before,
        )

        print("PASS: Identical external bytes retain distinct identities")

        print("===== ALTERNATING PUBLICATIONS =====")

        for index in range(8):
            # Repeat identical bytes deliberately
            # across both synchronization directions.
            payload = (
                b"Same bytes in both directions"
            )

            history_before_native = pending_entries()

            native_id = publish(payload)

            expect_publication(native_id)
            expect_echo_suppression()

            graphical_exact(payload)

            settled(native_id, payload)

            verify_retained(
                native_id,
                history_before_native,
            )

            pending_before = pending_entries()

            owner = copy(
                payload,
                "application/octet-stream",
            )

            graphical_id = expect_import(payload)

            assert graphical_id != native_id

            settled(graphical_id, payload)

            assert owner.poll() is None

            verify_retained(
                graphical_id,
                pending_before,
            )

            print(
                f"PASS: Alternation {index + 1}, "
                "no identity or history echo"
            )

        print("===== LARGE BIDIRECTIONAL REPRESENTATIONS =====")

        payload = bytes(range(256)) * 65536

        native_id = publish(payload)

        expect_publication(native_id)
        expect_echo_suppression()

        started = time.monotonic()

        graphical_exact(payload)

        elapsed = time.monotonic() - started

        settled(native_id, payload)

        print(
            "Outgoing synchronization:",
            len(payload),
            "bytes",
            f"{elapsed:.6f}s",
        )

        pending_before = pending_entries()

        started = time.monotonic()

        owner = copy(
            payload,
            "application/octet-stream",
        )

        graphical_id = expect_import(payload)

        elapsed = time.monotonic() - started

        assert graphical_id != native_id

        settled(graphical_id, payload)

        assert owner.poll() is None

        verify_retained(
            graphical_id,
            pending_before,
        )

        print(
            "Incoming synchronization:",
            len(payload),
            "bytes",
            f"{elapsed:.6f}s",
        )

        print(
            "PASS: Exact bidirectional SHA-256:",
            hashlib.sha256(payload).hexdigest(),
        )

        print("===== PRIVACY METADATA IS NOT PAYLOAD =====")

        history_before = pending_entries()

        marker = copy(
            b"secret",
            "application/x-kde-passwordManagerHint",
        )

        event(
            lambda line: line.startswith(b"selection ")
                and b"present=true" in line
        )

        event(
            lambda line: line.startswith(b"mime ")
                and b"passwordManagerHint" in line
        )

        settled(graphical_id, payload)

        assert marker.poll() is None

        assert pending_entries() == history_before

        print("PASS: Privacy metadata alone creates no publication")

        print("===== INDEPENDENT PRIMARY SELECTION =====")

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

        settled(graphical_id, payload)

        print("PASS: Primary selection remains independent")

        print("===== GRAPHICAL CLEAR =====")

        command("wl-copy", "--clear")

        event(
            lambda line: (
                line.startswith(b"selection ")
                and b"present=false" in line
            )
        )

        settled(graphical_id, payload)

        print("PASS: Graphical clear preserves native content")

        print("===== NATIVE CLEAR =====")

        final = b"Native publication before clear"

        final_id = publish(final)

        expect_publication(final_id)
        expect_echo_suppression()

        graphical_exact(final)

        cc("--clear")

        event(
            lambda line: (
                line.startswith(b"selection ")
                and b"present=false" in line
            )
        )

        time.sleep(0.2)

        result = subprocess.run(
            [native, "--inspect"],
            env=env,
            capture_output=True,
            timeout=5,
        )

        assert result.returncode != 0

        result = subprocess.run(
            ["wl-paste", "--list-types"],
            env=env,
            capture_output=True,
            timeout=5,
        )

        assert result.returncode != 0

        print("PASS: Native clear propagates without reimport")

        print("===== UNIFIED IDLE MEASUREMENT =====")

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

        print("PASS: Unified synchronization remains event-driven")

        print("===== STARTUP WITH EXISTING GRAPHICAL OFFER =====")

        terminate(observer)

        pending.clear()

        baseline = b"Native content before restart"

        baseline_id = publish(baseline)

        existing = b"Existing external graphical offer"

        owner = copy(
            existing,
            "application/octet-stream",
        )

        deadline = time.monotonic() + 5

        while True:
            try:
                if paste(
                    "application/octet-stream"
                ) == existing:
                    break

            except subprocess.CalledProcessError:
                pass

            assert owner.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        history_before_startup = pending_entries()

        with diagnostics.open("ab") as output:
            observer = start(
                [adapter, "--sync"],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=output,
                bufsize=0,
            )

        event(lambda line: line == b"ready")

        startup_id = expect_import(existing)

        assert startup_id != baseline_id

        settled(startup_id, existing)

        assert pending_entries() == history_before_startup

        print("PASS: Startup acquisition excluded from history")

        assert owner.poll() is None

        print("PASS: Existing graphical offer preserved on restart")


        print("===== PRIVATE BIDIRECTIONAL PUBLICATION =====")

        private = b"Synthetic private fixture"

        pending_before = pending_entries()

        cc(
            "--copy",
            "--private",
            "--mime", "application/octet-stream",
            data=private,
        )

        private_id = identity()

        expect_publication(private_id)
        expect_echo_suppression()

        graphical_exact(private)

        assert paste(
            "application/x-kde-passwordManagerHint"
        ) == b"secret"

        assert paste(
            "application/x-jarri-catcopy-private"
        ) == b"exclude"

        settled(private_id, private)

        assert pending_entries() == pending_before

        print("PASS: Private native publication synchronized")
        print("PASS: Private synchronization creates no historical echo")

        # Same bytes, new ordinary publication.
        ordinary_id = publish(private)

        assert ordinary_id != private_id

        expect_publication(ordinary_id)
        expect_echo_suppression()

        graphical_exact(private)

        settled(ordinary_id, private)

        verify_retained(
            ordinary_id,
            pending_before,
        )

        types = command(
            "wl-paste",
            "--list-types",
        ).splitlines()

        assert (
            b"application/x-kde-passwordManagerHint"
            not in types
        )

        assert (
            b"application/x-jarri-catcopy-private"
            not in types
        )

        print("PASS: Identical ordinary copy remains history-eligible")
        print("PASS: Private state does not contaminate replacement")

        print("===== MIXED EXTERNAL PRIVATE OFFER =====")

        # A separate isolated native store and provider
        # act as an independent graphical source.
        external_store = root / "external-private-store"
        external_store.mkdir(mode=0o700)

        external_env = dict(env)
        external_env["CATCOPY_STORE"] = str(external_store)

        external_payload = b"Independent mixed private offer"

        subprocess.run(
            [
                native,
                "--copy",
                "--private",
                "--mime", "application/octet-stream",
            ],
            input=external_payload,
            env=external_env,
            capture_output=True,
            check=True,
            timeout=5,
        )

        history_before = pending_entries()

        with (root / "external-provider.log").open("wb") as output:
            external_provider = subprocess.Popen(
                [adapter, "--provide"],
                env=external_env,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=output,
                start_new_session=True,
            )

            processes.append(external_provider)

        imported_id = expect_import(external_payload)

        assert imported_id != ordinary_id

        settled(imported_id, external_payload)

        assert external_provider.poll() is None

        assert pending_entries() == history_before

        metadata = json.loads(
            cc("--inspect")
        )

        representations = metadata["representations"]

        print(
            "Mixed external representation metadata:",
            json.dumps(representations, sort_keys=True),
        )

        assert len(representations) == 1, representations

        assert [
            item['mime_type']
            for item in representations
        ] == ["application/octet-stream"], representations

        assert paste(
            "application/x-kde-passwordManagerHint"
        ) == b"secret"

        print("PASS: Mixed external private offer acquired")
        print("PASS: Privacy metadata excluded from native bundle")
        print("PASS: External private acquisition creates no history")

        # A genuine ordinary graphical copy of those
        # same bytes must remain historically eligible.
        owner = copy(
            external_payload,
            "application/octet-stream",
        )

        ordinary_external_id = expect_import(
            external_payload
        )

        assert ordinary_external_id != imported_id

        settled(
            ordinary_external_id,
            external_payload,
        )

        verify_retained(
            ordinary_external_id,
            history_before,
        )

        assert owner.poll() is None

        print("PASS: Later identical external copy retained normally")


        print("===== RAPID NATIVE BUNDLE REPLACEMENT =====")

        history_before = pending_entries()

        text_file = root / "replacement-text"
        html_file = root / "replacement-html"
        binary_file = root / "replacement-binary"

        for index in range(32):
            text_file.write_bytes(
                f"replacement-{index}".encode()
            )

            html_file.write_bytes(
                f"<p>replacement-{index}</p>".encode()
            )

            binary_file.write_bytes(
                bytes([index]) * 4096
            )

            cc(
                "--copy",
                "--private",
                "--representation",
                "text/plain", str(text_file),
                "--representation",
                "text/html", str(html_file),
                "--representation",
                "application/octet-stream", str(binary_file),
            )

            assert observer.poll() is None

        # A distinct final stable publication.
        text = b"Final stable text representation"
        html = b"<p>Final stable HTML representation</p>"
        binary = bytes(range(256)) * 256

        text_file.write_bytes(text)
        html_file.write_bytes(html)
        binary_file.write_bytes(binary)

        cc(
            "--copy",
            "--private",
            "--representation",
            "text/plain", str(text_file),
            "--representation",
            "text/html", str(html_file),
            "--representation",
            "application/octet-stream", str(binary_file),
        )

        stable_id = identity()

        expect_publication(stable_id)
        expect_echo_suppression()

        assert paste("text/plain") == text
        assert paste("text/html") == html
        assert paste("application/octet-stream") == binary

        assert paste(
            "application/x-kde-passwordManagerHint"
        ) == b"secret"

        assert paste(
            "application/x-jarri-catcopy-private"
        ) == b"exclude"

        assert cc(
            "--paste", "--mime", "text/plain"
        ) == text

        assert cc(
            "--paste", "--mime", "text/html"
        ) == html

        assert cc(
            "--paste", "--mime", "application/octet-stream"
        ) == binary

        time.sleep(0.2)

        assert identity() == stable_id

        assert pending_entries() == history_before

        assert observer.poll() is None

        print("PASS: 32 rapid bundle replacements survived")
        print("PASS: Final stable bundle exposed exactly")
        print("PASS: Retained bundle privacy preserved")
        print("PASS: Rapid private replacements create no history")


        print("===== CONCURRENT TRANSFER ISOLATION =====")

        import array
        import fcntl
        import termios

        def descriptor_count():
            return len(
                list(
                    (
                        Path("/proc")
                        / str(observer.pid)
                        / "fd"
                    ).iterdir()
                )
            )

        def available_bytes(process):
            count = array.array("i", [0])

            fcntl.ioctl(
                process.stdout.fileno(),
                termios.FIONREAD,
                count,
                True,
            )

            return count[0]

        history_before = pending_entries()

        # Larger than ordinary kernel pipe capacities.
        # The recipient cannot complete without the
        # acceptance process consuming its stdout.
        original = bytes(range(256)) * 65536

        cc(
            "--copy",
            "--private",
            "--mime", "application/octet-stream",
            data=original,
        )

        original_id = identity()

        expect_publication(original_id)
        expect_echo_suppression()

        graphical_exact(original)

        settled(original_id, original)

        baseline_fds = descriptor_count()

        print(
            "Baseline adapter descriptors:",
            baseline_fds,
        )

        recipient = start(
            [
                "wl-paste",
                "--no-newline",
                "--type", "application/octet-stream",
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

        deadline = time.monotonic() + 5

        while available_bytes(recipient) == 0:
            assert recipient.poll() is None
            assert observer.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        # No reads from the recipient until after
        # the independent transfer and acquisition.
        time.sleep(0.2)

        assert recipient.poll() is None

        buffered = available_bytes(recipient)

        capacity = fcntl.fcntl(
            recipient.stdout.fileno(),
            fcntl.F_GETPIPE_SZ,
        )

        assert 0 < buffered <= capacity

        print(
            "Stalled recipient stdout:",
            buffered,
            "/",
            capacity,
            "bytes",
        )

        active_fds = descriptor_count()

        print(
            "Adapter descriptors during transfer:",
            active_fds,
        )

        assert active_fds > baseline_fds, (
            "Outgoing transfer not observed in adapter",
            baseline_fds,
            active_fds,
        )

        print("PASS: Actual outgoing recipient stalled")

        print("===== INDEPENDENT CONCURRENT PASTE =====")

        started = time.monotonic()

        graphical_exact(original)

        elapsed = time.monotonic() - started

        assert recipient.poll() is None

        assert observer.poll() is None

        print(
            "Independent 16 MiB paste:",
            f"{elapsed:.6f}s",
        )

        print("PASS: Stalled recipient does not block independent paste")

        print("===== INCOMING ACQUISITION DURING OUTGOING STALL =====")

        incoming = (
            b"Independent incoming graphical publication"
        )

        owner = copy(
            incoming,
            "application/octet-stream",
        )

        incoming_id = expect_import(incoming)

        assert incoming_id != original_id

        settled(incoming_id, incoming)

        assert owner.poll() is None

        assert observer.poll() is None

        assert recipient.poll() is None

        verify_retained(
            incoming_id,
            history_before,
        )

        graphical_exact(incoming)

        print("PASS: Incoming publication acquired during outgoing stall")
        print("PASS: Incoming publication retained exactly once")

        print("===== RESUME ORIGINAL OUTGOING TRANSFER =====")

        started = time.monotonic()

        output, error = recipient.communicate(
            timeout=10,
        )

        elapsed = time.monotonic() - started

        assert recipient.returncode == 0, error

        assert output == original, (
            "Retained outgoing publication changed",
            len(output),
            len(original),
        )

        print(
            "Resumed outgoing transfer:",
            len(output),
            "bytes",
            f"{elapsed:.6f}s",
        )

        print(
            "Original retained SHA-256:",
            hashlib.sha256(output).hexdigest(),
        )

        settled(incoming_id, incoming)

        assert pending_entries() == (
            history_before
            | {
                entry
                for entry in pending_entries()
                if incoming_id.encode() in entry
            }
        )

        print("PASS: Active outgoing transfer retains original bytes")
        print("PASS: Resumed transfer cannot overwrite newer selection")

        print("===== RECIPIENT DISCONNECTION =====")

        cc(
            "--copy",
            "--private",
            "--mime", "application/octet-stream",
            data=original,
        )

        disconnect_id = identity()

        expect_publication(disconnect_id)
        expect_echo_suppression()

        graphical_exact(original)

        settled(disconnect_id, original)

        before_disconnect = descriptor_count()

        abandoned = start(
            [
                "wl-paste",
                "--no-newline",
                "--type", "application/octet-stream",
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

        deadline = time.monotonic() + 5

        while available_bytes(abandoned) == 0:
            assert abandoned.poll() is None
            assert time.monotonic() < deadline

            time.sleep(0.02)

        time.sleep(0.2)

        assert abandoned.poll() is None

        assert descriptor_count() > before_disconnect

        terminate(abandoned)

        abandoned.stdout.close()
        abandoned.stderr.close()

        deadline = time.monotonic() + 5

        while descriptor_count() > before_disconnect:
            assert observer.poll() is None
            assert time.monotonic() < deadline, (
                descriptor_count(),
                before_disconnect,
            )

            time.sleep(0.02)

        graphical_exact(original)

        settled(disconnect_id, original)

        print("PASS: Recipient disconnection releases transfer descriptors")
        print("PASS: Provider remains operational after recipient failure")

        print("===== FINAL STABLE PUBLICATION =====")

        final_payload = b"Final concurrent qualification fixture"

        final_id = publish(final_payload)

        expect_publication(final_id)
        expect_echo_suppression()

        graphical_exact(final_payload)

        settled(final_id, final_payload)

        assert observer.poll() is None

        history_after = pending_entries()

        assert history_before <= history_after

        added = history_after - history_before

        assert len(added) == 2, added

        assert any(
            incoming_id.encode() in entry
            for entry in added
        )

        assert any(
            final_id.encode() in entry
            for entry in added
        )

        assert all(
            original_id.encode() not in entry
            and disconnect_id.encode() not in entry
            for entry in history_after
        )

        assert descriptor_count() <= baseline_fds

        print(
            "Final adapter descriptors:",
            descriptor_count(),
        )

        print("PASS: Concurrent transfers create no duplicate or private history")
        print("PASS: No observed descriptor accumulation")

        print("===== FINAL EVENT-DRIVEN IDLE =====")

        time.sleep(0.2)

        before_cpu, before_switches, _ = sample()

        time.sleep(2)

        after_cpu, after_switches, status = sample()

        assert before_cpu == after_cpu

        assert before_switches == after_switches

        assert status["Threads"].strip() == "1"

        print("Final idle CPU ticks: 0")
        print("Final idle context switches: 0")
        print("Final threads:", status["Threads"].strip())
        print("Final RSS:", status["VmRSS"].strip())

        for line in (
            Path("/proc")
            / str(observer.pid)
            / "smaps_rollup"
        ).read_text().splitlines():

            if line.startswith((
                "Pss:",
                "Private_Dirty:",
            )):
                print(line)

        print("PASS: Concurrent interruption recovery returns to idle")

        print("===== BIDIRECTIONAL SYNCHRONIZATION ACCEPTED =====")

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

print("===== ACTUAL WAYLAND SYNCHRONIZATION ACCEPTED =====")
