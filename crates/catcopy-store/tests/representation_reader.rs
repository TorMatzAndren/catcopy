use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn single_representation_exact_bytes() {
    let (_directory, store) = fixture();

    let payload = b"\0native representation\xff\n";

    store
        .copy_selection("clipboard", &payload[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    assert_eq!(reader.len(), payload.len() as u64);
    assert_eq!(reader.position(), 0);

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, payload);
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn positional_reads_exclude_native_headers() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"abcdefghij"[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    let mut output = [0_u8; 64];

    let count = reader.read_at(&mut output, 7).unwrap();

    assert_eq!(count, 3);
    assert_eq!(&output[..count], b"hij");

    assert_eq!(reader.position(), 0);

    assert_eq!(reader.read_at(&mut output, 10).unwrap(), 0,);

    assert_eq!(reader.read_at(&mut output, u64::MAX).unwrap(), 0,);

    let mut prefix = [0_u8; 3];

    reader.read_exact(&mut prefix).unwrap();

    assert_eq!(&prefix, b"abc");
    assert_eq!(reader.position(), 3);
}

#[test]
fn cloned_readers_have_independent_positions() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"abcdefghij"[..], PayloadKind::Bytes)
        .unwrap();

    let mut first = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    let mut prefix = [0_u8; 3];

    first.read_exact(&mut prefix).unwrap();

    let mut second = first.try_clone().unwrap();

    let mut next = [0_u8; 2];

    first.read_exact(&mut next).unwrap();

    assert_eq!(&next, b"de");
    assert_eq!(first.position(), 5);
    assert_eq!(second.position(), 3);

    let mut output = Vec::new();

    second.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"defghij");
    assert_eq!(first.position(), 5);
}

#[test]
fn bundle_representation_extent_is_exact() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                ("text/plain".parse().unwrap(), &b"plain text"[..]),
                ("text/html".parse().unwrap(), &b"<b>HTML</b>"[..]),
                (
                    "application/octet-stream".parse().unwrap(),
                    &b"\0\xff\xfe"[..],
                ),
            ],
        )
        .unwrap();

    for (mime, expected) in [
        ("text/plain", &b"plain text"[..]),
        ("text/html", &b"<b>HTML</b>"[..]),
        ("application/octet-stream", &b"\0\xff\xfe"[..]),
    ] {
        let media: MediaType = mime.parse().unwrap();

        let reader = store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .into_representation_reader(Some(&media))
            .unwrap();

        let mut output = [0_u8; 128];

        let count = reader.read_at(&mut output, 0).unwrap();

        assert_eq!(count, expected.len());

        assert_eq!(&output[..count], expected,);

        assert_eq!(
            reader.read_at(&mut output, expected.len() as u64,).unwrap(),
            0,
        );
    }
}

#[test]
fn default_bundle_representation_preserved() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                ("text/html".parse().unwrap(), &b"<b>first</b>"[..]),
                ("text/plain".parse().unwrap(), &b"second"[..]),
            ],
        )
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"<b>first</b>");
}

#[test]
fn invalid_mime_preserves_selection() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_selection("clipboard", &b"fixture"[..], PayloadKind::Bytes)
        .unwrap();

    let media: MediaType = "image/png".parse().unwrap();

    let result = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(Some(&media));

    assert!(result.is_err());

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        publication.id,
    );

    store
        .copy_bundle(
            "clipboard",
            vec![("text/plain".parse().unwrap(), &b"bundle"[..])],
        )
        .unwrap();

    assert!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .into_representation_reader(Some(&media))
            .is_err()
    );
}

#[test]
fn reader_survives_replacement_and_clear() {
    let (_directory, store) = fixture();

    store
        .copy_selection(
            "clipboard",
            &b"original publication"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    store
        .copy_selection(
            "clipboard",
            &b"replacement publication"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    store.clear_selection("clipboard").unwrap();

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"original publication");
}

#[test]
fn reader_survives_history_acknowledgement() {
    let (directory, store) = fixture();

    let policy = directory.path().join(".observation-policy");

    fs::write(&policy, b"CCOR1 1048576 128\n").unwrap();

    fs::set_permissions(&policy, fs::Permissions::from_mode(0o600)).unwrap();

    let publication = store
        .copy_selection(
            "clipboard",
            &b"historical publication"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    let mut reader = store
        .open_pending_observation(publication.id)
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    store.clear_selection("clipboard").unwrap();

    assert!(store.acknowledge_observation(publication.id).unwrap());

    assert!(store.pending_observations().unwrap().is_empty());

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"historical publication");
}

#[test]
fn private_reader_does_not_create_history() {
    let (directory, store) = fixture();

    let policy = directory.path().join(".observation-policy");

    fs::write(&policy, b"CCOR1 1048576 128\n").unwrap();

    fs::set_permissions(&policy, fs::Permissions::from_mode(0o600)).unwrap();

    store
        .copy_selection_with_history(
            "clipboard",
            &b"synthetic private data"[..],
            PayloadKind::Bytes,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.history_policy().unwrap(), HistoryPolicy::Exclude,);

    let mut reader = snapshot.into_representation_reader(None).unwrap();

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"synthetic private data");

    assert!(store.pending_observations().unwrap().is_empty());
}

#[test]
fn empty_representation_has_clean_eof() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b""[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    assert!(reader.is_empty());

    assert_eq!(reader.read(&mut [0_u8; 32]).unwrap(), 0,);
}

#[test]
fn large_payload_streams_in_bounded_chunks() {
    let (_directory, store) = fixture();

    let payload: Vec<u8> = (0..256_u32)
        .map(|value| value as u8)
        .collect::<Vec<_>>()
        .repeat(65536);

    store
        .copy_selection("clipboard", payload.as_slice(), PayloadKind::Bytes)
        .unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap();

    let mut buffer = [0_u8; 65536];

    let mut offset = 0;

    loop {
        let count = reader.read(&mut buffer).unwrap();

        if count == 0 {
            break;
        }

        assert_eq!(&buffer[..count], &payload[offset..offset + count],);

        offset += count;
    }

    assert_eq!(offset, 16 * 1024 * 1024);
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn bundle_reader_survives_selection_replacement() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                ("text/plain".parse().unwrap(), &b"original text"[..]),
                ("text/html".parse().unwrap(), &b"<b>original</b>"[..]),
            ],
        )
        .unwrap();

    let media: MediaType = "text/html".parse().unwrap();

    let mut reader = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(Some(&media))
        .unwrap();

    store
        .copy_selection("clipboard", &b"new selection"[..], PayloadKind::Bytes)
        .unwrap();

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"<b>original</b>");
}
