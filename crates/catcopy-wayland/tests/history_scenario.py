"""Scenario executed inside the isolated Wayland fixture."""

import json
import sqlite3

from contextlib import closing

from test_native_privacy import NativePrivacyIntegrationTests


deadline = time.monotonic() + 5

while not socket.is_socket():
    assert compositor.poll() is None
    assert time.monotonic() < deadline
    time.sleep(0.02)

acceptance = NativePrivacyIntegrationTests(
    "test_native_privacy_through_actual_consumer"
)

try:
    acceptance.setUp()

    fixture = acceptance.fixture

    env["CATCOPY_STORE"] = str(fixture.store)

    print("Isolated native store:", fixture.store)
    print("Isolated Register:", fixture.register_root)

    assert fixture.store.is_relative_to(fixture.root)
    assert fixture.register_root.is_relative_to(fixture.root)

    assert not acceptance.database().exists()

    def cc(*arguments, data=b""):
        return fixture.native(
            *arguments,
            data=data,
        )

    def verify(identity, payload):
        assert acceptance.identity() == identity
        assert cc("--paste") == payload

    def graphical_exact(payload):
        deadline = time.monotonic() + 5

        while True:
            try:
                if paste(
                    "application/octet-stream"
                ) == payload:
                    return

            except (
                subprocess.CalledProcessError,
                subprocess.TimeoutExpired,
            ):
                pass

            assert time.monotonic() < deadline

            time.sleep(0.02)

    def verify_exclusion():
        selection = (
            fixture.store
            / ".selection-name-clipboard"
        )

        assert os.getxattr(
            selection,
            "user.jarri.catcopy.history",
        ) == b"exclude"

    def expect_import(payload, private):
        line = event(
            lambda line: line.startswith(b"imported "),
            timeout=10,
        )

        identity = line.split()[1].decode()

        verify(identity, payload)

        acceptance.remember(
            identity,
            payload,
            private,
        )

        if private:
            verify_exclusion()

        return identity

    def publish_native(payload, private):
        identity = acceptance.publish(
            payload,
            private=private,
            media="application/octet-stream",
        )

        event(
            lambda line: line ==
                f"published {identity}".encode(),
            timeout=10,
        )

        event(
            lambda line: line ==
                b"graphical echo suppressed",
            timeout=10,
        )

        graphical_exact(payload)

        verify(identity, payload)

        if private:
            verify_exclusion()

        return identity

    def audit():
        acceptance.audit()

        assert observer.poll() is None

    print("===== EXISTING GRAPHICAL STARTUP OFFER =====")

    startup = b"Excluded graphical startup content"

    owner = copy(
        startup,
        "application/octet-stream",
    )

    graphical_exact(startup)

    assert owner.poll() is None

    with diagnostics.open("wb") as output:
        observer = start(
            [adapter, "--sync"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=output,
            bufsize=0,
        )

    event(lambda line: line == b"ready")

    startup_id = expect_import(
        startup,
        private=True,
    )

    assert fixture.reader.pending() == []

    acceptance.consumer.start()

    acceptance.wait(
        acceptance.quiescent
    )

    acceptance.pause(200)

    assert acceptance.results == []
    assert acceptance.faults == []

    print("PASS: Startup acquisition is historically excluded")

    print("===== ORDINARY GRAPHICAL DELIVERY =====")

    ordinary = b"Actual Wayland historical fixture"

    owner = copy(
        ordinary,
        "application/octet-stream",
    )

    first_id = expect_import(
        ordinary,
        private=False,
    )

    assert first_id != startup_id

    audit()

    assert owner.poll() is None

    print("PASS: Actual graphical copy reaches Register")

    print("===== IDENTICAL ORDINARY GRAPHICAL DELIVERY =====")

    owner = copy(
        ordinary,
        "application/octet-stream",
    )

    second_id = expect_import(
        ordinary,
        private=False,
    )

    assert first_id != second_id

    audit()

    assert owner.poll() is None

    print("PASS: Identical copies retain distinct historical receipts")

    print("===== PRIVATE NATIVE DELIVERY BOUNDARY =====")

    private = b"Private-only native Wayland fixture"

    private_id = publish_native(
        private,
        private=True,
    )

    assert paste(
        "application/x-kde-passwordManagerHint"
    ) == b"secret"

    assert paste(
        "application/x-jarri-catcopy-private"
    ) == b"exclude"

    audit()

    print("PASS: Private native content remains absent from Register")

    print("===== MIXED EXTERNAL PRIVATE OFFER =====")

    external_store = root / "external-private-store"
    external_store.mkdir(mode=0o700)

    external_env = dict(env)

    external_env["CATCOPY_STORE"] = str(external_store)

    external = b"External private-only Wayland fixture"

    subprocess.run(
        [
            native,
            "--copy",
            "--private",
            "--mime", "application/octet-stream",
        ],
        input=external,
        env=external_env,
        capture_output=True,
        timeout=5,
        check=True,
    )

    with (
        root / "external-provider.log"
    ).open("wb") as output:

        external_provider = subprocess.Popen(
            [adapter, "--provide"],
            env=external_env,
            stdin=subprocess.DEVNULL,
            stdout=output,
            stderr=output,
            start_new_session=True,
        )

        processes.append(external_provider)

    external_id = expect_import(
        external,
        private=True,
    )

    assert external_id != private_id

    assert external_provider.poll() is None

    assert [
        item["mime_type"]
        for item in acceptance.metadata()[
            "representations"
        ]
    ] == ["application/octet-stream"]

    audit()

    print("PASS: Mixed external private content remains absent from Register")

    print("===== DELIBERATE ORDINARY REPUBLICATION =====")

    owner = copy(
        external,
        "application/octet-stream",
    )

    ordinary_id = expect_import(
        external,
        private=False,
    )

    assert ordinary_id != external_id

    audit()

    assert owner.poll() is None

    print("PASS: Later ordinary copy of private bytes reaches Register")

    print("===== ORDINARY NATIVE SYNCHRONIZATION =====")

    final = b"Ordinary native synchronized history"

    final_id = publish_native(
        final,
        private=False,
    )

    audit()

    print("PASS: Native graphical synchronization creates one receipt")

    print("===== FINAL HISTORICAL AUDIT =====")

    assert len(acceptance.expected) == 4
    assert len(acceptance.excluded) == 3

    audit()

    sequences = []
    observation_ids = []
    expected_provenance = {}

    for result in acceptance.results:
        receipt = result.receipt

        provenance = receipt[
            "publication_provenance"
        ]

        media = provenance[
            "representation_mime_type"
        ]

        sequence = int(
            provenance["publication_sequence"]
        )

        seconds = int(
            provenance["published_unix_seconds"]
        )

        nanoseconds = int(
            provenance["published_nanoseconds"]
        )

        assert media == "application/octet-stream"
        assert sequence > 0
        assert seconds > 0
        assert 0 <= nanoseconds < 1000000000

        assert receipt["publication_replayed"] is False

        sequences.append(sequence)

        observation_ids.append(
            receipt["observation_id"]
        )

        expected_provenance[
            result.publication_id
        ] = (
            media,
            sequence,
            seconds,
            nanoseconds,
        )

        print(
            "Receipt:",
            result.publication_id,
            "sequence=", sequence,
            "observation=", receipt["observation_id"],
        )

    assert sequences == sorted(set(sequences))

    assert observation_ids == sorted(
        set(observation_ids)
    )

    assert [
        result.publication_id
        for result in acceptance.results
    ] == list(acceptance.expected)

    with closing(
        sqlite3.connect(acceptance.database())
    ) as connection:

        rows = connection.execute(
            """
            SELECT
                publication_id,
                representation_mime_type,
                publication_sequence,
                published_unix_seconds,
                published_nanoseconds
            FROM publication_provenance
            """
        ).fetchall()

        actual = {
            row[0]: (
                row[1],
                int(row[2]),
                int(row[3]),
                int(row[4]),
            )
            for row in rows
        }

        assert actual == expected_provenance

        observations = connection.execute(
            "SELECT COUNT(*) FROM observations"
        ).fetchone()[0]

        objects = connection.execute(
            "SELECT COUNT(*) FROM content_objects"
        ).fetchone()[0]

        assert observations == 4
        assert objects == 3

        print("Historical observations:", observations)
        print("Unique retained content objects:", objects)

        assert connection.execute(
            "PRAGMA integrity_check"
        ).fetchall() == [("ok",)]

        assert connection.execute(
            "PRAGMA foreign_key_check"
        ).fetchall() == []

    assert fixture.reader.pending() == []

    verify(final_id, final)

    print("PASS: Durable receipts match stored provenance")
    print("PASS: Publication chronology preserved")
    print("PASS: No duplicate historical receipts")
    print("PASS: Pending native observations acknowledged")
    print("PASS: SQLite integrity and foreign keys verified")

    print("===== CONSUMER IDLE FOOTPRINT =====")

    acceptance.pause(200)

    assert acceptance.quiescent()

    watcher_pid = acceptance.consumer._watch.processId()

    assert watcher_pid > 0

    def footprint(pid, label):
        proc = Path("/proc") / str(pid)

        status = dict(
            line.split(":", 1)
            for line in (
                proc / "status"
            ).read_text().splitlines()
            if ":" in line
        )

        print(label)
        print("Threads:", status["Threads"].strip())
        print("RSS:", status["VmRSS"].strip())

        for line in (
            proc / "smaps_rollup"
        ).read_text().splitlines():

            if line.startswith((
                "Pss:",
                "Private_Dirty:",
            )):
                print(line)

    footprint(
        os.getpid(),
        "Python acceptance process with NativeConsumer:",
    )

    footprint(
        watcher_pid,
        "Native subscription watcher:",
    )

    footprint(
        observer.pid,
        "Unified Wayland adapter:",
    )

    acceptance.consumer.close()

    assert not (
        Path("/proc") / str(watcher_pid)
    ).exists()

    print("PASS: Consumer shutdown releases owned watcher")

    print("===== WAYLAND-TO-REGISTER ACCEPTED =====")

finally:
    # Stop the consumer before releasing native storage.
    consumer = getattr(
        acceptance,
        "consumer",
        None,
    )

    if consumer is not None:
        consumer.close()

    if observer is not None:
        terminate(observer)
        processes.remove(observer)

    acceptance.doCleanups()
