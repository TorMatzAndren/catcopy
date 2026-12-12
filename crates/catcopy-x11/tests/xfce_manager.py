#!/usr/bin/env python3

"""Real XFCE clipboard manager integration.

Uses an isolated X server, D-Bus session, HOME,
XDG directories and native CatCopy store.

No production clipboard or history access.
"""

import ctypes as C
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

convert = bind(
    "XConvertSelection",
    C.c_int,
    Display, Atom, Atom, Atom,
    Window, C.c_ulong,
)

flush = bind(
    "XFlush",
    C.c_int,
    Display,
)

native = str(Path(sys.argv[1]).resolve())
adapter = str(Path(sys.argv[2]).resolve())

with tempfile.TemporaryDirectory(
    prefix="catcopy-xfce-manager-",
) as temporary:

    root = Path(temporary)

    env = os.environ.copy()

    for variable in (
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "SESSION_MANAGER",
        "DBUS_SESSION_BUS_ADDRESS",
        "DBUS_SESSION_BUS_PID",
        "XDG_CURRENT_DESKTOP",
        "DESKTOP_SESSION",
    ):
        env.pop(variable, None)

    for variable, name in (
        ("HOME", "home"),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_DATA_HOME", "data"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_RUNTIME_DIR", "runtime"),
        ("CATCOPY_STORE", "store"),
    ):
        directory = root / name

        directory.mkdir(mode=0o700)

        env[variable] = str(directory)

    env["QT_QPA_PLATFORM"] = "xcb"
    env["PYTHONDONTWRITEBYTECODE"] = "1"

    rfd, wfd = os.pipe()

    xvfb = subprocess.Popen(
        [
            "Xvfb",
            "-displayfd", str(wfd),
            "-screen", "0", "800x600x24",
            "-nolisten", "tcp",
        ],
        env=env,
        pass_fds=(wfd,),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )

    os.close(wfd)

    processes = []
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

        env["DISPLAY"] = display

        print("Isolated display:", display)

        probe = Requestor(display)

        manager_atom = probe.atom(
            b"CLIPBOARD_MANAGER"
        )

        def owner():
            return get_owner(
                probe.display,
                probe.clipboard,
            )

        def manager_owner():
            return get_owner(
                probe.display,
                manager_atom,
            )

        def eventually(predicate, timeout=5):
            deadline = (
                time.monotonic() + timeout
            )

            while not predicate():
                if time.monotonic() >= deadline:
                    raise AssertionError(
                        "Expected state not reached"
                    )

                time.sleep(0.01)

        def command(*args, data=b""):
            result = subprocess.run(
                args,
                env=env,
                input=data,
                capture_output=True,
                timeout=10,
            )

            assert result.returncode == 0, (
                args,
                result.stderr,
            )

            return result.stdout

        def metadata():
            return json.loads(
                command(native, "--inspect")
            )

        def paste():
            return command(native, "--paste")

        def graphical_paste():
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", "UTF8_STRING",
                "-out",
            )

        print("===== START REAL XFCE MANAGER =====")

        manager_log = root / "xfce.log"

        with manager_log.open("wb") as output:
            manager = subprocess.Popen(
                [
                    "dbus-run-session",
                    "--",
                    "xfsettingsd",
                    "--no-daemon",
                    "--replace",
                ],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
                start_new_session=True,
            )

        processes.append(manager)

        try:
            eventually(
                lambda: manager_owner() != 0
            )
        except AssertionError:
            print(
                manager_log.read_text(
                    errors="replace"
                )
            )
            raise

        manager_window = manager_owner()

        print(
            "XFCE manager window:",
            hex(manager_window),
        )

        print("PASS: Real isolated clipboard manager acquired")

        bridge_log = root / "bridge.log"

        with bridge_log.open("wb") as output:
            bridge = subprocess.Popen(
                [adapter, "--sync"],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=output,
                stderr=subprocess.STDOUT,
            )

        processes.append(bridge)

        def events():
            return bridge_log.read_text(
                errors="replace"
            ).splitlines()

        eventually(
            lambda: "ready" in events()
        )

        assert bridge.poll() is None

        print("PASS: Unified adapter running beside real XFCE manager")

        fixture = (
            "Jarri XFCE persistence fixture — åäö\n"
        ).encode()

        command(
            native,
            "--copy",
            data=fixture,
        )

        eventually(
            lambda: owner() != 0
        )

        bridge_owner = owner()

        assert graphical_paste() == fixture

        before_native = metadata()

        print("PASS: Native publication available with XFCE manager running")

        print("===== ESTABLISH EXTERNAL SOURCE =====")

        fixture = (
            "Distinct external XFCE fixture — åäö\n"
        ).encode()

        if "--qt-source" in sys.argv:
            fixture_path = root / "qt-clipboard.txt"

            fixture_path.write_bytes(fixture)

            helper = Path(__file__).with_name(
                "qt_persistence_source.py"
            ).resolve()

            source = subprocess.Popen(
                [
                    sys.executable,
                    str(helper),
                    str(fixture_path),
                ],
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=None,
            )

            processes.append(source)

            with selectors.DefaultSelector() as selector:
                selector.register(
                    source.stdout,
                    selectors.EVENT_READ,
                )

                assert selector.select(5)

                assert source.stdout.readline() == b"ready\n"

        else:
            source = subprocess.Popen(
                [
                    "xclip",
                    "-selection", "clipboard",
                    "-target", "UTF8_STRING",
                    "-in",
                    "-quiet",
                ],
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )

            processes.append(source)

            source.stdin.write(fixture)
            source.stdin.close()

        eventually(
            lambda: (
                owner() != 0
                and owner() != bridge_owner
            )
        )

        external_owner = owner()

        eventually(
            lambda: (
                metadata() != before_native
            )
        )

        assert paste() == fixture
        assert owner() == external_owner

        before_handoff = metadata()

        print("PASS: Distinct external copy imported")

        if "--save-targets" in sys.argv:
            print("===== REQUEST ACTUAL XFCE PERSISTENCE =====")

            requestor = Requestor(display)

            try:
                save_targets = requestor.atom(
                    b"SAVE_TARGETS"
                )

                convert(
                    requestor.display,
                    manager_atom,
                    save_targets,
                    0,
                    requestor.window,
                    0,
                )

                flush(requestor.display)

                notification = requestor.wait(
                    lambda event: (
                        event.type == 31
                        and event.selection_event.selection
                            == manager_atom
                        and event.selection_event.target
                            == save_targets
                    ),
                    timeout=8,
                )

                saved = (
                    notification.selection_event.property
                    != 0
                )

                print(
                    "SAVE_TARGETS acknowledgement:",
                    saved,
                )

            finally:
                requestor.close()

        print("===== EXTERNAL APPLICATION SHUTDOWN =====")

        if "--graceful" in sys.argv:
            assert "--qt-source" in sys.argv

            source.stdin.write(b"quit\n")
            source.stdin.flush()

            print("Requested graceful Qt shutdown")

        else:
            source.terminate()

            print("Requested forced application termination")

        source.wait(timeout=8)

        print("Application exit status:", source.returncode)

        time.sleep(1.0)

        after_owner = owner()
        after_handoff = metadata()

        print(
            "Original graphical owner:",
            hex(external_owner),
        )

        print(
            "Graphical owner after source termination:",
            hex(after_owner),
        )

        print(
            "Manager selection owner:",
            hex(manager_owner()),
        )

        print(
            "Native publication identity changed:",
            after_handoff != before_handoff,
        )

        assert paste() == fixture

        print("PASS: Native content survives external source termination")

        if after_owner:
            import hashlib

            print("===== EXACT SYNTHETIC CONTENT COMPARISON =====")

            print("Expected bytes:", len(fixture))
            print("Expected SHA-256:", hashlib.sha256(fixture).hexdigest())
            print("Expected content:", repr(fixture))

            for target in (
                "TARGETS",
                "UTF8_STRING",
                "text/plain",
                "text/plain;charset=utf-8",
                "STRING",
                "TEXT",
            ):
                result = subprocess.run(
                    [
                        "xclip",
                        "-selection", "clipboard",
                        "-target", target,
                        "-out",
                    ],
                    env=env,
                    capture_output=True,
                    timeout=5,
                )

                print("Target:", target)
                print("  Exit status:", result.returncode)
                print("  Bytes:", len(result.stdout))
                print("  SHA-256:", hashlib.sha256(result.stdout).hexdigest())
                print("  Content:", repr(result.stdout[:512]))
                print("  Exact match:", result.stdout == fixture)
                print("  Diagnostic:", repr(result.stderr[:512]))

            print("===== NATIVE REPRESENTATION METADATA =====")

            print(json.dumps(metadata(), indent=2))

            print("===== PERSISTENCE COMPARISON COMPLETE =====")

            if after_handoff != before_handoff:
                print(
                    "OBSERVATION: Persistence handoff "
                    "generated another native publication"
                )
            else:
                print(
                    "OBSERVATION: Native identity "
                    "remained unchanged"
                )

        else:
            print(
                "OBSERVATION: Graphical persistence "
                "was not established by this fixture"
            )

        if "--require-persistence" in sys.argv:
            assert "--qt-source" in sys.argv
            assert "--graceful" in sys.argv

            assert source.returncode == 0
            assert after_owner == manager_window
            assert graphical_paste() == fixture

            assert after_handoff == before_handoff, (
                "Persistence changed native identity",
                before_handoff,
                after_handoff,
            )

            imports = [
                event
                for event in events()
                if event.startswith("imported ")
            ]

            retained = [
                event
                for event in events()
                if event.startswith(
                    "persistence retained "
                )
            ]

            assert len(imports) == 1, imports

            assert len(retained) == 1, retained

            assert retained[0].split()[-1] == (
                before_handoff["id"]
            )

            print("PASS: Actual XFCE persistence preserves native publication identity")
            print("PASS: No redundant native publication during manager takeover")
            print("PASS: Exact graphical content retained")

        print("===== BRIDGE EVENT EVIDENCE =====")

        for event in events():
            print(event)

        print("===== XFCE DIAGNOSTICS =====")

        print(
            manager_log.read_text(
                errors="replace"
            )[-4000:]
        )

        assert bridge.poll() is None

        print("PASS: Unified adapter remains operational")

    finally:
        if probe is not None:
            probe.close()

        for process in reversed(processes):
            if process.poll() is None:
                if process is manager:
                    import signal

                    os.killpg(
                        process.pid,
                        signal.SIGTERM,
                    )
                else:
                    process.terminate()

                try:
                    process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    if process is manager:
                        os.killpg(
                            process.pid,
                            signal.SIGKILL,
                        )
                    else:
                        process.kill()

                    process.wait(timeout=3)

        if xvfb.poll() is None:
            xvfb.terminate()
            xvfb.wait(timeout=5)

print("===== ISOLATED XFCE OBSERVATION COMPLETE =====")
