use catcopy_core::{PayloadKind, inspect_stream};

use catcopy_store::StoreDirectory;

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::thread;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

fn paste(store: &StoreDirectory, name: &str) -> Vec<u8> {
    let mut output = Vec::new();

    store
        .open_selection(name)
        .unwrap()
        .read_to_end(&mut output)
        .unwrap();

    output
}

#[test]
fn binary_selection_roundtrip() {
    let (_directory, store) = fixture();

    let bytes: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let metadata = store
        .copy_selection("clipboard", &bytes[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(metadata.integrity, inspect_stream(&bytes[..]).unwrap());

    assert_eq!(paste(&store, "clipboard"), bytes);
}

#[test]
fn named_selections_are_independent() {
    let (_directory, store) = fixture();

    for (name, bytes) in [
        ("research", &b"manuscript"[..]),
        ("engineering", &b"build log"[..]),
        ("clipboard", &b"ordinary copy"[..]),
    ] {
        store
            .copy_selection(name, bytes, PayloadKind::Text)
            .unwrap();
    }

    assert_eq!(paste(&store, "research"), b"manuscript");

    assert_eq!(paste(&store, "engineering"), b"build log");

    assert_eq!(paste(&store, "clipboard"), b"ordinary copy");
}

#[test]
fn replacement_preserves_existing_reader() {
    let (directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Text)
        .unwrap();

    let mut reader = store.open_selection("clipboard").unwrap();

    let second = store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Text)
        .unwrap();

    assert_ne!(first.id, second.id);

    let mut original = Vec::new();

    reader.read_to_end(&mut original).unwrap();

    assert_eq!(original, b"original");

    assert_eq!(paste(&store, "clipboard"), b"replacement");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn failed_copy_preserves_previous_selection() {
    struct FailingSource;

    impl Read for FailingSource {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("Injected failure"))
        }
    }

    let (directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(
        store
            .copy_selection("clipboard", FailingSource, PayloadKind::Bytes,)
            .is_err()
    );

    assert_eq!(paste(&store, "clipboard"), b"original");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn repeated_replacement_does_not_accumulate_files() {
    let (directory, store) = fixture();

    for value in 0_u8..100 {
        store
            .copy_selection("clipboard", &[value; 1024][..], PayloadKind::Bytes)
            .unwrap();
    }

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    assert_eq!(paste(&store, "clipboard"), vec![99; 1024]);
}

#[test]
fn clearing_preserves_open_reader() {
    let (directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"existing"[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store.open_selection("clipboard").unwrap();

    store.clear_selection("clipboard").unwrap();
    store.clear_selection("clipboard").unwrap();

    assert!(store.open_selection("clipboard").is_err());

    let mut output = Vec::new();

    reader.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"existing");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn selection_namespace_is_independent_of_publications() {
    let (directory, store) = fixture();

    let publication = store
        .publish(&b"independent publication"[..], PayloadKind::Artifact)
        .unwrap();

    let name = publication.id.to_string();

    store
        .copy_selection(&name, &b"selection"[..], PayloadKind::Text)
        .unwrap();

    store.clear_selection(&name).unwrap();

    assert_eq!(store.verify(publication.id).unwrap(), publication);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn invalid_selection_names_are_rejected() {
    let (directory, store) = fixture();

    for name in [
        "",
        ".",
        "..",
        "../outside",
        "a/b",
        "/absolute",
        "with space",
        "invalid\nname",
    ] {
        assert!(
            store
                .copy_selection(name, &b"data"[..], PayloadKind::Bytes,)
                .is_err()
        );

        assert!(store.open_selection(name).is_err());
        assert!(store.clear_selection(name).is_err());
    }

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn stale_replacement_entry_is_recovered() {
    let (directory, store) = fixture();

    let stale = directory.path().join(".selection-staging");

    fs::write(&stale, b"simulated abandoned replacement").unwrap();

    store
        .copy_selection("clipboard", &b"new data"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(!stale.exists());

    assert_eq!(paste(&store, "clipboard"), b"new data");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn concurrent_replacement_produces_complete_payloads() {
    let (directory, store) = fixture();

    let store = Arc::new(store);

    store
        .copy_selection("clipboard", &[0_u8; 65539][..], PayloadKind::Bytes)
        .unwrap();

    let workers: Vec<_> = (1_u8..=16)
        .map(|value| {
            let store = Arc::clone(&store);

            thread::spawn(move || {
                store
                    .copy_selection("clipboard", &vec![value; 65539][..], PayloadKind::Bytes)
                    .unwrap();
            })
        })
        .collect();

    for _ in 0..64 {
        let mut reader = store.open_selection("clipboard").unwrap();

        let expected = reader.metadata().integrity;

        let mut output = Vec::new();

        reader.read_to_end(&mut output).unwrap();

        assert_eq!(output.len(), 65539);

        assert!(output.iter().all(|byte| { *byte == output[0] }));

        assert_eq!(inspect_stream(&output[..]).unwrap(), expected);
    }

    for worker in workers {
        worker.join().unwrap();
    }

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}
