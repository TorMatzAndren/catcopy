use catcopy_core::{MediaType, PayloadKind};

use catcopy_store::StoreDirectory;

use std::fs;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn matching_identity_is_retrievable() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .require_id(publication.id)
        .unwrap();

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"original");
}

#[test]
fn replaced_identity_is_refused() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .require_id(first.id)
            .is_err()
    );
}

#[test]
fn repeated_identical_content_has_distinct_identity() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    let second = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(first.integrity, second.integrity);

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), second.id);

    assert!(snapshot.require_id(first.id).is_err());
}

#[test]
fn validated_snapshot_survives_replacement() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .require_id(first.id)
        .unwrap();

    store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes)
        .unwrap();

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"original");
}

#[test]
fn bundle_identity_and_representation_are_independent() {
    let (_directory, store) = fixture();

    let plain: MediaType = "text/plain".parse().unwrap();

    let html: MediaType = "text/html".parse().unwrap();

    let index = store
        .copy_bundle(
            "clipboard",
            vec![(plain, &b"Jarri"[..]), (html.clone(), &b"<b>Jarri</b>"[..])],
        )
        .unwrap();

    let snapshot = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .require_id(index.id)
        .unwrap();

    let mut output = Vec::new();

    snapshot.paste(Some(&html), &mut output).unwrap();

    assert_eq!(output, b"<b>Jarri</b>");
}

#[test]
fn named_selection_identity_is_isolated() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"same content"[..], PayloadKind::Bytes)
        .unwrap();

    store
        .copy_selection("research", &b"same content"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(
        store
            .open_selection_snapshot("research")
            .unwrap()
            .require_id(first.id)
            .is_err()
    );
}

#[test]
fn cleared_selection_preserves_validated_snapshot() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .require_id(publication.id)
        .unwrap();

    store.clear_selection("clipboard").unwrap();

    assert!(store.open_selection_snapshot("clipboard").is_err());

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"original");
}
