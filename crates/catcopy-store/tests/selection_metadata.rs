use catcopy_core::{MediaType, PayloadKind, inspect_stream};

use catcopy_store::StoreDirectory;

use std::fs;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

fn mime(value: &str) -> MediaType {
    value.parse().unwrap()
}

#[test]
fn untyped_metadata() {
    let (_directory, store) = fixture();

    let published = store
        .copy_selection("clipboard", &b"original bytes"[..], PayloadKind::Bytes)
        .unwrap();

    let observed = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .metadata();

    assert_eq!(published.id, observed.id);
    assert_eq!(observed.representations.len(), 1);

    assert_eq!(
        observed.representations[0].media_type,
        "application/octet-stream"
    );

    assert_eq!(observed.representations[0].integrity, published.integrity);
}

#[test]
fn typed_metadata() {
    let (_directory, store) = fixture();

    let payload = "Jarri — Åäö".as_bytes();

    let published = store
        .copy_typed_selection(
            "clipboard",
            payload,
            PayloadKind::Text,
            &mime("text/plain; charset=UTF-8"),
        )
        .unwrap();

    let observed = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .metadata();

    assert_eq!(published.id, observed.id);

    assert_eq!(
        observed.representations[0].media_type,
        "text/plain; charset=UTF-8"
    );

    assert_eq!(
        observed.representations[0].integrity,
        inspect_stream(payload).unwrap()
    );
}

#[test]
fn ordered_bundle_metadata() {
    let (_directory, store) = fixture();

    let published = store
        .copy_bundle(
            "clipboard",
            vec![
                (mime("text/plain"), &b"Jarri"[..]),
                (mime("text/html"), &b"<b>Jarri</b>"[..]),
            ],
        )
        .unwrap();

    let observed = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .metadata();

    assert_eq!(observed.id, published.id);
    assert_eq!(observed.representations.len(), 2);

    for (metadata, entry) in observed.representations.iter().zip(published.entries()) {
        assert_eq!(
            metadata.media_type,
            entry.representation.media_type.as_str()
        );

        assert_eq!(metadata.integrity, entry.representation.integrity);
    }
}

#[test]
fn repeated_content_has_independent_selection_identity() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    let second = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    assert_ne!(first.id, second.id);
    assert_eq!(first.integrity, second.integrity);
}

#[test]
fn inspection_preserves_snapshot_identity() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    let second = store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(snapshot.metadata().id, first.id);

    assert_ne!(snapshot.metadata().id, second.id);

    let mut recovered = Vec::new();

    snapshot.paste(None, &mut recovered).unwrap();

    assert_eq!(recovered, b"original");
}

#[test]
fn inspection_does_not_claim_fresh_integrity() {
    let (directory, store) = fixture();

    let published = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let mut bytes = fs::read(&path).unwrap();

    bytes[64] ^= 0xff;

    fs::write(&path, bytes).unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(
        snapshot.metadata().representations[0].integrity,
        published.integrity
    );

    let mut recovered = Vec::new();

    snapshot.paste(None, &mut recovered).unwrap();

    assert_ne!(inspect_stream(&recovered[..]).unwrap(), published.integrity);
}
