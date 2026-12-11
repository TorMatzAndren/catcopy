use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::StoreDirectory;

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Barrier};
use std::thread;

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
fn consumed_selection_remains_readable_through_snapshot() {
    let (directory, store) = fixture();

    let publication = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store
        .take_selection("clipboard", Some(publication.id), None)
        .unwrap();

    assert!(store.open_selection_snapshot("clipboard").is_err());

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"original");
}

#[test]
fn competing_consumers_have_exactly_one_winner() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"exclusive payload"[..], PayloadKind::Bytes)
        .unwrap();

    let store = Arc::new(store);
    let barrier = Arc::new(Barrier::new(16));

    let mut workers = Vec::new();

    for _ in 0..16 {
        let store = Arc::clone(&store);
        let barrier = Arc::clone(&barrier);

        workers.push(thread::spawn(move || {
            barrier.wait();

            match store.take_selection("clipboard", None, None) {
                Ok(snapshot) => {
                    let mut output = Vec::new();

                    snapshot.paste(None, &mut output).unwrap();

                    assert_eq!(output, b"exclusive payload");

                    true
                }

                Err(error) => {
                    assert_eq!(error.kind(), io::ErrorKind::NotFound,);

                    false
                }
            }
        }));
    }

    let winners = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .filter(|won| *won)
        .count();

    assert_eq!(winners, 1);
}

#[test]
fn stale_identity_preserves_current_selection() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"first"[..], PayloadKind::Bytes)
        .unwrap();

    let second = store
        .copy_selection("clipboard", &b"second"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(
        store
            .take_selection("clipboard", Some(first.id), None,)
            .is_err()
    );

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        second.id
    );
}

#[test]
fn unavailable_representation_preserves_bundle() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_bundle(
            "clipboard",
            vec![
                (mime("text/plain"), &b"Jarri"[..]),
                (mime("text/html"), &b"<b>Jarri</b>"[..]),
            ],
        )
        .unwrap();

    assert!(
        store
            .take_selection("clipboard", Some(publication.id), Some(&mime("image/png")),)
            .is_err()
    );

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        publication.id
    );

    let html = mime("text/html");

    let snapshot = store
        .take_selection("clipboard", Some(publication.id), Some(&html))
        .unwrap();

    let mut output = Vec::new();

    snapshot.paste(Some(&html), &mut output).unwrap();

    assert_eq!(output, b"<b>Jarri</b>");

    // Consuming one representation releases the entire
    // publication, rather than modifying its bundle.
    assert!(store.open_selection_snapshot("clipboard").is_err());
}

#[test]
fn new_publication_is_independent_of_consumed_reader() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let old = store.take_selection("clipboard", None, None).unwrap();

    let replacement = store
        .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes)
        .unwrap();

    let mut output = Vec::new();

    old.paste(None, &mut output).unwrap();

    assert_eq!(output, b"original");

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        replacement.id
    );
}

#[test]
fn previously_opened_nonconsuming_reader_survives() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let existing = store.open_selection_snapshot("clipboard").unwrap();

    let consumed = store.take_selection("clipboard", None, None).unwrap();

    let mut first = Vec::new();
    let mut second = Vec::new();

    existing.paste(None, &mut first).unwrap();
    consumed.paste(None, &mut second).unwrap();

    assert_eq!(first, b"original");
    assert_eq!(second, b"original");
}

#[test]
fn failed_destination_does_not_restore_selection() {
    struct BrokenDestination;

    impl Write for BrokenDestination {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "Injected destination failure",
            ))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store.take_selection("clipboard", None, None).unwrap();

    assert!(snapshot.paste(None, BrokenDestination,).is_err());

    assert!(store.open_selection_snapshot("clipboard").is_err());
}

#[test]
fn consumption_is_isolated_by_selection_name() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"ordinary"[..], PayloadKind::Bytes)
        .unwrap();

    let named = store
        .copy_selection("research", &b"research"[..], PayloadKind::Bytes)
        .unwrap();

    store.take_selection("clipboard", None, None).unwrap();

    assert_eq!(
        store.open_selection_snapshot("research").unwrap().id(),
        named.id
    );
}

#[test]
fn empty_selection_can_be_consumed() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b""[..], PayloadKind::Bytes)
        .unwrap();

    let snapshot = store.take_selection("clipboard", None, None).unwrap();

    let mut output = Vec::new();

    assert_eq!(snapshot.paste(None, &mut output).unwrap(), 0);

    assert!(output.is_empty());

    assert!(store.open_selection_snapshot("clipboard").is_err());
}

#[test]
fn consumption_emits_cleared_notification() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    store.take_selection("clipboard", None, None).unwrap();

    assert_eq!(
        subscription.drain().unwrap(),
        vec![catcopy_store::SelectionEvent::Cleared]
    );
}
