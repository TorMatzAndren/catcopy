"""Isolated native CatCopy / ClipboardBytes / Register acceptance.

Uses actual retained native publications and actual
Register transactions.

This fixture is not a production consumer.
"""

import hashlib
import json
import os
import subprocess
import signal
import sys

from pathlib import Path

binary, store, cb, register, register_root = sys.argv[1:]

sys.path.insert(0, cb)

from PyQt6.QtCore import QByteArray, QMimeData
from clipboard_payload import ClipboardPayloadReader


environment = dict(os.environ)

environment["CATCOPY_STORE"] = store
environment["JARRI_CLIPBOARD_REGISTER_ROOT"] = register_root

reader = ClipboardPayloadReader()


def native(*arguments, data=b"", success=True):
    process = subprocess.run(
        [binary, *arguments],
        input=data,
        capture_output=True,
        env=environment,
        timeout=10,
    )

    if success:
        assert process.returncode == 0, (
            arguments,
            process.returncode,
            process.stderr,
        )
    else:
        assert process.returncode != 0

    return process.stdout


def registry(*arguments, data=b""):
    return subprocess.run(
        [
            sys.executable,
            "-B",
            str(Path(register) / "clipboard_register.py"),
            "--root",
            register_root,
            *arguments,
        ],
        input=data,
        capture_output=True,
        env=environment,
        check=True,
        timeout=10,
    ).stdout


def pending():
    return native(
        "--pending"
    ).decode("ascii").splitlines()


def publish(content, media=None):
    arguments = ["--copy"]

    if media is not None:
        arguments.extend(["--mime", media])

    native(
        *arguments,
        data=content,
    )

    return json.loads(
        native("--inspect")
    )["id"]


class CapturedClipboard:
    """Immutable synthetic clipboard view.

    Reuses the existing ClipboardBytes reader,
    without reading the live graphical clipboard.
    """

    def __init__(self, content, media):
        self.data = QMimeData()

        if media == "application/octet-stream":
            try:
                text = content.decode("utf-8")
            except UnicodeDecodeError:
                self.data.setData(
                    media,
                    QByteArray(content),
                )
            else:
                if "\x00" not in text:
                    self.data.setText(text)
                else:
                    self.data.setData(
                        media,
                        QByteArray(content),
                    )

        elif media.startswith("text/plain"):
            self.data.setText(
                content.decode("utf-8")
            )

        else:
            self.data.setData(
                media,
                QByteArray(content),
            )

    def mimeData(self):
        return self.data


def verify(content, metadata):
    assert len(content) == metadata["byte_count"], (
        "Publication byte count mismatch"
    )

    assert hashlib.sha256(
        content
    ).hexdigest() == metadata["sha256"], (
        "Publication SHA-256 mismatch"
    )


def deliver(identity, acknowledge=True):
    metadata = json.loads(
        native(
            "--pending-inspect",
            identity,
        )
    )

    assert metadata["id"] == identity

    representation = metadata["representations"][0]

    media = representation["mime_type"]

    content = native(
        "--pending-paste",
        identity,
        "--mime",
        media,
    )

    verify(content, representation)

    observation = reader.read_observation(
        CapturedClipboard(content, media)
    )

    payload = observation.payload

    # This first fixture handles exact UTF-8 text.
    # Do not silently substitute reconstructed bytes.
    assert observation.content_bytes == content, (
        "Classifier transformed captured bytes"
    )

    arguments = [
        "ingest",
        "--provider",
        "ClipboardBytes",
        "--publication-id",
        identity,
        "--kind",
        payload.kind,
    ]

    if payload.mime_type:
        arguments.extend([
            "--mime-type",
            payload.mime_type,
        ])

    if payload.subtype:
        arguments.extend([
            "--subtype",
            payload.subtype,
        ])

    if observation.repository_root:
        arguments.extend([
            "--repository-root",
            observation.repository_root,
        ])

    if observation.repository_name:
        arguments.extend([
            "--repository-name",
            observation.repository_name,
        ])

    receipt = json.loads(
        registry(
            *arguments,
            data=content,
        )
    )

    assert receipt["publication_id"] == identity
    assert receipt["content_sha256"] == representation["sha256"]
    assert receipt["byte_count"] == len(content)

    if acknowledge:
        native(
            "--acknowledge",
            identity,
        )

    return receipt


# Dedicated child mode exercises actual consumer
# termination after receipt verification but before
# acknowledgement.
if interrupted_id := os.environ.get(
    "CATCOPY_TEST_INTERRUPT_AFTER_INGEST"
):
    receipt = deliver(
        interrupted_id,
        acknowledge=False,
    )

    print(json.dumps(receipt), flush=True)

    os.kill(os.getpid(), signal.SIGKILL)

    raise AssertionError("SIGKILL unexpectedly returned")


print("===== RAPID NATIVE PUBLICATIONS =====")

expected = {}

for index in range(32):
    content = (
        f"Native engineering observation {index}\n"
    ).encode()

    identity = publish(content)

    expected[identity] = content

assert set(pending()) == set(expected)

native("--clear")

assert set(pending()) == set(expected)

print("PASS: 32 native publications retained without consumer")
print("PASS: Clipboard clearing preserves delivery evidence")


print("===== ACTUAL CLASSIFICATION AND INGESTION =====")

receipts = []

for identity in expected:
    receipt = deliver(identity)

    receipts.append(receipt)

    assert not receipt["publication_replayed"]

    retrieved = registry(
        "payload",
        str(receipt["observation_id"]),
    )

    assert retrieved == expected[identity]

assert not pending()

assert len({
    item["observation_id"]
    for item in receipts
}) == 32

print("PASS: Existing ClipboardBytes classification reused")
print("PASS: Exact content ingested into actual Register")
print("PASS: All 32 observations independently retrievable")
print("PASS: Acknowledged evidence released")


print("===== IDENTICAL INTENTIONAL PUBLICATIONS =====")

content = b"Identical deliberate engineering observation\n"

first = publish(content)
second = publish(content)

assert first != second

first_receipt = deliver(first)
second_receipt = deliver(second)

assert (
    first_receipt["observation_id"]
    != second_receipt["observation_id"]
)

assert (
    first_receipt["content_sha256"]
    == second_receipt["content_sha256"]
)

print("PASS: Identical intentional copies create distinct observations")
print("PASS: Register deduplicates content independently")


print("===== INTERRUPTED DELIVERY AFTER COMMIT =====")

identity = publish(
    b"Register commit interruption fixture\n"
)

child_environment = dict(environment)

child_environment[
    "CATCOPY_TEST_INTERRUPT_AFTER_INGEST"
] = identity

interrupted = subprocess.run(
    [
        sys.executable,
        "-B",
        __file__,
        *sys.argv[1:],
    ],
    env=child_environment,
    capture_output=True,
    timeout=15,
)

assert interrupted.returncode == -signal.SIGKILL, (
    interrupted.returncode,
    interrupted.stderr,
)

original = json.loads(interrupted.stdout)

assert original["publication_id"] == identity
assert not original["publication_replayed"]

print("PASS: Consumer terminated by SIGKILL after verified Register commit")

assert identity in pending()

# Perform a later delivery attempt with the same
# retained identity and a new Register CLI process.
retry = deliver(
    identity,
    acknowledge=True,
)

assert retry["publication_replayed"]

assert (
    original["observation_id"]
    == retry["observation_id"]
)

assert (
    original["observed_at_utc"]
    == retry["observed_at_utc"]
)

assert identity not in pending()

print("PASS: Committed but unacknowledged evidence retained")
print("PASS: Retry preserves canonical historical identity")
print("PASS: Successful retry releases pending evidence")


print("===== INTEGRITY FAILURE CONTAINMENT =====")

identity = publish(
    b"Integrity verification fixture\n"
)

metadata = json.loads(
    native(
        "--pending-inspect",
        identity,
    )
)["representations"][0]

content = native(
    "--pending-paste",
    identity,
)

try:
    verify(
        b"X" + content[1:],
        metadata,
    )
except AssertionError:
    pass
else:
    raise AssertionError(
        "Corrupted bytes accepted"
    )

assert identity in pending()

deliver(identity)

print("PASS: Modified content rejected by consumer verification")
print("PASS: Unacknowledged evidence remains recoverable")


print("===== VERIFY CANONICAL OBSERVATION TOTAL =====")

recent = json.loads(
    registry(
        "recent",
        "--limit",
        "100",
    )
)

assert len(recent) == 36, len(recent)
assert not pending()

print("Canonical observations:", len(recent))
print("Pending observations:", len(pending()))

print("===== END-TO-END REGISTER DELIVERY ACCEPTED =====")
