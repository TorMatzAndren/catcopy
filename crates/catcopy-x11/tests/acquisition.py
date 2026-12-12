#!/usr/bin/env python3

"""Isolated external X11 to native CatCopy acceptance."""

import json
import os
import selectors
import subprocess
import sys
import tempfile
import time

from pathlib import Path

from controlled_requestor import (
    bind,
    Display,
    Window,
    Atom,
    Requestor,
)

get_owner = bind(
    "XGetSelectionOwner",
    Window,
    Display,
    Atom,
)

native = str(Path(sys.argv[1]).resolve())
adapter = str(Path(sys.argv[2]).resolve())

source_helper = str(
    Path(__file__).with_name(
        "graphical_source.py"
    ).resolve()
)

with tempfile.TemporaryDirectory(
    prefix="catcopy-x11-acquisition-",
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

    acquisition = None
    sources = []
    probe = None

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
            "QT_QPA_PLATFORM": "xcb",
            "PYTHONDONTWRITEBYTECODE": "1",
        })

        def command(*args, data=b"", success=True):
            result = subprocess.run(
                args,
                env=env,
                input=data,
                capture_output=True,
                timeout=10,
            )

            assert (
                result.returncode == 0
            ) == success, (
                args,
                result.stderr,
            )

            return result.stdout

        def native_paste(media=None):
            arguments = [native, "--paste"]

            if media is not None:
                arguments += ["--mime", media]

            return command(*arguments)

        def metadata():
            return json.loads(
                command(native, "--inspect")
            )

        def graphical_paste(target):
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", target,
                "-out",
            )

        def owner():
            return get_owner(
                probe.display,
                probe.clipboard,
            )

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while not predicate():
                assert acquisition.poll() is None

                if time.monotonic() >= deadline:
                    raise AssertionError(
                        "Expected state not reached"
                    )

                time.sleep(0.01)

        acquisition = subprocess.Popen(
            [adapter, "--acquire"],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )

        pending = bytearray()

        def wait_event(predicate, timeout=10):
            deadline = time.monotonic() + timeout

            with selectors.DefaultSelector() as selector:
                selector.register(
                    acquisition.stdout,
                    selectors.EVENT_READ,
                    "stdout",
                )

                selector.register(
                    acquisition.stderr,
                    selectors.EVENT_READ,
                    "stderr",
                )

                while time.monotonic() < deadline:
                    while b"\n" in pending:
                        line, _, remaining = (
                            pending.partition(b"\n")
                        )

                        pending[:] = remaining

                        if predicate(line):
                            return line

                    remaining = (
                        deadline - time.monotonic()
                    )

                    if remaining <= 0:
                        break

                    for key, _ in selector.select(
                        remaining
                    ):
                        data = os.read(
                            key.fileobj.fileno(),
                            65536,
                        )

                        assert data, (
                            "Acquisition disconnected",
                            acquisition.poll(),
                        )

                        if key.data == "stderr":
                            print(
                                "Adapter diagnostic:",
                                data.decode(
                                    errors="replace"
                                ).strip(),
                                flush=True,
                            )
                        else:
                            pending.extend(data)

            raise AssertionError(
                "Expected acquisition event not received"
            )

        def wait_import():
            line = wait_event(
                lambda line: line.startswith(
                    b"imported "
                )
            )

            wait_event(
                lambda line: line == b"native changed"
            )

            return line.split()[1].decode()

        def external_copy(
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

            external_owner = owner()

            identity = wait_import()

            assert owner() == external_owner

            return identity

        wait_event(lambda line: line == b"ready")

        probe = Requestor(display)

        print("PASS: Incoming adapter ready")

        text = (
            "External graphical text — åäö\n"
        ).encode()

        first = external_copy(text)

        assert native_paste() == text

        assert native_paste(
            "text/plain;charset=utf-8"
        ) == text

        assert graphical_paste(
            "UTF8_STRING"
        ) == text

        print("PASS: Exact graphical UTF-8 acquisition")
        print("PASS: Conventional ownership preserved")

        second = external_copy(text)

        assert first != second

        assert native_paste() == text

        print("PASS: Identical intentional copies retain distinct identities")

        uri = (
            b"file:///tmp/external%20archive.tar.gz\r\n"
        )

        external_copy(
            uri,
            "text/uri-list",
        )

        assert native_paste(
            "text/uri-list"
        ) == uri

        print("PASS: Exact external file-reference acquisition")

        binary = bytes(range(256)) * 64

        external_copy(
            binary,
            "application/octet-stream",
        )

        assert native_paste(
            "application/octet-stream"
        ) == binary

        print("PASS: Exact direct binary acquisition")

        large = (
            b"External incremental text\n"
            * 700000
        )[:16 * 1024 * 1024]

        assert len(large) == 16 * 1024 * 1024

        started = time.monotonic()

        external_copy(large)

        elapsed = time.monotonic() - started

        assert native_paste(
            "text/plain;charset=utf-8"
        ) == large

        print(
            "Incoming text publication:",
            f"{elapsed:.3f} s",
        )

        print(
            "Effective throughput:",
            f"{16 / elapsed:.2f} MiB/s",
        )

        print("PASS: Exact 16 MiB incoming incremental text")

        large_binary = bytes(range(256)) * 65536

        external_copy(
            large_binary,
            "application/octet-stream",
        )

        assert native_paste(
            "application/octet-stream"
        ) == large_binary

        print("PASS: Exact 16 MiB incoming incremental binary")

        print("===== CONTROLLED ACQUISITION RACES =====")

        proc = Path("/proc") / str(acquisition.pid)

        controlled_helper = str(
            Path(__file__).with_name(
                "controlled_source.py"
            ).resolve()
        )

        def preparation_files():
            files = []

            for descriptor in (
                proc / "fd"
            ).iterdir():
                try:
                    destination = os.readlink(
                        descriptor
                    )

                    if (
                        str(store) in destination
                        and "(deleted)" in destination
                    ):
                        files.append(destination)

                except FileNotFoundError:
                    pass

            return files

        def source_line(process, expected):
            deadline = time.monotonic() + 10

            with selectors.DefaultSelector() as selector:
                selector.register(
                    process.stdout,
                    selectors.EVENT_READ,
                )

                data = bytearray()

                while time.monotonic() < deadline:
                    remaining = (
                        deadline - time.monotonic()
                    )

                    assert selector.select(remaining), (
                        "Controlled source timed out",
                        expected,
                    )

                    byte = os.read(
                        process.stdout.fileno(),
                        1,
                    )

                    assert byte, (
                        "Controlled source disconnected",
                        process.poll(),
                    )

                    if byte == b"\n":
                        assert bytes(data) == expected, (
                            bytes(data),
                            expected,
                        )

                        return

                    data.extend(byte)

            raise AssertionError(
                "Controlled source timed out"
            )

        def controlled_copy():
            previous_owner = owner()
            previous_native = metadata()

            process = subprocess.Popen(
                [
                    sys.executable,
                    controlled_helper,
                    display,
                ],
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=None,
                bufsize=0,
            )

            sources.append(process)

            source_line(process, b"ready")
            source_line(process, b"paused")

            assert owner() != previous_owner
            assert owner() != 0

            assert metadata() == previous_native

            eventually(
                lambda: len(preparation_files()) == 1
            )

            return process

        def instruct(process, action):
            process.stdin.write(
                action + b"\n"
            )

            process.stdin.flush()

            source_line(
                process,
                b"terminated",
            )

        def release_source(process):
            process.terminate()
            process.wait(timeout=5)

        standard = controlled_copy()

        instruct(standard, b"finish")

        wait_import()

        assert native_paste(
            "application/octet-stream"
        ) == bytes(range(256)) * 512

        eventually(
            lambda: not preparation_files()
        )

        print("PASS: Standard nonempty INCR size announcement")

        # Native publication during an active
        # external acquisition must prevail.
        competing = controlled_copy()

        competing_owner = owner()

        command(
            native,
            "--copy",
            data=b"newer native publication",
        )

        wait_event(
            lambda line: line == b"native changed"
        )

        eventually(
            lambda: not preparation_files()
        )

        assert native_paste() == (
            b"newer native publication"
        )

        assert owner() == competing_owner

        winning_native = metadata()

        print("PASS: Native mutation cancels incomplete external acquisition")
        print("PASS: Cancellation releases anonymous preparation")

        # Supersede an active external acquisition
        # with another real graphical publication.
        superseded = controlled_copy()

        latest = b"new graphical publication"

        external_copy(latest)

        assert native_paste() == latest
        assert metadata() != winning_native

        eventually(
            lambda: not preparation_files()
        )

        assert superseded.poll() is None

        print("PASS: New graphical owner supersedes incomplete acquisition")

        # The old source remained alive, but its
        # preparation was discarded nonetheless.
        release_source(competing)
        release_source(superseded)
        release_source(standard)

        # Destroy the current graphical owner during
        # an incomplete incremental transfer.
        interrupted = controlled_copy()

        previous = metadata()

        release_source(interrupted)

        wait_event(
            lambda line: line.startswith(
                b"x11 owner=0 "
            )
        )

        eventually(
            lambda: not preparation_files()
        )

        assert metadata() == previous
        assert native_paste() == latest

        print("PASS: Owner termination preserves previous native publication")

        # Announce 128 KiB, send only 64 KiB,
        # then deliberately terminate the protocol.
        truncated = controlled_copy()

        previous = metadata()

        instruct(truncated, b"short")

        eventually(
            lambda: not preparation_files()
        )

        assert metadata() == previous
        assert native_paste() == latest

        assert acquisition.poll() is None

        print("PASS: Premature INCR termination below lower bound rejected")
        print("PASS: Incomplete payload never becomes visible natively")

        release_source(truncated)

        wait_event(
            lambda line: line.startswith(
                b"x11 owner=0 "
            )
        )

        print("PASS: Controlled incoming acquisition races qualified")

        plain_file = root / "plain.txt"
        html_file = root / "rich.html"
        binary_file = root / "data.bin"

        html = b"<p>External rich clipboard</p>"

        plain_file.write_bytes(text)
        html_file.write_bytes(html)
        binary_file.write_bytes(binary)

        previous_owner = owner()

        qt_source = subprocess.Popen(
            [
                sys.executable,
                source_helper,
                f"text/plain={plain_file}",
                f"text/html={html_file}",
                (
                    "application/octet-stream="
                    f"{binary_file}"
                ),
            ],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

        sources.append(qt_source)

        eventually(
            lambda: (
                owner() != 0
                and owner() != previous_owner
            )
        )

        qt_owner = owner()

        wait_import()

        assert owner() == qt_owner

        assert native_paste(
            "text/html"
        ) == html

        assert native_paste(
            "application/octet-stream"
        ) == binary

        representations = metadata()[
            "representations"
        ]

        print(
            "Imported MIME metadata:",
            json.dumps(
                representations,
                ensure_ascii=True,
            ),
        )

        assert native_paste() == text

        print("PASS: Qt multi-representation clipboard acquired")
        print("PASS: Complete representations committed together")

        previous = metadata()

        # Native content must not change X11 ownership
        # while running in isolated acquisition mode.
        command(
            native,
            "--copy",
            data=b"independent native publication",
        )

        wait_event(
            lambda line: line == b"native changed"
        )

        assert native_paste() == (
            b"independent native publication"
        )

        assert owner() == qt_owner

        assert metadata() != previous

        print("PASS: Independent acquisition mode never reclaims X11 ownership")

        proc = Path("/proc") / str(acquisition.pid)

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

        time.sleep(0.1)

        before_cpu, before_switches, _ = sample()

        time.sleep(2)

        after_cpu, after_switches, status = sample()

        print(
            "Acquisition idle CPU ticks:",
            after_cpu - before_cpu,
        )

        print(
            "Acquisition idle context switches:",
            after_switches - before_switches,
        )

        print("Acquisition RSS:", status["VmRSS"])
        print("Acquisition threads:", status["Threads"])

        assert before_cpu == after_cpu
        assert before_switches == after_switches
        assert status["Threads"] == "1"

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():
            if line.startswith(
                ("Pss:", "Private_Dirty:")
            ):
                print("Acquisition", line)

        retained = []

        for descriptor in (
            proc / "fd"
        ).iterdir():
            try:
                destination = os.readlink(
                    descriptor
                )

                if (
                    str(store) in destination
                    and "(deleted)" in destination
                ):
                    retained.append(destination)

            except FileNotFoundError:
                pass

        assert not retained, retained

        print("PASS: Completed acquisitions release preparation files")
        print("PASS: No observed idle CPU or periodic wakeups")

        command(native, "--clear")

        wait_event(
            lambda line: line == b"native cleared"
        )

        assert owner() == qt_owner

        assert not list(store.iterdir())

        print("PASS: Native clear remains independent in acquisition mode")

        acquisition.terminate()
        acquisition.wait(timeout=5)

        print("PASS: Acquisition process released")

    finally:
        if probe is not None:
            probe.close()

        for process in [
            acquisition,
            *sources,
            xvfb,
        ]:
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

print("===== OPTIONAL X11 ACQUISITION ACCEPTANCE PASSED =====")
