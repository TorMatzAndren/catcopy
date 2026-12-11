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

fn mime(value: &str) -> MediaType {
    value.parse().unwrap()
}

#[test]
fn unified_untyped_selection() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"raw bytes"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.media_types(), vec!["application/octet-stream"]);

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"raw bytes");
}

#[test]
fn unified_typed_selection() {
    let (_directory, store) = fixture();

    store
        .copy_typed_selection(
            "clipboard",
            &b"typed text"[..],
            PayloadKind::Text,
            &mime("text/plain"),
        )
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.media_types(), vec!["text/plain"]);

    let mut output = Vec::new();

    snapshot
        .paste(Some(&mime("TEXT/PLAIN")), &mut output)
        .unwrap();

    assert_eq!(output, b"typed text");
}

#[test]
fn unified_bundle_selection() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                (mime("text/plain"), &b"plain text"[..]),
                (mime("text/html"), &b"<b>plain text</b>"[..]),
            ],
        )
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.media_types(), vec!["text/plain", "text/html"]);

    let mut output = Vec::new();

    snapshot
        .paste(Some(&mime("text/html")), &mut output)
        .unwrap();

    assert_eq!(output, b"<b>plain text</b>");
}

#[test]
fn snapshot_survives_cross_format_replacement() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                (mime("text/plain"), &b"original"[..]),
                (mime("text/html"), &b"<b>original</b>"[..]),
            ],
        )
        .unwrap();

    let old = store.open_selection_snapshot("clipboard").unwrap();

    store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes)
        .unwrap();

    let new = store.open_selection_snapshot("clipboard").unwrap();

    let mut original = Vec::new();
    let mut replacement = Vec::new();

    old.paste(Some(&mime("text/html")), &mut original).unwrap();

    new.paste(None, &mut replacement).unwrap();

    assert_eq!(original, b"<b>original</b>");
    assert_eq!(replacement, b"replacement");
}

#[test]
fn unavailable_type_produces_no_output() {
    let (_directory, store) = fixture();

    store
        .copy_bundle("clipboard", vec![(mime("text/plain"), &b"original"[..])])
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    let mut output = Vec::new();

    assert!(
        snapshot
            .paste(Some(&mime("image/png")), &mut output,)
            .is_err()
    );

    assert!(output.is_empty());
}

#[test]
fn unrecognized_format_is_refused() {
    let (directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let mut bytes = fs::read(&path).unwrap();

    bytes[..4].copy_from_slice(b"XXXX");

    fs::write(path, bytes).unwrap();

    assert!(store.open_selection_snapshot("clipboard").is_err());
}
