use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::StoreDirectory;

use std::io::{self, Cursor, Read};
use std::os::unix::fs::PermissionsExt;

fn private_directory() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();

    std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700)).unwrap();

    directory
}

fn media() -> MediaType {
    "text/plain;charset=utf-8".parse().unwrap()
}

fn inputs(bytes: &[u8]) -> Vec<(MediaType, Cursor<&[u8]>)> {
    vec![(media(), Cursor::new(bytes))]
}

fn paste(store: &StoreDirectory) -> Vec<u8> {
    let mut output = Vec::new();

    store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .paste(None, &mut output)
        .unwrap();

    output
}

#[test]
fn absent_selection_can_be_conditionally_created() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    assert!(
        store
            .copy_bundle_if("clipboard", None, inputs(b"initial"),)
            .unwrap()
            .is_some()
    );

    assert_eq!(paste(&store), b"initial");
}

#[test]
fn existing_selection_rejects_expected_absence() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let original = store
        .copy_selection("clipboard", &b"existing"[..], PayloadKind::Bytes)
        .unwrap();

    assert!(
        store
            .copy_bundle_if("clipboard", None, inputs(b"rejected"),)
            .unwrap()
            .is_none()
    );

    assert_eq!(paste(&store), b"existing");

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        original.id,
    );
}

#[test]
fn exact_identity_permits_replacement() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let original = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let retained = store.open_selection_snapshot("clipboard").unwrap();

    assert!(
        store
            .copy_bundle_if("clipboard", Some(original.id), inputs(b"replacement"),)
            .unwrap()
            .is_some()
    );

    assert_eq!(paste(&store), b"replacement");

    let mut previous = Vec::new();

    retained.paste(None, &mut previous).unwrap();

    assert_eq!(previous, b"original");

    assert_ne!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        original.id,
    );
}

#[test]
fn identical_bytes_do_not_make_stale_identity_current() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let first = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    let second = store
        .copy_selection("clipboard", &b"identical"[..], PayloadKind::Bytes)
        .unwrap();

    assert_ne!(first.id, second.id);

    assert!(
        store
            .copy_bundle_if("clipboard", Some(first.id), inputs(b"stale import"),)
            .unwrap()
            .is_none()
    );

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        second.id,
    );

    assert_eq!(paste(&store), b"identical");
}

#[test]
fn clearing_invalidates_expected_identity() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let original = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    store.clear_selection("clipboard").unwrap();

    assert!(
        store
            .copy_bundle_if("clipboard", Some(original.id), inputs(b"stale import"),)
            .unwrap()
            .is_none()
    );

    assert!(store.open_selection_snapshot("clipboard").is_err());

    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0,);
}

struct CompetingReader<'a> {
    store: &'a StoreDirectory,
    bytes: Cursor<&'a [u8]>,
    published: bool,
}

impl Read for CompetingReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.published {
            self.store.copy_selection(
                "clipboard",
                &b"newer native copy"[..],
                PayloadKind::Bytes,
            )?;

            self.published = true;
        }

        self.bytes.read(buffer)
    }
}

#[test]
fn native_copy_during_preparation_wins() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let original = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let source = CompetingReader {
        store: &store,
        bytes: Cursor::new(&b"external acquisition"[..]),
        published: false,
    };

    let result = store
        .copy_bundle_if("clipboard", Some(original.id), vec![(media(), source)])
        .unwrap();

    assert!(result.is_none());

    assert_eq!(paste(&store), b"newer native copy",);
}

#[test]
fn declined_publication_generates_no_selection_event() {
    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    store
        .copy_selection("clipboard", &b"existing"[..], PayloadKind::Bytes)
        .unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    assert!(
        store
            .copy_bundle_if("clipboard", None, inputs(b"rejected"),)
            .unwrap()
            .is_none()
    );

    assert!(subscription.drain().unwrap().is_empty());

    assert_eq!(paste(&store), b"existing");

    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1,);
}

#[test]
fn competing_conditional_publications_have_one_winner() {
    use std::sync::Barrier;

    let directory = private_directory();
    let store = StoreDirectory::open(directory.path()).unwrap();

    let original = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let expected = original.id;

    let barrier = Barrier::new(8);

    let winners = std::thread::scope(|scope| {
        let mut threads = Vec::new();

        for number in 0..8 {
            let path = directory.path();
            let barrier = &barrier;

            threads.push(scope.spawn(move || {
                let store = StoreDirectory::open(path).unwrap();

                let payload = format!("candidate-{number}");

                barrier.wait();

                store
                    .copy_bundle_if("clipboard", Some(expected), inputs(payload.as_bytes()))
                    .unwrap()
                    .is_some()
            }));
        }

        threads
            .into_iter()
            .map(|thread| thread.join().unwrap())
            .filter(|won| *won)
            .count()
    });

    assert_eq!(winners, 1);

    assert!(paste(&store).starts_with(b"candidate-"));
}
