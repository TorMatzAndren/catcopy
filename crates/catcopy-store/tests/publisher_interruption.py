"""Interrupt actual compiled CatCopy publishers.

Linux x86-64 qualification using parent-owned ptrace.
No production failpoints or modified publisher binaries.

Only synthetic payloads and isolated stores are used.
"""

import ctypes as C
import errno
import hashlib
import json
import os
import signal
import struct
import subprocess
import sys
import tempfile
import time

from pathlib import Path


assert os.uname().machine == "x86_64"

BINARY = str(Path(sys.argv[1]).resolve())

LIBC = C.CDLL(None, use_errno=True)

LIBC.ptrace.argtypes = (
    C.c_uint,
    C.c_int,
    C.c_void_p,
    C.c_void_p,
)

LIBC.ptrace.restype = C.c_long

PTRACE_TRACEME = 0
PTRACE_SYSCALL = 24
PTRACE_SETOPTIONS = 0x4200
PTRACE_GET_SYSCALL_INFO = 0x420E

PTRACE_O_TRACESYSGOOD = 1
PTRACE_O_EXITKILL = 1 << 20

SYSCALL_ENTRY = 1
SYSCALL_EXIT = 2

SYS_FSYNC = 74
SYS_FSETXATTR = 190

CURRENT = ".selection-name-clipboard"
STAGING = ".selection-staging"
PREPARED = ".observation-prepared"
SEQUENCE = ".observation-sequence"
SEQUENCE_STAGING = ".observation-sequence-staging"
TIME_PREPARED = ".observation-time-prepared"

ATTRIBUTE = "user.jarri.catcopy.history"

TRANSIENT = (
    STAGING,
    PREPARED,
    SEQUENCE_STAGING,
    TIME_PREPARED,
)

BASELINE = b"Historical baseline before interruption"

CANDIDATE = (
    b"Actual interrupted Rust publication\x00\xff"
    * 4096
)


def trace(request, pid, address=0, data=0):
    C.set_errno(0)

    result = LIBC.ptrace(
        request,
        pid,
        C.c_void_p(address),
        C.c_void_p(data),
    )

    if result == -1:
        error = C.get_errno()

        if error:
            raise OSError(
                error,
                os.strerror(error),
            )

    return result


def native(root, *arguments, data=b""):
    result = subprocess.run(
        [
            BINARY,
            *arguments,
            "--store",
            str(root),
        ],
        input=data,
        capture_output=True,
        timeout=5,
    )

    assert result.returncode == 0, (
        arguments,
        result.returncode,
        result.stderr,
    )

    return result.stdout


def metadata(root):
    return json.loads(
        native(root, "--inspect")
    )


def pending(root):
    return native(
        root,
        "--pending",
    ).decode().splitlines()


def history_policy(path):
    try:
        return os.getxattr(
            path,
            ATTRIBUTE,
        )

    except OSError as error:
        if error.errno != errno.ENODATA:
            raise

        return None


def wait_child(pid, deadline):
    while True:
        actual, status = os.waitpid(
            pid,
            os.WNOHANG,
        )

        if actual:
            return status

        assert time.monotonic() < deadline, (
            "Traced publisher timed out",
            pid,
        )

        time.sleep(0.0002)


def interrupt(root, arguments, predicate):
    # The actual child consumes a normal stdin file
    # and executes the unmodified release binary.

    with tempfile.TemporaryFile() as source:
        source.write(CANDIDATE)
        source.seek(0)

        pid = os.fork()

        if pid == 0:
            try:
                os.dup2(source.fileno(), 0)

                null = os.open(
                    os.devnull,
                    os.O_WRONLY,
                )

                os.dup2(null, 1)
                os.dup2(null, 2)

                if null > 2:
                    os.close(null)

                trace(PTRACE_TRACEME, 0)

                os.kill(
                    os.getpid(),
                    signal.SIGSTOP,
                )

                os.execv(
                    BINARY,
                    [
                        BINARY,
                        *arguments,
                        "--store",
                        str(root),
                    ],
                )

            except BaseException:
                os._exit(125)

        reaped = False

        deadline = time.monotonic() + 10

        try:
            status = wait_child(
                pid,
                deadline,
            )

            assert os.WIFSTOPPED(status)
            assert os.WSTOPSIG(status) == signal.SIGSTOP

            trace(
                PTRACE_SETOPTIONS,
                pid,
                0,
                PTRACE_O_TRACESYSGOOD
                | PTRACE_O_EXITKILL,
            )

            syscall = None
            deliver = 0

            while True:
                trace(
                    PTRACE_SYSCALL,
                    pid,
                    0,
                    deliver,
                )

                status = wait_child(
                    pid,
                    deadline,
                )

                deliver = 0

                if (
                    os.WIFEXITED(status)
                    or os.WIFSIGNALED(status)
                ):
                    reaped = True

                    raise AssertionError(
                        (
                            "Publisher exited before boundary",
                            status,
                        )
                    )

                assert os.WIFSTOPPED(status)

                stopped = os.WSTOPSIG(status)

                if stopped == (
                    signal.SIGTRAP | 0x80
                ):
                    info = C.create_string_buffer(128)

                    size = trace(
                        PTRACE_GET_SYSCALL_INFO,
                        pid,
                        C.sizeof(info),
                        C.addressof(info),
                    )

                    assert size >= 24

                    operation = info.raw[0]

                    if operation == SYSCALL_ENTRY:
                        assert size >= 32

                        syscall = struct.unpack_from(
                            "=Q",
                            info.raw,
                            24,
                        )[0]

                    elif operation == SYSCALL_EXIT:
                        assert size >= 33

                        returned = struct.unpack_from(
                            "=q",
                            info.raw,
                            24,
                        )[0]

                        failed = bool(
                            info.raw[32]
                        )

                        if (
                            not failed
                            and predicate(
                                syscall,
                                returned,
                            )
                        ):
                            os.kill(
                                pid,
                                signal.SIGKILL,
                            )

                            _, status = os.waitpid(
                                pid,
                                0,
                            )

                            reaped = True

                            assert os.WIFSIGNALED(
                                status
                            )

                            assert os.WTERMSIG(
                                status
                            ) == signal.SIGKILL

                            return

                elif stopped != signal.SIGTRAP:
                    deliver = stopped

        finally:
            if not reaped:
                try:
                    os.kill(
                        pid,
                        signal.SIGKILL,
                    )
                except ProcessLookupError:
                    pass

                os.waitpid(pid, 0)


def run_case(parent, boundary, private=False):
    with tempfile.TemporaryDirectory(
        prefix="publisher-interruption-",
        dir=parent,
    ) as directory:

        root = Path(directory)
        root.chmod(0o700)

        policy = root / ".observation-policy"

        policy.write_bytes(
            b"CCOR1 67108864 128\n"
        )

        policy.chmod(0o600)

        native(
            root,
            "--copy",
            data=BASELINE,
        )

        baseline = metadata(root)["id"]

        assert pending(root) == [baseline]

        original_inode = (
            root / CURRENT
        ).stat().st_ino

        original_sequence = int(
            (root / SEQUENCE).read_text()
        )

        original_chronology = (
            root / f".observation-time-{baseline}"
        ).read_bytes()

        assert original_sequence == 1

        def exists(name):
            return (root / name).exists()

        def committed():
            return (
                (root / CURRENT).stat().st_ino
                != original_inode
            )

        def promoted_time():
            return any(
                path.name
                != f".observation-time-{baseline}"
                and path.name != TIME_PREPARED
                for path in root.glob(
                    ".observation-time-*"
                )
            )

        def promoted_payload():
            return any(
                path.name
                != f".observation-pending-{baseline}"
                for path in root.glob(
                    ".observation-pending-*"
                )
            )

        def reached(syscall, returned):
            if boundary == "anonymous":
                return (
                    syscall == SYS_FSYNC
                    and not exists(STAGING)
                    and not committed()
                )

            if boundary == "private-attribute":
                return (
                    syscall == SYS_FSETXATTR
                    and not exists(STAGING)
                    and not committed()
                )

            if boundary == "staging":
                return exists(STAGING)

            if boundary == "sequence-staging":
                return exists(SEQUENCE_STAGING)

            if boundary == "sequence-reserved":
                return (
                    int(
                        (root / SEQUENCE).read_text()
                    ) > original_sequence
                    and not exists(TIME_PREPARED)
                )

            if boundary == "chronology-prepared":
                return (
                    exists(TIME_PREPARED)
                    and not exists(PREPARED)
                )

            if boundary == "prepared":
                return (
                    exists(PREPARED)
                    and not committed()
                )

            if boundary == "committed":
                return committed()

            if boundary == "chronology-promoted":
                return (
                    committed()
                    and promoted_time()
                    and exists(PREPARED)
                )

            if boundary == "promoted":
                return (
                    committed()
                    and promoted_payload()
                    and not exists(PREPARED)
                )

            raise AssertionError(boundary)

        arguments = [
            "--copy",
            "--mime",
            "application/octet-stream",
        ]

        if private:
            arguments.append("--private")

        interrupt(
            root,
            arguments,
            reached,
        )

        # Inspect the real interrupted namespace
        # before invoking any recovery operation.

        committed_before_recovery = committed()

        expected_commit = boundary in (
            "committed",
            "chronology-promoted",
            "promoted",
        )

        assert (
            committed_before_recovery
            == expected_commit
        )

        print(
            "SIGKILL:",
            boundary,
            "private" if private else "ordinary",
            "namespace:",
            sorted(
                path.name
                for path in root.iterdir()
            ),
        )

        if private and expected_commit:
            assert history_policy(
                root / CURRENT
            ) == b"exclude"

        # Actual native enumeration performs the
        # real Rust recovery operation.

        recovered = pending(root)

        for name in TRANSIENT:
            assert not exists(name), name

        expected_content = (
            CANDIDATE
            if expected_commit
            else BASELINE
        )

        assert native(
            root,
            "--paste",
        ) == expected_content

        current = metadata(root)["id"]

        if expected_commit:
            assert current != baseline
        else:
            assert current == baseline

        if expected_commit and not private:
            assert recovered == [
                baseline,
                current,
            ]

            assert native(
                root,
                "--pending-paste",
                current,
            ) == CANDIDATE

            chronology = json.loads(
                native(
                    root,
                    "--pending-inspect",
                    current,
                )
            )

            assert (
                chronology["publication_sequence"]
                > original_sequence
            )

            assert (
                chronology["published_unix_seconds"]
                > 0
            )

            assert (
                0
                <= chronology["published_nanoseconds"]
                < 1_000_000_000
            )

            assert os.path.samefile(
                root / CURRENT,
                root / (
                    f".observation-pending-{current}"
                ),
            )

        else:
            assert recovered == [baseline]

        assert native(
            root,
            "--pending-paste",
            baseline,
        ) == BASELINE

        assert (
            root / f".observation-time-{baseline}"
        ).read_bytes() == original_chronology

        if private:
            assert int(
                (root / SEQUENCE).read_text()
            ) == original_sequence

            if expected_commit:
                assert history_policy(
                    root / CURRENT
                ) == b"exclude"

                assert not (
                    root / f".observation-time-{current}"
                ).exists()

        # Recovery is idempotent and subsequent
        # ordinary publication remains operational.

        assert pending(root) == recovered

        sequence_after_recovery = int(
            (root / SEQUENCE).read_text()
        )

        native(
            root,
            "--copy",
            data=b"Publication after recovery",
        )

        following = metadata(root)["id"]

        assert pending(root) == (
            recovered + [following]
        )

        following_metadata = json.loads(
            native(
                root,
                "--pending-inspect",
                following,
            )
        )

        assert (
            following_metadata[
                "publication_sequence"
            ] > sequence_after_recovery
        )

        assert history_policy(
            root / CURRENT
        ) is None

        for identity in pending(root):
            native(
                root,
                "--acknowledge",
                identity,
            )

        assert pending(root) == []

        assert native(
            root,
            "--paste",
        ) == b"Publication after recovery"

        assert not list(
            root.glob(".observation-time-*")
        )

        assert (
            root / CURRENT
        ).stat().st_nlink == 1

        print(
            "PASS:",
            boundary,
            "private" if private else "ordinary",
            "committed"
            if expected_commit
            else "not committed",
        )


ordinary_boundaries = (
    "anonymous",
    "staging",
    "sequence-staging",
    "sequence-reserved",
    "chronology-prepared",
    "prepared",
    "committed",
    "chronology-promoted",
    "promoted",
)

private_boundaries = (
    "anonymous",
    "private-attribute",
    "staging",
    "committed",
)

print(
    "Candidate payload bytes:",
    len(CANDIDATE),
)

print(
    "Candidate SHA-256:",
    hashlib.sha256(CANDIDATE).hexdigest(),
)

count = 0

for parent in (
    Path(f"/run/user/{os.getuid()}"),
    Path.home(),
):
    print()
    print("===== INTERRUPTION FILESYSTEM:", parent, "=====")

    for boundary in ordinary_boundaries:
        run_case(parent, boundary)
        count += 1

    for boundary in private_boundaries:
        run_case(
            parent,
            boundary,
            private=True,
        )

        count += 1

assert count == 26

print()
print("Actual publisher interruptions:", count)
print("PASS: Real Rust recovery at every tested boundary")
print("PASS: Chronology and sequence recovery")
print("PASS: Private publication exclusion after interruption")
print("PASS: Previous historical evidence preserved")
print("PASS: Subsequent ordinary publication and acknowledgement")
print("===== ACTUAL PUBLISHER INTERRUPTION ACCEPTED =====")
