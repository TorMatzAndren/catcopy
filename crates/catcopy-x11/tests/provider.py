#!/usr/bin/env python3

"""Isolated native-to-X11 publication."""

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
    prefix="catcopy-x11-provider-",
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

    provider = None

    try:
        with os.fdopen(rfd, "rb") as stream:
            with selectors.DefaultSelector() as selector:
                selector.register(
                    stream,
                    selectors.EVENT_READ,
                )

                assert selector.select(5)

                display = (
                    ":" + stream.readline().decode().strip()
                )

        env = os.environ.copy()
        env.pop("XAUTHORITY", None)
        env.pop("WAYLAND_DISPLAY", None)

        env.update({
            "DISPLAY": display,
            "CATCOPY_STORE": str(store),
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

        def paste(target):
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", target,
                "-out",
            )

        provider = subprocess.Popen(
            [adapter, "--provide"],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            bufsize=0,
        )

        pending = bytearray()

        def wait_event(predicate):
            deadline = time.monotonic() + 5

            with selectors.DefaultSelector() as selector:
                selector.register(
                    provider.stdout,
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
                        provider.stdout.fileno(),
                        65536,
                    )

                    assert data, (
                        "Provider disconnected",
                        provider.poll(),
                    )

                    pending.extend(data)

            raise AssertionError(
                "Expected provider event not received"
            )

        def wait_owner():
            return wait_event(
                lambda line: (
                    line.startswith(b"x11 owner=")
                    and not line.startswith(b"x11 owner=0 ")
                )
            )

        def wait_publication():
            wait_event(
                lambda line: line == b"native changed"
            )

            wait_owner()

        def publish(data, mime=None):
            arguments = [native, "--copy"]

            if mime is not None:
                arguments += ["--mime", mime]

            command(*arguments, data=data)

            wait_publication()

        wait_event(lambda line: line == b"ready")

        print("PASS: Optional provider ready")

        text = "Jarri native clipboard — åäö\n".encode()

        publish(text)

        assert paste("UTF8_STRING") == text
        assert paste("text/plain") == text

        print("PASS: Untyped native text available to X11")

        for _ in range(5):
            assert paste("UTF8_STRING") == text

        print("PASS: Repeated paste preserves clipboard content")

        targets = paste("TARGETS").splitlines()

        assert b"UTF8_STRING" in targets
        assert b"text/plain" in targets
        assert b"TIMESTAMP" in targets

        print("PASS: Conventional target discovery")

        previous = command(native, "--inspect")

        publish(text)

        assert command(native, "--inspect") != previous
        assert paste("UTF8_STRING") == text

        print("PASS: Repeated identical publication has distinct identity")

        uri = b"file:///tmp/fixture%20archive.tar.gz\r\n"

        publish(uri, "text/uri-list")

        assert paste("text/uri-list") == uri

        print("PASS: Exact native file-reference representation")

        binary = bytes(range(256)) * 64

        publish(
            binary,
            "application/octet-stream",
        )

        assert paste(
            "application/octet-stream"
        ) == binary

        assert b"UTF8_STRING" not in (
            paste("TARGETS").splitlines()
        )

        print("PASS: Binary payload not falsely advertised as text")

        html = b"<p>Native HTML representation</p>"

        publish(html, "text/html")

        assert paste("text/html") == html

        print("PASS: Declared MIME representation preserved")

        plain_file = root / "plain.txt"
        html_file = root / "rich.html"

        plain_file.write_bytes(text)
        html_file.write_bytes(html)

        command(
            native,
            "--copy",
            "--representation",
            "text/plain;charset=utf-8",
            str(plain_file),
            "--representation",
            "text/html",
            str(html_file),
        )

        wait_publication()

        assert paste("UTF8_STRING") == text
        assert paste("text/html") == html

        print("PASS: Multiple native MIME representations available")

        publish(
            b"replacement",
            "text/plain;charset=utf-8",
        )

        assert paste("UTF8_STRING") == b"replacement"

        print("PASS: Native replacement updates conventional clipboard")

        import hashlib
        import concurrent.futures

        large = (
            b"Jarri incremental clipboard\n"
            * 700000
        )[:16 * 1024 * 1024]

        assert len(large) == 16 * 1024 * 1024

        started = time.monotonic()

        publish(large)

        received = paste("UTF8_STRING")

        elapsed = time.monotonic() - started

        assert received == large

        print(
            "Text publication and paste:",
            f"{elapsed:.3f} s",
        )

        print(
            "Effective throughput:",
            f"{16 / elapsed:.2f} MiB/s",
        )

        print(
            "SHA-256:",
            hashlib.sha256(received).hexdigest(),
        )

        print("PASS: Exact 16 MiB incremental text transfer")

        large_binary = bytes(range(256)) * 65536

        publish(
            large_binary,
            "application/octet-stream",
        )

        assert paste(
            "application/octet-stream"
        ) == large_binary

        print("PASS: Exact 16 MiB incremental binary transfer")

        with concurrent.futures.ThreadPoolExecutor(
            max_workers=4,
        ) as executor:
            readers = [
                executor.submit(
                    paste,
                    "application/octet-stream",
                )
                for _ in range(4)
            ]

            for reader in readers:
                assert reader.result(
                    timeout=10,
                ) == large_binary

        print("PASS: Four concurrent recipients retain independent offsets")

        assert command(
            native, "--paste"
        ) == large_binary

        assert provider.poll() is None

        print("PASS: Incremental transfers preserve native publication")

        from controlled_requestor import Requestor

        proc = Path("/proc") / str(provider.pid)

        def retained_files():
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

            return sorted(files)

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while not predicate():
                assert provider.poll() is None

                if time.monotonic() >= deadline:
                    raise AssertionError(
                        "Expected resource state not reached"
                    )

                time.sleep(0.01)

        publish(
            large_binary,
            "application/octet-stream",
        )

        eventually(
            lambda: len(retained_files()) == 1
        )

        # A paused recipient must not prevent
        # other independent clients from pasting.
        with Requestor(display) as slow:
            assert slow.begin() == len(large_binary)

            first = slow.next_chunk()

            assert first == large_binary[:len(first)]
            assert 0 < len(first) <= 64 * 1024

            eventually(
                lambda: len(retained_files()) == 2
            )

            assert paste(
                "application/octet-stream"
            ) == large_binary

            print("PASS: Paused requestor does not block another recipient")

            replacement = b"new native publication"

            publish(replacement)

            assert paste("UTF8_STRING") == replacement

            assert command(
                native, "--paste"
            ) == replacement

            assert len(retained_files()) == 2

            assert slow.finish(
                prefix=first
            ) == large_binary

            print("PASS: Active transfer survives native replacement")

            eventually(
                lambda: len(retained_files()) == 1
            )

            print("PASS: Completed transfer releases obsolete representation")

        publish(
            large_binary,
            "application/octet-stream",
        )

        with Requestor(display) as abandoned:
            assert (
                abandoned.begin()
                == len(large_binary)
            )

            eventually(
                lambda: len(retained_files()) == 2
            )

            publish(b"requestor destruction fixture")

            assert len(retained_files()) == 2

        eventually(
            lambda: len(retained_files()) == 1
        )

        print("PASS: Requestor destruction releases abandoned representation")

        publish(
            large_binary,
            "application/octet-stream",
        )

        with Requestor(display) as stalled:
            assert (
                stalled.begin()
                == len(large_binary)
            )

            eventually(
                lambda: len(retained_files()) == 2
            )

            started = time.monotonic()

            publish(b"inactivity expiry fixture")

            assert paste("UTF8_STRING") == (
                b"inactivity expiry fixture"
            )

            assert len(retained_files()) == 2

            # Leave the requestor alive but inactive.
            # The provider must release the old
            # representation without client destruction.
            eventually(
                lambda: len(retained_files()) == 1,
                timeout=35,
            )

            elapsed = time.monotonic() - started

            assert elapsed >= 28

            print(
                "Abandoned transfer released after:",
                f"{elapsed:.3f} s",
            )

            print("PASS: Inactivity expiry releases stalled transfer")

        def resource_sample():
            stat = (
                proc / "stat"
            ).read_text()

            fields = stat.rsplit(")", 1)[1].split()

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

        before_cpu, before_switches, _ = (
            resource_sample()
        )

        time.sleep(3)

        after_cpu, after_switches, status = (
            resource_sample()
        )

        print(
            "Provider idle CPU ticks:",
            after_cpu - before_cpu,
        )

        print(
            "Provider idle context switches:",
            after_switches - before_switches,
        )

        print(
            "Provider threads:",
            status["Threads"],
        )

        print(
            "Provider RSS:",
            status["VmRSS"],
        )

        assert after_cpu == before_cpu
        assert after_switches == before_switches
        assert status["Threads"] == "1"

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():
            if line.startswith(
                ("Pss:", "Private_Dirty:")
            ):
                print("Provider", line)

        print("PASS: Active clipboard provider has no observed periodic wakeups")

        publish(b"provider remains responsive")

        assert paste("UTF8_STRING") == (
            b"provider remains responsive"
        )

        command(native, "--clear")

        wait_event(
            lambda line: line == b"native cleared"
        )

        wait_event(
            lambda line: line.startswith(
                b"x11 owner=0 "
            )
        )

        command(
            "xclip",
            "-selection", "clipboard",
            "-out",
            success=False,
        )

        assert not list(store.iterdir())

        eventually(
            lambda: not retained_files()
        )

        print("PASS: Clearing releases final retained representation")


        print("PASS: Native clear releases conventional ownership")

        provider.terminate()
        provider.wait(timeout=5)

        print("PASS: Provider resources released")

    finally:
        for process in (provider, xvfb):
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

print("===== OPTIONAL X11 PROVIDER ACCEPTANCE PASSED =====")
