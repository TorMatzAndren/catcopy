use catcopy_core::{PayloadKind, inspect_stream};

use catcopy_store::{
    StoreDirectory,
    format::{HEADER_SIZE, decode},
};

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::sync::{Arc, Barrier};
use std::thread;

#[test]
fn binary_publication_preserves_original_bytes() {
    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let data: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let metadata = store.publish(&data[..], PayloadKind::Artifact).unwrap();

    let path = fixture.path().join(metadata.id.to_string());

    let contents = fs::read(&path).unwrap();

    assert_eq!(decode(&contents[..HEADER_SIZE]).unwrap(), metadata);

    assert_eq!(&contents[HEADER_SIZE..], &data[..]);

    assert_eq!(metadata.integrity, inspect_stream(&data[..]).unwrap());

    let stat = fs::metadata(path).unwrap();

    assert_eq!(stat.mode() & 0o7777, 0o600);

    assert_eq!(stat.uid(), rustix::process::geteuid().as_raw());

    assert_eq!(stat.nlink(), 1);
}

#[test]
fn empty_publication_is_valid() {
    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let metadata = store.publish(&b""[..], PayloadKind::Bytes).unwrap();

    let contents = fs::read(fixture.path().join(metadata.id.to_string())).unwrap();

    assert_eq!(contents.len(), HEADER_SIZE);
    assert_eq!(metadata.integrity.size, 0);

    assert_eq!(decode(&contents).unwrap(), metadata);
}

#[test]
fn identical_bytes_have_separate_publications() {
    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let first = store.publish(&b"same"[..], PayloadKind::Bytes).unwrap();

    let second = store.publish(&b"same"[..], PayloadKind::Bytes).unwrap();

    assert_ne!(first.id, second.id);

    assert_eq!(first.integrity, second.integrity);

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 2);
}

#[test]
fn failed_source_leaves_existing_payload_unchanged() {
    struct FailingReader(bool);

    impl Read for FailingReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.0 {
                return Err(io::Error::other("Injected source failure"));
            }

            self.0 = true;

            buffer[..3].copy_from_slice(b"abc");

            Ok(3)
        }
    }

    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let original = store.publish(&b"existing"[..], PayloadKind::Text).unwrap();

    let path = fixture.path().join(original.id.to_string());

    let before = fs::read(&path).unwrap();

    assert!(
        store
            .publish(FailingReader(false), PayloadKind::Artifact,)
            .is_err()
    );

    assert_eq!(fs::read(path).unwrap(), before);

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);
}

#[test]
fn unfinished_publication_has_no_final_entry() {
    struct ControlledReader {
        entered: Arc<Barrier>,
        proceed: Arc<Barrier>,
        complete: bool,
    }

    impl Read for ControlledReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.complete {
                return Ok(0);
            }

            self.entered.wait();
            self.proceed.wait();

            buffer[..3].copy_from_slice(b"abc");

            self.complete = true;

            Ok(3)
        }
    }

    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let entered = Arc::new(Barrier::new(2));
    let proceed = Arc::new(Barrier::new(2));

    let reader = ControlledReader {
        entered: Arc::clone(&entered),
        proceed: Arc::clone(&proceed),
        complete: false,
    };

    let worker = thread::spawn(move || store.publish(reader, PayloadKind::Bytes));

    entered.wait();

    let names: Vec<_> = fs::read_dir(fixture.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();

    // Release the worker before asserting observations.
    proceed.wait();

    let metadata = worker.join().unwrap().unwrap();

    assert!(
        names.is_empty(),
        "Unpublished data must have no directory entry"
    );

    let final_path = fixture.path().join(metadata.id.to_string());

    assert!(final_path.is_file());

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);
}

#[test]
fn concurrent_publications_remain_independent() {
    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = Arc::new(StoreDirectory::open(fixture.path()).unwrap());

    let workers: Vec<_> = (0_u8..16)
        .map(|value| {
            let store = Arc::clone(&store);

            thread::spawn(move || {
                let bytes = vec![value; 65539];

                let metadata = store.publish(&bytes[..], PayloadKind::Bytes).unwrap();

                (metadata, bytes)
            })
        })
        .collect();

    let mut ids = std::collections::HashSet::new();

    for worker in workers {
        let (metadata, bytes) = worker.join().unwrap();

        assert!(ids.insert(metadata.id));

        let contents = fs::read(fixture.path().join(metadata.id.to_string())).unwrap();

        assert_eq!(decode(&contents[..HEADER_SIZE]).unwrap(), metadata);

        assert_eq!(&contents[HEADER_SIZE..], &bytes[..]);
    }

    assert_eq!(ids.len(), 16);

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 16);
}

#[test]
fn publication_uses_retained_directory_descriptor() {
    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let original = fixture.path().join("store");
    let renamed = fixture.path().join("renamed");

    fs::create_dir(&original).unwrap();

    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(&original).unwrap();

    fs::rename(&original, &renamed).unwrap();

    fs::create_dir(&original).unwrap();

    let metadata = store.publish(&b"payload"[..], PayloadKind::Bytes).unwrap();

    assert!(renamed.join(metadata.id.to_string()).is_file());

    assert_eq!(fs::read_dir(original).unwrap().count(), 0);
}

#[test]
fn unwinding_leaves_no_staging_entry() {
    struct PanickingReader;

    impl Read for PanickingReader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("Injected source panic");
        }
    }

    let fixture = tempfile::tempdir().unwrap();

    std::fs::set_permissions(
        fixture.path(),
        <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
    )
    .unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let result = std::panic::catch_unwind(|| store.publish(PanickingReader, PayloadKind::Bytes));

    assert!(result.is_err());

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 0);
}
