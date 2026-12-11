use catcopy_core::{PayloadKind, inspect_stream};

use catcopy_store::StoreDirectory;

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn matching_integrity_is_published() {
    let (_directory, store) = fixture();

    let bytes = b"verified binary\0\xff";
    let expected = inspect_stream(&bytes[..]).unwrap();

    let metadata = store
        .publish_verified(&bytes[..], PayloadKind::Artifact, expected)
        .unwrap();

    assert_eq!(metadata.integrity, expected);

    let mut output = Vec::new();

    store
        .open_payload(metadata.id)
        .unwrap()
        .read_to_end(&mut output)
        .unwrap();

    assert_eq!(output, bytes);
}

#[test]
fn same_length_corruption_is_never_published() {
    let (directory, store) = fixture();

    let expected = inspect_stream(&b"abc"[..]).unwrap();

    let error = store
        .publish_verified(&b"xyz"[..], PayloadKind::Bytes, expected)
        .unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidData);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn incomplete_import_is_never_published() {
    let (directory, store) = fixture();

    let expected = inspect_stream(&b"abcdef"[..]).unwrap();

    assert!(
        store
            .publish_verified(&b"abc"[..], PayloadKind::Bytes, expected,)
            .is_err()
    );

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn oversized_import_is_never_published() {
    let (directory, store) = fixture();

    let expected = inspect_stream(&b"abc"[..]).unwrap();

    assert!(
        store
            .publish_verified(&b"abcdef"[..], PayloadKind::Bytes, expected,)
            .is_err()
    );

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn oversized_stream_consumption_is_bounded() {
    let (directory, store) = fixture();

    let expected = inspect_stream(&b"abc"[..]).unwrap();

    let mut consumed = 0_usize;

    let source = io::repeat(b'a');

    struct CountingReader<'a, R> {
        inner: R,
        consumed: &'a mut usize,
    }

    impl<R: Read> Read for CountingReader<'_, R> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.inner.read(buffer)?;

            *self.consumed += count;

            Ok(count)
        }
    }

    assert!(
        store
            .publish_verified(
                CountingReader {
                    inner: source,
                    consumed: &mut consumed,
                },
                PayloadKind::Bytes,
                expected,
            )
            .is_err()
    );

    assert_eq!(consumed, 4);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn failed_import_preserves_existing_publication() {
    let (directory, store) = fixture();

    let original = store.publish(&b"original"[..], PayloadKind::Text).unwrap();

    let expected = inspect_stream(&b"abc"[..]).unwrap();

    assert!(
        store
            .publish_verified(&b"bad"[..], PayloadKind::Bytes, expected,)
            .is_err()
    );

    assert_eq!(store.verify(original.id).unwrap(), original);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn verified_empty_payload_is_supported() {
    let (_directory, store) = fixture();

    let expected = inspect_stream(&b""[..]).unwrap();

    let metadata = store
        .publish_verified(&b""[..], PayloadKind::Bytes, expected)
        .unwrap();

    assert_eq!(metadata.integrity, expected);

    assert_eq!(store.verify(metadata.id).unwrap(), metadata);
}

#[test]
fn verified_import_assigns_independent_identity() {
    let (_directory, store) = fixture();

    let bytes = b"identical payload";

    let original = store.publish(&bytes[..], PayloadKind::Artifact).unwrap();

    let imported = store
        .publish_verified(&bytes[..], PayloadKind::Artifact, original.integrity)
        .unwrap();

    assert_ne!(original.id, imported.id);

    assert_eq!(original.integrity, imported.integrity);
}
