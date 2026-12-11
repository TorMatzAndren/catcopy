use catcopy_core::{PayloadId, PayloadKind};

use catcopy_store::{StoreDirectory, format::HEADER_SIZE};

use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};

use std::os::unix::fs::{PermissionsExt, symlink};

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn binary_roundtrip() {
    let (_directory, store) = fixture();

    let input: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let metadata = store.publish(&input[..], PayloadKind::Artifact).unwrap();

    let mut reader = store.open_payload(metadata.id).unwrap();

    assert_eq!(reader.metadata(), &metadata);

    assert_eq!(reader.remaining(), input.len() as u64);

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, input);
    assert_eq!(reader.remaining(), 0);

    assert_eq!(store.verify(metadata.id).unwrap(), metadata);
}

#[test]
fn empty_payload_roundtrip() {
    let (_directory, store) = fixture();

    let metadata = store.publish(&b""[..], PayloadKind::Bytes).unwrap();

    let mut reader = store.open_payload(metadata.id).unwrap();

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert!(output.is_empty());

    assert_eq!(store.verify(metadata.id).unwrap(), metadata);
}

#[test]
fn metadata_inspection_roundtrip() {
    let (_directory, store) = fixture();

    let metadata = store.publish(&b"metadata"[..], PayloadKind::Text).unwrap();

    assert_eq!(store.inspect(metadata.id).unwrap(), metadata);
}

#[test]
fn missing_payload_is_refused() {
    let (_directory, store) = fixture();

    let id = PayloadId::generate().unwrap();

    let error = store.open_payload(id).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn removal_preserves_existing_reader() {
    let (_directory, store) = fixture();

    let metadata = store
        .publish(&b"retained descriptor"[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store.open_payload(metadata.id).unwrap();

    store.remove(metadata.id).unwrap();

    assert!(store.open_payload(metadata.id).is_err());

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"retained descriptor");
}

#[test]
fn removal_does_not_affect_other_publications() {
    let (_directory, store) = fixture();

    let first = store.publish(&b"same"[..], PayloadKind::Bytes).unwrap();

    let second = store.publish(&b"same"[..], PayloadKind::Bytes).unwrap();

    store.remove(first.id).unwrap();

    assert!(store.inspect(first.id).is_err());

    assert_eq!(store.verify(second.id).unwrap(), second);
}

#[test]
fn same_length_corruption_is_detected() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let path = directory.path().join(metadata.id.to_string());

    let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();

    file.seek(SeekFrom::Start(HEADER_SIZE as u64)).unwrap();

    file.write_all(b"xyz").unwrap();

    // Structural inspection does not hash the content.
    assert_eq!(store.inspect(metadata.id).unwrap(), metadata);

    let error = store.verify(metadata.id).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn truncated_payload_is_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let file = fs::OpenOptions::new()
        .write(true)
        .open(directory.path().join(metadata.id.to_string()))
        .unwrap();

    file.set_len(HEADER_SIZE as u64 + 2).unwrap();

    assert!(store.open_payload(metadata.id).is_err());
}

#[test]
fn appended_payload_is_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(directory.path().join(metadata.id.to_string()))
        .unwrap();

    file.write_all(b"extra").unwrap();

    assert!(store.open_payload(metadata.id).is_err());
}

#[test]
fn mismatched_identity_is_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let foreign = PayloadId::generate().unwrap();

    fs::rename(
        directory.path().join(metadata.id.to_string()),
        directory.path().join(foreign.to_string()),
    )
    .unwrap();

    assert!(store.open_payload(foreign).is_err());
}

#[test]
fn insecure_payload_permissions_are_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let path = directory.path().join(metadata.id.to_string());

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

    assert!(store.open_payload(metadata.id).is_err());

    assert!(store.remove(metadata.id).is_err());
    assert!(path.exists());
}

#[test]
fn payload_symlink_is_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let alias = PayloadId::generate().unwrap();

    symlink(
        directory.path().join(metadata.id.to_string()),
        directory.path().join(alias.to_string()),
    )
    .unwrap();

    assert!(store.open_payload(alias).is_err());
    assert!(store.remove(alias).is_err());

    assert_eq!(store.verify(metadata.id).unwrap(), metadata);
}

#[test]
fn hardlinked_payload_is_refused() {
    let (directory, store) = fixture();

    let metadata = store.publish(&b"abc"[..], PayloadKind::Bytes).unwrap();

    let alias = directory.path().join("alias");

    fs::hard_link(directory.path().join(metadata.id.to_string()), &alias).unwrap();

    assert!(store.open_payload(metadata.id).is_err());

    fs::remove_file(alias).unwrap();

    assert_eq!(store.verify(metadata.id).unwrap(), metadata);
}

#[test]
fn directory_entry_is_refused() {
    let (directory, store) = fixture();

    let id = PayloadId::generate().unwrap();

    fs::create_dir(directory.path().join(id.to_string())).unwrap();

    assert!(store.open_payload(id).is_err());
    assert!(store.remove(id).is_err());
}

#[test]
fn fifo_entry_is_refused_without_waiting() {
    let (_directory, store) = fixture();

    let id = PayloadId::generate().unwrap();

    let name = id.to_string();

    rustix::fs::mknodat(
        &store,
        name.as_str(),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_bits_truncate(0o600),
        0,
    )
    .unwrap();

    assert!(store.open_payload(id).is_err());
}

#[test]
fn independent_readers_have_independent_offsets() {
    let (_directory, store) = fixture();

    let metadata = store.publish(&b"abcdef"[..], PayloadKind::Bytes).unwrap();

    let mut first = store.open_payload(metadata.id).unwrap();

    let mut second = store.open_payload(metadata.id).unwrap();

    let mut prefix = [0_u8; 3];

    first.read_exact(&mut prefix).unwrap();

    assert_eq!(&prefix, b"abc");

    let mut output = Vec::new();

    second.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"abcdef");

    assert_eq!(first.remaining(), 3);
}
