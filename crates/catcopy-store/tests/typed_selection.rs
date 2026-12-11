use catcopy_core::{MediaType, PayloadKind, inspect_stream};

use catcopy_store::StoreDirectory;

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
fn typed_selection_roundtrip() {
    let (_directory, store) = fixture();

    let mime: MediaType = "image/png".parse().unwrap();

    let payload: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let metadata = store
        .copy_typed_selection("clipboard", &payload[..], PayloadKind::Bytes, &mime)
        .unwrap();

    let mut reader = store.open_selection("clipboard").unwrap();

    assert_eq!(reader.media_type(), Some(&mime));
    assert_eq!(reader.metadata(), &metadata);

    assert_eq!(reader.remaining(), payload.len() as u64);

    let mut recovered = Vec::new();

    reader.read_to_end(&mut recovered).unwrap();

    assert_eq!(recovered, payload);

    assert_eq!(metadata.integrity, inspect_stream(&recovered[..]).unwrap());
}

#[test]
fn untyped_selection_remains_compatible() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let reader = store.open_selection("clipboard").unwrap();

    assert!(reader.media_type().is_none());

    assert_eq!(reader.effective_media_type(), "application/octet-stream");
}

#[test]
fn replacement_preserves_old_type_and_content() {
    let (_directory, store) = fixture();

    let first: MediaType = "text/plain".parse().unwrap();

    let second: MediaType = "application/json".parse().unwrap();

    store
        .copy_typed_selection(
            "clipboard",
            &b"original text"[..],
            PayloadKind::Text,
            &first,
        )
        .unwrap();

    let mut old = store.open_selection("clipboard").unwrap();

    store
        .copy_typed_selection("clipboard", &b"{}"[..], PayloadKind::Bytes, &second)
        .unwrap();

    let mut new = store.open_selection("clipboard").unwrap();

    assert_eq!(old.media_type(), Some(&first));
    assert_eq!(new.media_type(), Some(&second));

    let mut old_bytes = Vec::new();
    let mut new_bytes = Vec::new();

    old.read_to_end(&mut old_bytes).unwrap();
    new.read_to_end(&mut new_bytes).unwrap();

    assert_eq!(old_bytes, b"original text");
    assert_eq!(new_bytes, b"{}");
}

#[test]
fn untyped_replacement_removes_old_declaration() {
    let (directory, store) = fixture();

    let mime: MediaType = "application/json".parse().unwrap();

    store
        .copy_typed_selection("clipboard", &b"{}"[..], PayloadKind::Bytes, &mime)
        .unwrap();

    store
        .copy_selection("clipboard", &b"raw bytes"[..], PayloadKind::Bytes)
        .unwrap();

    let reader = store.open_selection("clipboard").unwrap();

    assert!(reader.media_type().is_none());

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn malformed_stored_media_type_is_refused() {
    let (directory, store) = fixture();

    let mime: MediaType = "application/json".parse().unwrap();

    store
        .copy_typed_selection("clipboard", &b"{}"[..], PayloadKind::Bytes, &mime)
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let mut bytes = fs::read(&path).unwrap();

    bytes[66] = 0xff;

    fs::write(&path, bytes).unwrap();

    assert!(store.open_selection("clipboard").is_err());
}

#[test]
fn typed_selection_length_is_validated() {
    let (directory, store) = fixture();

    let mime: MediaType = "image/png".parse().unwrap();

    store
        .copy_typed_selection("clipboard", &b"payload"[..], PayloadKind::Bytes, &mime)
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();

    let length = file.metadata().unwrap().len();

    file.set_len(length - 1).unwrap();

    assert!(store.open_selection("clipboard").is_err());
}
