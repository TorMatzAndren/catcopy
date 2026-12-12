#!/usr/bin/env python3

"""Bidirectional native and X11 clipboard acceptance.

All operations use isolated Xvfb and private native
storage. No actual desktop clipboard is modified.
"""

import json
import os
import selectors
import subprocess
import sys
import tempfile
import time

from pathlib import Path

from controlled_requestor import (
    Requestor,
    bind,
    Display,
    Window,
    Atom,
)

get_owner = bind(
    "XGetSelectionOwner",
    Window,
    Display,
    Atom,
)

native = str(Path(sys.argv[1]).resolve())
adapter = str(Path(sys.argv[2]).resolve())

with tempfile.TemporaryDirectory(
    prefix="catcopy-x11-sync-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    rfd, wfd = os.pipe()

    xvfb = subprocess.Popen(
        [
            "Xvfb",
            "-displayfd", str(wfd),
            "-screen", "0", "800x600x24",
            "-nolisten", "tcp",
        ],
        pass_fds=(wfd,),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )

    os.close(wfd)

    bridge = None
    probe = None
    sources = []

    try:
        with os.fdopen(rfd, "rb") as stream:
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

        env = os.environ.copy()

        env.pop("XAUTHORITY", None)
        env.pop("WAYLAND_DISPLAY", None)

        env.update({
            "DISPLAY": display,
            "CATCOPY_STORE": str(store),
            "PYTHONDONTWRITEBYTECODE": "1",
            "QT_QPA_PLATFORM": "xcb",
        })

        def command(*args, data=b"", success=True):
            result = subprocess.run(
                args,
                input=data,
                capture_output=True,
                env=env,
                timeout=10,
            )

            assert (
                result.returncode == 0
            ) == success, (
                args,
                result.stderr,
            )

            return result.stdout

        probe = Requestor(display)

        def owner():
            return get_owner(
                probe.display,
                probe.clipboard,
            )

        def metadata():
            return json.loads(
                command(native, "--inspect")
            )

        def native_paste(media=None):
            arguments = [native, "--paste"]

            if media is not None:
                arguments += ["--mime", media]

            return command(*arguments)

        def graphical_paste(
            target="UTF8_STRING",
        ):
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", target,
                "-out",
            )

        def eventually(predicate, timeout=5):
            deadline = (
                time.monotonic() + timeout
            )

            while not predicate():
                if bridge is not None:
                    assert bridge.poll() is None

                if time.monotonic() >= deadline:
                    raise AssertionError(
                        "Expected state not reached"
                    )

                time.sleep(0.01)

        pending = bytearray()
        observed = []

        def read_events(timeout):
            with selectors.DefaultSelector() as selector:
                selector.register(
                    bridge.stdout,
                    selectors.EVENT_READ,
                    "stdout",
                )

                selector.register(
                    bridge.stderr,
                    selectors.EVENT_READ,
                    "stderr",
                )

                for key, _ in selector.select(
                    timeout
                ):
                    data = os.read(
                        key.fileobj.fileno(),
                        65536,
                    )

                    assert data, (
                        "Bridge disconnected",
                        bridge.poll(),
                    )

                    if key.data == "stderr":
                        print(
                            "Bridge diagnostic:",
                            data.decode(
                                errors="replace"
                            ).strip(),
                            flush=True,
                        )

                    else:
                        pending.extend(data)

            while b"\n" in pending:
                line, _, remaining = (
                    pending.partition(b"\n")
                )

                pending[:] = remaining

                observed.append(line)

        def wait_event(predicate, timeout=10):
            deadline = (
                time.monotonic() + timeout
            )

            while time.monotonic() < deadline:
                for index, event in enumerate(
                    observed
                ):
                    if predicate(event):
                        del observed[:index + 1]

                        return event

                remaining = (
                    deadline - time.monotonic()
                )

                if remaining > 0:
                    read_events(remaining)

            raise AssertionError((
                "Expected bridge event not received",
                observed[-20:],
            ))

        def collect_events(duration=0.25):
            deadline = (
                time.monotonic() + duration
            )

            while time.monotonic() < deadline:
                read_events(
                    deadline - time.monotonic()
                )

            events = list(observed)

            observed.clear()

            return events

        def start_bridge():
            global bridge

            pending.clear()
            observed.clear()

            bridge = subprocess.Popen(
                [adapter, "--sync"],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                bufsize=0,
            )

            wait_event(
                lambda event: event == b"ready"
            )

        def stop_bridge():
            global bridge

            bridge.terminate()
            bridge.wait(timeout=5)

            bridge.stdout.close()
            bridge.stderr.close()

            bridge = None

        def external_source(
            data,
            target="UTF8_STRING",
        ):
            previous_owner = owner()

            process = subprocess.Popen(
                [
                    "xclip",
                    "-selection", "clipboard",
                    "-target", target,
                    "-in",
                    "-quiet",
                ],
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

            sources.append(process)

            process.stdin.write(data)
            process.stdin.close()

            eventually(
                lambda: (
                    owner() != 0
                    and owner() != previous_owner
                )
            )

            return process, owner()

        def verify_stable(
            expected_metadata,
            expected_owner,
        ):
            events = collect_events()

            assert metadata() == expected_metadata
            assert owner() == expected_owner

            assert not any(
                event.startswith(b"imported ")
                for event in events
            ), events

            assert b"native changed" not in events, events

        def native_copy(
            data,
            bridge_owner,
            media=None,
            target="UTF8_STRING",
        ):
            collect_events(0.05)

            arguments = [native, "--copy"]

            if media is not None:
                arguments += ["--mime", media]

            command(*arguments, data=data)

            expected = metadata()

            wait_event(
                lambda event: (
                    event == b"native changed"
                )
            )

            wait_event(
                lambda event: event.startswith(
                    f"x11 owner={bridge_owner} ".encode()
                )
            )

            assert owner() == bridge_owner

            assert native_paste() == data
            assert graphical_paste(target) == data

            verify_stable(
                expected,
                bridge_owner,
            )

            return expected

        def external_copy(
            data,
            target="UTF8_STRING",
            media=None,
        ):
            collect_events(0.05)

            _, external_owner = external_source(
                data,
                target,
            )

            wait_event(
                lambda event: (
                    event.startswith(b"imported ")
                )
            )

            wait_event(
                lambda event: (
                    event == b"native changed"
                )
            )

            expected = metadata()

            assert native_paste(media) == data
            assert graphical_paste(target) == data

            verify_stable(
                expected,
                external_owner,
            )

            return expected

        echo_fixture = b"native startup fixture"

        command(
            native,
            "--copy",
            data=echo_fixture,
        )

        startup_native = metadata()

        assert owner() == 0

        start_bridge()

        event = wait_event(
            lambda event: (
                event.startswith(b"x11 owner=")
                and not event.startswith(
                    b"x11 owner=0 "
                )
            )
        )

        bridge_owner = int(
            event.split()[1].split(b"=")[1]
        )

        assert owner() == bridge_owner

        assert graphical_paste() == echo_fixture

        verify_stable(
            startup_native,
            bridge_owner,
        )

        print("PASS: Native-only startup exposes existing publication")

        text = (
            "Jarri synchronized clipboard — åäö\n"
        ).encode()

        first_native = native_copy(
            text,
            bridge_owner,
        )

        second_native = native_copy(
            text,
            bridge_owner,
        )

        assert first_native != second_native

        print("PASS: Native publication does not echo back")
        print("PASS: Repeated native copies remain distinct")

        first_external = external_copy(text)

        second_external = external_copy(text)

        assert first_external != second_external

        print("PASS: External acquisition does not reclaim graphical ownership")
        print("PASS: Repeated external copies remain distinct")

        for number in range(10):
            outgoing = (
                f"Native alternation {number}"
            ).encode()

            incoming = (
                f"Graphical alternation {number}"
            ).encode()

            native_copy(
                outgoing,
                bridge_owner,
            )

            external_copy(incoming)

        print("PASS: Ten alternating bidirectional publication pairs")

        uri = (
            b"file:///tmp/synchronized%20archive.tar.gz\r\n"
        )

        native_copy(
            uri,
            bridge_owner,
            media="text/uri-list",
            target="text/uri-list",
        )

        external_copy(
            uri,
            target="text/uri-list",
            media="text/uri-list",
        )

        print("PASS: Bidirectional file-reference representation")

        binary = bytes(range(256)) * 65536

        native_copy(
            binary,
            bridge_owner,
            media="application/octet-stream",
            target="application/octet-stream",
        )

        external_copy(
            binary,
            target="application/octet-stream",
            media="application/octet-stream",
        )

        print("PASS: Bidirectional exact 16 MiB incremental transfer")

        native_copy(
            b"provider-owned clear fixture",
            bridge_owner,
        )

        collect_events(0.05)

        command(native, "--clear")

        wait_event(
            lambda event: (
                event == b"native cleared"
            )
        )

        wait_event(
            lambda event: (
                event.startswith(b"x11 owner=0 ")
            )
        )

        assert owner() == 0

        command(
            native,
            "--paste",
            success=False,
        )

        assert not list(store.iterdir())

        print("PASS: Native clear releases bridge-owned graphical clipboard")

        external_copy(
            b"externally owned clear fixture"
        )

        assert owner() != bridge_owner
        assert owner() != 0

        command(native, "--clear")

        wait_event(
            lambda event:
                event == b"native cleared"
        )

        wait_event(
            lambda event:
                event.startswith(b"x11 owner=0 ")
        )

        assert owner() == 0

        command(
            native,
            "--paste",
            success=False,
        )

        command(
            "xclip",
            "-selection", "clipboard",
            "-out",
            success=False,
        )

        events = collect_events()

        assert not any(
            event.startswith(b"imported ")
            for event in events
        )

        assert not list(store.iterdir())

        print("PASS: Native clear releases externally owned graphical clipboard")
        print("PASS: Explicit clear does not reimport previous content")

        # Measure actual unified adapter with a
        # retained native publication.
        native_copy(
            b"unified idle fixture",
            bridge_owner,
        )

        proc = Path("/proc") / str(bridge.pid)

        def sample():
            fields = (
                proc / "stat"
            ).read_text().rsplit(")", 1)[1].split()

            cpu = (
                int(fields[11])
                + int(fields[12])
            )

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

        time.sleep(3)

        after_cpu, after_switches, status = sample()

        assert before_cpu == after_cpu
        assert before_switches == after_switches
        assert status["Threads"] == "1"

        print(
            "Unified idle CPU ticks:",
            after_cpu - before_cpu,
        )

        print(
            "Unified idle context switches:",
            after_switches - before_switches,
        )

        print("Unified threads:", status["Threads"])
        print("Unified RSS:", status["VmRSS"])

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():
            if line.startswith(
                ("Pss:", "Private_Dirty:")
            ):
                print("Unified", line)

        print("PASS: Unified provider idle efficiency")

        stop_bridge()

        eventually(lambda: owner() == 0)

        existing_graphical = (
            b"existing graphical startup publication"
        )

        _, existing_owner = external_source(
            existing_graphical
        )

        command(
            native,
            "--copy",
            data=b"preexisting native publication",
        )

        start_bridge()

        wait_event(
            lambda event: (
                event.startswith(b"imported ")
            )
        )

        wait_event(
            lambda event: (
                event == b"native changed"
            )
        )

        assert native_paste() == existing_graphical

        verify_stable(
            metadata(),
            existing_owner,
        )

        print("PASS: Graphical startup publication takes precedence")

        # Restart while the graphical application
        # still retains its clipboard ownership.
        stop_bridge()

        assert owner() == existing_owner

        print("PASS: Adapter termination preserves external ownership")

    finally:
        if bridge is not None:
            bridge.terminate()

            try:
                bridge.wait(timeout=3)
            except subprocess.TimeoutExpired:
                bridge.kill()
                bridge.wait(timeout=3)

        if probe is not None:
            probe.close()

        for process in [*sources, xvfb]:
            if process.poll() is None:
                process.terminate()

                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=3)

print("===== UNIFIED SYNCHRONIZATION ACCEPTANCE PASSED =====")
