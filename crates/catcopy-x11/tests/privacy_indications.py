"""Actual X11 privacy indication acceptance.

Uses isolated Xvfb, independent native storage and
controlled Qt clipboard sources.
"""

import errno
import json
import os
import select
import subprocess
import sys
import tempfile
import time

from pathlib import Path


native = str(Path(sys.argv[1]).resolve())
adapter = str(Path(sys.argv[2]).resolve())

attribute = "user.jarri.catcopy.history"

native_hint = "_JARRI_CATCOPY_PRIVATE"
kde_hint = "application/x-kde-passwordManagerHint"


with tempfile.TemporaryDirectory(
    prefix="catcopy-x11-privacy-",
) as temporary:

    root = Path(temporary)

    store = root / "store"
    store.mkdir(mode=0o700)

    runtime = root / "runtime"
    runtime.mkdir(mode=0o700)

    policy = store / ".observation-policy"
    policy.write_text("CCOR1 67108864 256\n")
    policy.chmod(0o600)

    current = store / ".selection-name-clipboard"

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
        stderr=subprocess.DEVNULL,
    )

    os.close(wfd)

    bridge = None
    source = None
    bridge_log = None
    source_log = None

    try:
        with os.fdopen(rfd, "rb") as stream:
            assert select.select(
                [stream], [], [], 5
            )[0]

            display = (
                ":" + stream.readline().decode().strip()
            )

        env = os.environ.copy()

        for name in (
            "XAUTHORITY",
            "WAYLAND_DISPLAY",
            "DBUS_SESSION_BUS_ADDRESS",
            "SESSION_MANAGER",
        ):
            env.pop(name, None)

        env.update({
            "DISPLAY": display,
            "CATCOPY_STORE": str(store),
            "XDG_RUNTIME_DIR": str(runtime),
            "QT_QPA_PLATFORM": "xcb",
            "QT_ACCESSIBILITY": "0",
            "NO_AT_BRIDGE": "1",
            "PYTHONDONTWRITEBYTECODE": "1",
        })

        def command(*args, data=b"", success=True):
            result = subprocess.run(
                args,
                input=data,
                capture_output=True,
                env=env,
                timeout=5,
            )

            assert (
                result.returncode == 0
            ) == success, (
                args,
                result.returncode,
                result.stderr,
            )

            return result.stdout

        def cc(*args, **kwargs):
            return command(
                native,
                *args,
                **kwargs,
            )

        def pending():
            return cc("--pending").splitlines()

        def metadata():
            return json.loads(cc("--inspect"))

        def targets():
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", "TARGETS",
                "-out",
            ).decode().splitlines()

        def graphical(target):
            return command(
                "xclip",
                "-selection", "clipboard",
                "-target", target,
                "-out",
            )

        def eventually(predicate, timeout=5):
            deadline = time.monotonic() + timeout

            while True:
                assert bridge.poll() is None

                if predicate():
                    return

                assert time.monotonic() < deadline, (
                    "Expected state not reached"
                )

                time.sleep(0.02)

        def graphical_equals(expected):
            result = subprocess.run(
                [
                    "xclip",
                    "-selection", "clipboard",
                    "-target", "UTF8_STRING",
                    "-out",
                ],
                env=env,
                capture_output=True,
                timeout=2,
            )

            return (
                result.returncode == 0
                and result.stdout == expected
            )

        def excluded():
            return (
                os.getxattr(current, attribute)
                == b"exclude"
            )

        def assert_ordinary():
            try:
                os.getxattr(current, attribute)

            except OSError as error:
                assert error.errno == errno.ENODATA

            else:
                raise AssertionError(
                    "Unexpected privacy attribute"
                )

        cc(
            "--copy",
            "--mime", "text/plain",
            data=b"Ordinary native baseline",
        )

        baseline = pending()

        assert len(baseline) == 1

        bridge_log = (
            root / "bridge.log"
        ).open("wb")

        bridge = subprocess.Popen(
            [adapter, "--sync"],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=bridge_log,
            stderr=bridge_log,
        )

        eventually(
            lambda: graphical_equals(
                b"Ordinary native baseline"
            )
        )

        assert native_hint not in targets()
        assert kde_hint not in targets()

        print("PASS: Ordinary native targets unchanged")

        print("===== PRIVATE NATIVE TO X11 =====")

        cc(
            "--copy",
            "--private",
            "--mime", "text/plain",
            data=b"Private native graphical fixture",
        )

        private_id = metadata()["id"]

        eventually(
            lambda: graphical_equals(
                b"Private native graphical fixture"
            )
        )

        assert native_hint in targets()
        assert kde_hint in targets()

        assert graphical(native_hint) == b"exclude"
        assert graphical(kde_hint) == b"secret"

        assert excluded()
        assert metadata()["id"] == private_id
        assert pending() == baseline

        print("PASS: Both privacy targets advertised")
        print("PASS: Exact private text remains readable")
        print("PASS: No native history echo")

        print("===== ORDINARY NATIVE REPLACEMENT =====")

        cc(
            "--copy",
            "--mime", "text/plain",
            data=b"Ordinary replacement fixture",
        )

        eventually(
            lambda: graphical_equals(
                b"Ordinary replacement fixture"
            )
        )

        assert native_hint not in targets()
        assert kde_hint not in targets()

        assert_ordinary()

        ordinary_history = pending()

        assert len(ordinary_history) == 2

        print("PASS: Privacy does not leak to a new publication")

        harness = """
import sys
from PyQt6.QtCore import QByteArray, QMimeData
from PyQt6.QtWidgets import QApplication

app = QApplication([])

mime = QMimeData()

mime.setText(sys.argv[1])

if sys.argv[2] != "-":
    mime.setData(
        sys.argv[2],
        QByteArray(b"secret"),
    )

app.clipboard().setMimeData(mime)

raise SystemExit(app.exec())
"""

        def start_source(text, hint):
            global source

            if source is not None:
                source.terminate()
                source.wait(timeout=5)

            source = subprocess.Popen(
                [
                    sys.executable,
                    "-B",
                    "-c",
                    harness,
                    text,
                    hint,
                ],
                env=env,
                stdin=subprocess.DEVNULL,
                stdout=source_log,
                stderr=source_log,
            )

        source_log = (
            root / "source.log"
        ).open("wb")

        print("===== PRIVATE X11 TO NATIVE =====")

        for index, hint in enumerate((
            native_hint,
            kde_hint,
        )):
            text = f"Graphical private fixture {index}"

            previous_id = metadata()["id"]

            start_source(text, hint)

            eventually(
                lambda: (
                    metadata()["id"] != previous_id
                    and cc("--paste") == text.encode()
                )
            )

            assert source.poll() is None

            assert excluded()

            assert pending() == ordinary_history

            declarations = {
                item["mime_type"]
                for item in metadata()["representations"]
            }

            assert native_hint not in declarations
            assert kde_hint not in declarations

            print("PASS: Inbound privacy recognized:", hint)

        print("===== ORDINARY GRAPHICAL PUBLICATION =====")

        # Deliberately recopy identical bytes without a
        # privacy hint. Privacy is publication-scoped.

        previous_id = metadata()["id"]

        start_source(
            "Graphical private fixture 1",
            "-",
        )

        eventually(
            lambda: metadata()["id"] != previous_id
        )

        assert cc("--paste") == (
            b"Graphical private fixture 1"
        )

        assert_ordinary()

        identities = pending()

        assert len(identities) == 3

        assert identities[:2] == ordinary_history

        assert cc(
            "--pending-paste",
            identities[-1].decode(),
        ) == b"Graphical private fixture 1"

        print("PASS: Identical deliberate ordinary copy retained")
        print("PASS: No global content-hash blacklist")

        print("===== ADAPTER RESTART WITH UNMARKED EXISTING OWNER =====")

        # The graphical owner survives the adapter.
        # Its current content carries no privacy hint.
        # Restart must not create another history entry.

        restart_history = pending()

        previous_id = metadata()["id"]

        bridge.terminate()
        bridge.wait(timeout=5)

        assert source.poll() is None

        assert native_hint not in targets()
        assert kde_hint not in targets()

        bridge = subprocess.Popen(
            [adapter, "--sync"],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=bridge_log,
            stderr=bridge_log,
        )

        eventually(
            lambda: (
                metadata()["id"] != previous_id
                and cc("--paste")
                == b"Graphical private fixture 1"
            )
        )

        assert excluded()
        assert pending() == restart_history

        print("PASS: Ambiguous restart creates no history entry")
        print("PASS: Existing graphical bytes remain available")

        print("===== ORDINARY PUBLICATION AFTER RESTART =====")

        previous_id = metadata()["id"]

        start_source(
            "Graphical private fixture 1",
            "-",
        )

        eventually(
            lambda: metadata()["id"] != previous_id
        )

        assert cc("--paste") == (
            b"Graphical private fixture 1"
        )

        assert_ordinary()

        after_restart = pending()

        assert len(after_restart) == len(restart_history) + 1
        assert after_restart[:-1] == restart_history

        print("PASS: Deliberate identical copy remains historical")
        print("PASS: Startup privacy does not become global policy")

        print("===== PRIVATE CONTENT WITH LOST GRAPHICAL INDICATION =====")

        # Simulate the adapter being unavailable while
        # an independent graphical owner republishes
        # private content without its original hint.

        bridge.terminate()
        bridge.wait(timeout=5)

        cc(
            "--copy",
            "--private",
            "--mime", "text/plain",
            data=b"Private restart fixture",
        )

        previous_id = metadata()["id"]

        assert excluded()

        start_source(
            "Private restart fixture",
            "-",
        )

        deadline = time.monotonic() + 5

        while not graphical_equals(
            b"Private restart fixture"
        ):
            assert source.poll() is None
            assert time.monotonic() < deadline
            time.sleep(0.02)

        assert native_hint not in targets()
        assert kde_hint not in targets()

        bridge = subprocess.Popen(
            [adapter, "--sync"],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=bridge_log,
            stderr=bridge_log,
        )

        eventually(
            lambda: (
                metadata()["id"] != previous_id
                and cc("--paste")
                == b"Private restart fixture"
            )
        )

        assert excluded()
        assert pending() == after_restart

        print("PASS: Lost privacy indication contained at restart")
        print("PASS: Private bytes remain available")
        print("PASS: Historical evidence unchanged")

        print("===== GRAPHICAL PRIVACY INDICATIONS ACCEPTED =====")

    except BaseException:
        for name in ("bridge.log", "source.log"):
            path = root / name

            if path.exists():
                print(
                    name,
                    path.read_text(errors="replace")[-8000:],
                    file=sys.stderr,
                )

        raise

    finally:
        for process in (
            source,
            bridge,
            xvfb,
        ):
            if process is not None:
                if process.poll() is None:
                    process.terminate()

                    try:
                        process.wait(timeout=3)

                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait(timeout=3)

        for stream in (
            bridge_log,
            source_log,
        ):
            if stream is not None:
                stream.close()
