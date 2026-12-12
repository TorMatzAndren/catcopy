"""Qualify deliberately ambiguous X11 acquisition."""

import errno
import json
import os
import select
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

helper = Path(__file__).with_name(
    "privacy_source.py"
).resolve()

attribute = "user.jarri.catcopy.history"

with tempfile.TemporaryDirectory(
    prefix="catcopy-reconciliation-"
) as directory:

    root = Path(directory)

    store = root / "store"
    store.mkdir(mode=0o700)

    runtime = root / "runtime"
    runtime.mkdir(mode=0o700)

    policy = store / ".observation-policy"
    policy.write_bytes(
        b"CCOR1 67108864 256\n"
    )
    policy.chmod(0o600)

    current = store / ".selection-name-clipboard"

    env = os.environ.copy()

    for variable in (
        "XAUTHORITY",
        "WAYLAND_DISPLAY",
        "SESSION_MANAGER",
        "DBUS_SESSION_BUS_ADDRESS",
    ):
        env.pop(variable, None)

    env.update({
        "CATCOPY_STORE": str(store),
        "XDG_RUNTIME_DIR": str(runtime),
        "PYTHONDONTWRITEBYTECODE": "1",
    })

    processes = []
    probe = None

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
        stderr=subprocess.DEVNULL,
    )

    processes.append(xvfb)

    os.close(wfd)

    try:
        with os.fdopen(rfd, "rb") as stream:
            assert select.select(
                [stream], [], [], 5
            )[0]

            display = (
                ":" + stream.readline().decode().strip()
            )

        env["DISPLAY"] = display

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

        def command(*args, data=b""):
            result = subprocess.run(
                args,
                env=env,
                input=data,
                capture_output=True,
                timeout=5,
            )

            assert result.returncode == 0, (
                args,
                result.stderr,
            )

            return result.stdout

        def cc(*args, **kwargs):
            return command(
                native,
                *args,
                **kwargs,
            )

        def metadata():
            return json.loads(
                cc("--inspect")
            )

        def pending():
            return cc(
                "--pending"
            ).decode().splitlines()

        def graphical(target):
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", target,
                "-out",
            )

        def assert_private():
            assert os.getxattr(
                current,
                attribute,
            ) == b"exclude"

        def assert_ordinary():
            try:
                os.getxattr(
                    current,
                    attribute,
                )

            except OSError as error:
                assert error.errno == errno.ENODATA

            else:
                raise AssertionError(
                    "Unexpected privacy attribute"
                )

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

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while not predicate():
                assert bridge.poll() is None

                assert time.monotonic() < deadline, (
                    bridge_log.read_text(
                        errors="replace"
                    )
                )

                time.sleep(0.01)

        def start_source(mode, text):
            log = root / f"{mode}.log"

            with log.open("wb") as output:
                process = subprocess.Popen(
                    [
                        sys.executable,
                        "-B",
                        str(helper),
                        display,
                        mode,
                        text,
                    ],
                    env=env,
                    stdin=subprocess.DEVNULL,
                    stdout=output,
                    stderr=subprocess.STDOUT,
                )

            processes.append(process)

            eventually(
                lambda: (
                    "ready"
                    in log.read_text().splitlines()
                )
            )

            assert process.poll() is None

            return process, log

        eventually(
            lambda: "ready"
            in bridge_log.read_text().splitlines()
        )

        print("===== ESTABLISH ORDINARY HISTORY =====")

        cc(
            "--copy",
            "--mime", "text/plain",
            data=b"Historical baseline",
        )

        history = pending()

        assert len(history) == 1

        eventually(lambda: owner() != 0)

        assert graphical(
            "UTF8_STRING"
        ) == b"Historical baseline"

        print("PASS: Ordinary history operational")

        print("===== PRIVATE NATIVE PUBLICATION =====")

        text = "Private manager takeover fixture"

        cc(
            "--copy",
            "--private",
            "--mime", "text/plain",
            data=text.encode(),
        )

        previous = metadata()["id"]

        assert_private()

        def native_hint_ready():
            return (
                b"_JARRI_CATCOPY_PRIVATE"
                in graphical("TARGETS").splitlines()
            )

        eventually(native_hint_ready)

        assert graphical(
            "UTF8_STRING"
        ) == text.encode()

        assert pending() == history

        old_owner = owner()

        print("PASS: Private graphical publication established")

        print("===== UNMARKED CLIPBOARD-MANAGER TAKEOVER =====")

        manager, log = start_source(
            "manager",
            text,
        )

        eventually(
            lambda: metadata()["id"] != previous
        )

        assert owner() != old_owner
        assert owner() == manager_owner()

        assert_private()

        assert cc("--paste") == text.encode()
        assert pending() == history

        assert graphical(
            "UTF8_STRING"
        ) == text.encode()

        declarations = graphical(
            "TARGETS"
        ).splitlines()

        assert b"_JARRI_CATCOPY_PRIVATE" not in declarations

        assert (
            b"application/x-kde-passwordManagerHint"
            not in declarations
        )

        print("PASS: Manager deliberately discards privacy hints")
        print("PASS: Unverified manager acquisition excluded")
        print("PASS: Exact private content remains available")

        manager.terminate()
        manager.wait(timeout=5)

        eventually(
            lambda: manager_owner() == 0
        )

        print("===== FAILED TARGETS DISCOVERY =====")

        previous = metadata()["id"]

        fallback_text = "Ambiguous TARGETS fallback fixture"

        fallback, log = start_source(
            "fallback",
            fallback_text,
        )

        eventually(
            lambda: (
                metadata()["id"] != previous
                and cc("--paste")
                == fallback_text.encode()
            )
        )

        diagnostics = log.read_text()

        assert "targets refused" in diagnostics
        assert "payload delivered" in diagnostics

        assert_private()
        assert pending() == history

        assert graphical(
            "UTF8_STRING"
        ) == fallback_text.encode()

        print("PASS: TARGETS discovery actually refused")
        print("PASS: UTF-8 fallback successfully acquired")
        print("PASS: Ambiguous fallback excluded from history")

        print("===== SUBSEQUENT ORDINARY PUBLICATION =====")

        previous = metadata()["id"]

        ordinary, log = start_source(
            "ordinary",
            fallback_text,
        )

        eventually(
            lambda: metadata()["id"] != previous
        )

        assert cc("--paste") == fallback_text.encode()

        assert_ordinary()

        identities = pending()

        assert len(identities) == 2
        assert identities[0] == history[0]

        assert cc(
            "--pending-paste",
            identities[1],
        ) == fallback_text.encode()

        assert bridge.poll() is None

        print("PASS: Deliberate identical ordinary copy retained")
        print("PASS: Conservative privacy remains publication-scoped")

        print("===== CONTROLLED RECONCILIATION ACCEPTED =====")

    except BaseException:
        for path in root.glob("*.log"):
            print(
                path.name,
                path.read_text(
                    errors="replace"
                )[-8000:],
                file=sys.stderr,
            )

        raise

    finally:
        if probe is not None:
            probe.close()

        for process in reversed(processes):
            if process.poll() is None:
                process.terminate()

                try:
                    process.wait(timeout=3)

                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=3)
