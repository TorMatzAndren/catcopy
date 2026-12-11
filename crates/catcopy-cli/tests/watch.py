#!/usr/bin/env python3

"""Kernel-driven native clipboard watch acceptance."""

import os
import select
import statistics
import subprocess
import sys
import tempfile
import time

from pathlib import Path

binary = str(Path(sys.argv[1]).resolve())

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


def next_event(process, timeout=3):
    ready, _, _ = select.select(
        [process.stdout],
        [],
        [],
        timeout,
    )

    assert ready, "Expected event did not arrive"

    result = process.stdout.readline()

    assert result, (
        "Watcher terminated unexpectedly",
        process.poll(),
    )

    return result


def assert_quiet(process, duration=0.15):
    ready, _, _ = select.select(
        [process.stdout],
        [],
        [],
        duration,
    )

    assert not ready, "Unexpected watcher output"


def cpu_ticks(pid):
    source = Path(f"/proc/{pid}/stat").read_text()

    fields = source.rsplit(")", 1)[1].split()

    return int(fields[11]) + int(fields[12])


def context_switches(pid):
    status = Path(f"/proc/{pid}/status").read_text()

    result = {}

    for line in status.splitlines():
        if line.startswith((
            "voluntary_ctxt_switches:",
            "nonvoluntary_ctxt_switches:",
        )):
            name, value = line.split(":", 1)
            result[name] = int(value.strip())

    return result


def memory(pid):
    result = {}

    status = Path(f"/proc/{pid}/status").read_text()

    for line in status.splitlines():
        if line.startswith((
            "VmRSS:",
            "VmHWM:",
            "Threads:",
        )):
            name, value = line.split(":", 1)
            result[name] = value.strip()

    rollup = Path(f"/proc/{pid}/smaps_rollup")

    if rollup.exists():
        for line in rollup.read_text().splitlines():
            if line.startswith((
                "Pss:",
                "Private_Clean:",
                "Private_Dirty:",
            )):
                name, value = line.split(":", 1)
                result[name] = value.strip()

    return result


with tempfile.TemporaryDirectory(
    prefix="catcopy-watch-",
) as temporary:

    root = Path(temporary)
    store = root / "store"

    store.mkdir(mode=0o700)

    environment["CATCOPY_STORE"] = str(store)

    watchers = []

    def invoke(*args, data=b"", success=True):
        result = subprocess.run(
            [binary, *map(str, args)],
            input=data,
            capture_output=True,
            env=environment,
            timeout=5,
        )

        if success:
            assert result.returncode == 0, result.stderr
            assert not result.stderr, result.stderr
        else:
            assert result.returncode != 0
            assert result.stderr

        return result.stdout

    def watch(*args):
        process = subprocess.Popen(
            [binary, "--watch", *args],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env=environment,
            bufsize=0,
        )

        watchers.append(process)

        assert next_event(process) == b"ready\n"

        return process

    try:
        # Watch existing content without emitting it.
        invoke("--copy", data=b"initial selection")

        first = watch()

        assert_quiet(first)

        print("PASS: Subscription readiness handshake")
        print("PASS: Existing payload is not emitted")

        invoke("--copy", data=b"replacement")

        assert next_event(first) == b"changed\n"

        invoke(
            "--copy",
            "--mime", "text/plain",
            data=b"typed replacement",
        )

        assert next_event(first) == b"changed\n"

        print("PASS: Independent process copy notifications")

        assert invoke("--paste") == b"typed replacement"

        assert_quiet(first)

        print("PASS: Paste does not trigger notification")

        invoke(
            "--copy",
            "--selection", "research",
            data=b"independent selection",
        )

        assert_quiet(first)

        invoke(
            "--clear",
            "--selection", "research",
        )

        assert_quiet(first)

        print("PASS: Unrelated selection isolation")

        report = invoke(
            "store",
            store,
            "publish",
            "artifact",
            data=b"independent artifact",
        )

        metadata = dict(
            line.split("=", 1)
            for line in report.decode().splitlines()
        )

        invoke(
            "store",
            store,
            "remove",
            metadata["id"],
        )

        assert_quiet(first)

        print("PASS: Independent artifact traffic excluded")

        plain = root / "plain.txt"
        html = root / "document.html"

        plain.write_bytes(b"Jarri Research")
        html.write_bytes(b"<b>Jarri Research</b>")

        invoke(
            "--copy",
            "--representation", "text/plain", plain,
            "--representation", "text/html", html,
        )

        assert next_event(first) == b"changed\n"

        assert_quiet(first)

        print("PASS: Bundle generates one selection notification")

        second = watch()

        named = watch(
            "--selection", "research",
        )

        invoke("--copy", data=b"shared event")

        assert next_event(first) == b"changed\n"
        assert next_event(second) == b"changed\n"

        assert_quiet(named)

        invoke(
            "--copy",
            "--selection", "research",
            data=b"named event",
        )

        assert next_event(named) == b"changed\n"

        assert_quiet(first)
        assert_quiet(second)

        print("PASS: Independent subscribers and named watch")

        invoke("--clear")

        assert next_event(first) == b"cleared\n"
        assert next_event(second) == b"cleared\n"

        invoke("--clear")

        assert_quiet(first)
        assert_quiet(second)

        print("PASS: Clear event and idempotent clearing")

        for args in (
            ("--watch", "--copy"),
            ("--watch", "--mime", "text/plain"),
            ("--watch", "--selection", "../outside"),
            ("--watch", "--representation", "text/plain", plain),
        ):
            invoke(*args, success=False)

        print("PASS: Invalid watch arguments rejected")

        # Terminate unnecessary test subscribers before
        # measuring one independent idle watcher.
        for process in (second, named):
            process.terminate()
            process.wait(timeout=3)

        print()
        print("===== IDLE RESOURCE MEASUREMENT =====")

        before_ticks = cpu_ticks(first.pid)
        before_switches = context_switches(first.pid)

        interval = 3.0
        start = time.monotonic()

        time.sleep(interval)

        elapsed = time.monotonic() - start

        after_ticks = cpu_ticks(first.pid)
        after_switches = context_switches(first.pid)

        ticks = after_ticks - before_ticks

        hz = os.sysconf("SC_CLK_TCK")

        cpu_seconds = ticks / hz

        print(f"PID: {first.pid}")
        print(f"Observation interval: {elapsed:.3f} s")
        print(f"CPU ticks: {ticks}")
        print(f"CPU time: {cpu_seconds:.6f} s")

        print(
            "Mean CPU utilization: "
            f"{100 * cpu_seconds / elapsed:.6f}%"
        )

        for name in before_switches:
            delta = (
                after_switches[name]
                - before_switches[name]
            )

            print(f"{name}: {delta}")

        for name, value in memory(first.pid).items():
            print(f"{name}: {value}")

        wait_channel = Path(
            f"/proc/{first.pid}/wchan"
        ).read_text().strip()

        print(f"Kernel wait channel: {wait_channel}")

        assert ticks == 0, "Unexpected idle CPU consumption"

        assert (
            before_switches
            == after_switches
        ), "Unexpected idle context switches"

        assert memory(first.pid)["Threads"] == "1"

        assert_quiet(first)

        print("PASS: No measurable idle CPU consumption")
        print("PASS: No idle context switches observed")
        print("PASS: Single-threaded watcher")

        print()
        print("===== NOTIFICATION LATENCY =====")

        samples = []

        for index in range(32):
            start = time.perf_counter_ns()

            invoke(
                "--copy",
                data=f"latency sample {index}".encode(),
            )

            assert next_event(first) == b"changed\n"

            elapsed_ms = (
                time.perf_counter_ns() - start
            ) / 1_000_000

            samples.append(elapsed_ms)

        ordered = sorted(samples)

        p95 = ordered[
            (95 * len(ordered) + 99) // 100 - 1
        ]

        print(f"Samples: {len(samples)}")
        print(f"Minimum: {min(samples):.3f} ms")
        print(
            f"Median: {statistics.median(samples):.3f} ms"
        )
        print(f"P95: {p95:.3f} ms")
        print(f"Maximum: {max(samples):.3f} ms")

        print(
            "Measurement includes process startup, "
            "publication and notification retrieval."
        )

        print("PASS: Sequential notification delivery")

        invoke("--clear")
        assert next_event(first) == b"cleared\n"

        invoke(
            "--clear",
            "--selection", "research",
        )

        assert not list(store.iterdir())

        renamed = root / "renamed-store"

        store.rename(renamed)

        assert next_event(first) == b"invalidated\n"

        assert first.wait(timeout=3) == 0

        assert first.stderr.read() == b""

        print("PASS: Directory invalidation reported")
        print("PASS: Invalidated subscriber terminates")

        assert not list(renamed.iterdir())

        print("PASS: No retained subscription files")

    finally:
        for process in watchers:
            if process.poll() is None:
                process.terminate()

                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=3)

            process.stdout.close()
            process.stderr.close()

print("===== WATCH CLI ACCEPTANCE PASSED =====")
