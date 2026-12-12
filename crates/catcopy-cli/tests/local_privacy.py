"""Private native and compatibility capture acceptance."""

import json
import os
import subprocess
import sys
import tempfile

from pathlib import Path


binary = Path(sys.argv[1]).resolve()


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    root.chmod(0o700)

    store = root / "store"
    store.mkdir(mode=0o700)

    compatibility = root / "c"
    compatibility.symlink_to(binary)

    policy = store / ".observation-policy"
    policy.write_text("CCOR1 67108864 256\n")
    policy.chmod(0o600)

    environment = os.environ.copy()
    environment["CATCOPY_STORE"] = str(store)

    def invoke(executable, *args, data=b"", status=0):
        result = subprocess.run(
            [str(executable), *args],
            env=environment,
            input=data,
            capture_output=True,
            timeout=10,
        )

        if status is None:
            assert result.returncode != 0, args
        else:
            assert result.returncode == status, (
                args,
                result.returncode,
                result.stderr,
            )

        return result.stdout

    def native(*args, **kwargs):
        return invoke(binary, *args, **kwargs)

    def c(*args, **kwargs):
        return invoke(compatibility, *args, **kwargs)

    def pending():
        return native("--pending").decode().splitlines()

    def current():
        return json.loads(native("--inspect"))

    def paste(*args):
        return native("--paste", *args)

    native("--copy", data=b"Original history")
    original = pending()

    assert len(original) == 1

    def verify(expected=None):
        metadata = current()
        identity = metadata["id"]

        assert pending() == original
        assert identity not in pending()

        assert not (
            store / f".observation-time-{identity}"
        ).exists()

        if expected is not None:
            assert paste() == expected

        return metadata

    print("===== PRIVATE COMPATIBILITY STDIN =====")

    for arguments in (
        ("--private",),
        ("--private", "--clipboard"),
        ("--clipboard", "--private"),
        ("--private", "--copy"),
        ("--copy", "--private"),
        ("--quiet", "--private"),
    ):
        c(*arguments, data=b"Private stdin fixture")

        verify(b"Private stdin fixture")

    print("PASS: Private stdin and option ordering")

    print("===== PRIVATE LOCAL HOST ALIAS =====")

    c(
        "--private",
        "--to", "localhost",
        data=b"Private local alias fixture",
    )

    verify(b"Private local alias fixture")

    print("PASS: Local SSH aliases preserve privacy")

    print("===== PRIVATE FILE CAPTURE =====")

    text = root / "fixture.txt"
    text.write_bytes(b"Private file fixture\n")

    c("--private", str(text))

    verify()

    assert text.read_bytes() in paste()

    c("--private", "--text", str(text))

    verify()

    assert text.read_bytes() in paste()

    binary_file = root / "fixture.bin"
    binary_file.write_bytes(b"\x00\xff\xfe")

    c("--private", "--file", str(binary_file))

    metadata = verify()

    assert metadata["representations"][0][
        "mime_type"
    ] == "text/uri-list"

    assert binary_file.as_uri().encode() in paste()

    c("--private", str(binary_file))

    verify()

    assert binary_file.as_uri().encode() in paste()

    print("PASS: Private framed text capture")
    print("PASS: Private explicit and automatic file references")

    print("===== PRIVATE NATIVE COMMAND CAPTURE =====")

    native(
        "--copy", "--private",
        "--", "/usr/bin/printf",
        "%s", "Private native command",
    )

    verify(b"Private native command")

    native(
        "--copy", "--private",
        "--mime", "application/json",
        "--", "/usr/bin/printf",
        "%s", '{"private":true}',
    )

    verify(b'{"private":true}')

    assert paste(
        "--mime", "application/json"
    ) == b'{"private":true}'

    previous = current()

    native(
        "--copy", "--private",
        "--", "/bin/sh",
        "-c", "printf failed; exit 7",
        status=7,
    )

    assert current() == previous
    assert pending() == original

    print("PASS: Native command privacy")
    print("PASS: Native failed command preserves selection")

    print("===== PRIVATE COMPATIBILITY COMMAND CAPTURE =====")

    c(
        "--private", "--",
        "/usr/bin/printf",
        "%s", "Private compatibility command",
    )

    verify(b"Private compatibility command")

    c(
        "--private", "--",
        "/bin/sh", "-c",
        "printf partial; exit 7",
        status=7,
    )

    verify(b"partial")

    previous = current()

    c(
        "--private", "--",
        "/bin/sh", "-c", "exit 7",
        status=7,
    )

    assert current() == previous
    assert pending() == original

    c("--private", "--", "/usr/bin/true")

    verify(b"")

    print("PASS: Compatibility partial failure remains private")
    print("PASS: Empty success and failed-empty semantics preserved")

    print("===== UNSUPPORTED PRIVACY COMBINATIONS =====")

    previous = current()

    marker = root / "unexpected-execution"

    for arguments in (
        (
            "--private", "--to", "invalid-host",
            "--", "/usr/bin/touch", str(marker),
        ),
        (
            "--private", "--stdout",
            "--", "/usr/bin/touch", str(marker),
        ),
        (
            "--private", "--stdout",
            "--batch", "fixture",
            "--", "/usr/bin/touch", str(marker),
        ),
        (
            "--private", "--private",
            "--", "/usr/bin/touch", str(marker),
        ),
    ):
        c(*arguments, status=None)

        assert not marker.exists()
        assert current() == previous
        assert pending() == original

    print("PASS: Unsupported destinations fail before execution")

    print("===== COMMAND ARGUMENT BOUNDARY =====")

    c(
        "--private", "--",
        "/usr/bin/printf", "%s", "--private",
    )

    verify(b"--private")

    print("PASS: Command arguments are not privacy options")

    print("===== ORDINARY CAPTURE REGRESSION =====")

    c(data=b"Subsequent ordinary publication")

    identities = pending()

    assert len(identities) == 2
    assert identities[0] == original[0]

    assert native(
        "--pending-paste",
        identities[-1],
    ) == b"Subsequent ordinary publication"

    assert policy.read_text() == "CCOR1 67108864 256\n"

    print("PASS: Ordinary capture still enters history")

print("===== LOCAL PRIVACY ACCEPTED =====")
