use catcopy_core::PayloadKind;
use catcopy_store::{BatchStore, StoreDirectory};

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::sync::{Arc, Barrier};
use std::thread;

fn fixture() -> (tempfile::TempDir, StoreDirectory, BatchStore) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    let batches = BatchStore::open(&store).unwrap();

    (directory, store, batches)
}

fn read_batch(batches: &BatchStore, name: &str) -> Vec<u8> {
    let mut output = Vec::new();

    batches
        .open_batch(name)
        .unwrap()
        .read_to_end(&mut output)
        .unwrap();

    output
}

#[test]
fn exact_ordered_binary_append() {
    let (_directory, _store, batches) = fixture();

    assert_eq!(batches.append("report", &b"first\n"[..],).unwrap(), 6);

    assert_eq!(
        batches.append("report", &b"\x00\xffsecond\n"[..],).unwrap(),
        9
    );

    assert_eq!(read_batch(&batches, "report"), b"first\n\x00\xffsecond\n");
}

#[test]
fn named_batches_are_independent() {
    let (_directory, _store, batches) = fixture();

    batches.append("research", &b"research"[..]).unwrap();

    batches.append("diagnostics", &b"diagnostics"[..]).unwrap();

    batches.clear("research").unwrap();

    assert!(batches.open_batch("research").is_err());

    assert_eq!(read_batch(&batches, "diagnostics"), b"diagnostics");
}

#[test]
fn reader_retains_original_snapshot() {
    let (_directory, _store, batches) = fixture();

    batches.append("report", &b"first"[..]).unwrap();

    let mut original = batches.open_batch("report").unwrap();

    batches.append("report", &b"second"[..]).unwrap();

    assert_eq!(read_batch(&batches, "report"), b"firstsecond");

    batches.clear("report").unwrap();

    let mut recovered = Vec::new();

    original.read_to_end(&mut recovered).unwrap();

    assert_eq!(recovered, b"first");
}

#[test]
fn failed_append_preserves_previous_snapshot() {
    struct FailingInput(bool);

    impl Read for FailingInput {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if !self.0 {
                self.0 = true;
                buffer[0] = b'X';

                Ok(1)
            } else {
                Err(io::Error::other("Injected source failure"))
            }
        }
    }

    let (directory, _store, batches) = fixture();

    batches.append("report", &b"previous"[..]).unwrap();

    assert!(batches.append("report", FailingInput(false),).is_err());

    assert_eq!(read_batch(&batches, "report"), b"previous");

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn concurrent_appends_lose_no_records() {
    let (_directory, _store, batches) = fixture();

    let batches = Arc::new(batches);
    let barrier = Arc::new(Barrier::new(16));

    let mut workers = Vec::new();

    for index in 0..16_u8 {
        let batches = Arc::clone(&batches);
        let barrier = Arc::clone(&barrier);

        workers.push(thread::spawn(move || {
            barrier.wait();

            let record = vec![index; 4096];

            batches.append("report", &record[..]).unwrap();
        }));
    }

    for worker in workers {
        worker.join().unwrap();
    }

    let output = read_batch(&batches, "report");

    assert_eq!(output.len(), 16 * 4096);

    let mut observed = Vec::new();

    for record in output.as_chunks::<4096>().0 {
        assert!(record.iter().all(|byte| *byte == record[0]));

        observed.push(record[0]);
    }

    observed.sort_unstable();

    assert_eq!(observed, (0..16_u8).collect::<Vec<_>>());
}

#[test]
fn batch_traffic_is_not_clipboard_traffic() {
    let (_directory, store, batches) = fixture();

    let publication = store
        .copy_selection("clipboard", &b"unchanged"[..], PayloadKind::Bytes)
        .unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    batches
        .append("clipboard", &b"independent batch"[..])
        .unwrap();

    batches.clear("clipboard").unwrap();

    assert!(subscription.drain().unwrap().is_empty());

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), publication.id);

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"unchanged");
}

#[test]
fn invalid_names_do_not_create_entries() {
    let (directory, _store, batches) = fixture();

    for name in ["", ".", "..", "../outside", "nested/report", "space name"] {
        assert!(batches.append(name, &b"data"[..],).is_err());
    }

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn symlink_entry_is_refused_and_preserved() {
    let (directory, _store, batches) = fixture();

    let target = directory.path().join("unrelated");

    fs::write(&target, b"protected").unwrap();

    let entry = directory.path().join(".batches").join("batch-report");

    symlink(&target, &entry).unwrap();

    assert!(batches.append("report", &b"replacement"[..],).is_err());

    assert!(batches.open_batch("report").is_err());

    assert!(batches.clear("report").is_err());

    assert_eq!(fs::read(&target).unwrap(), b"protected");

    assert!(
        fs::symlink_metadata(&entry)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn insecure_namespace_is_refused() {
    let (directory, store, _batches) = fixture();

    let namespace = directory.path().join(".batches");

    fs::set_permissions(&namespace, fs::Permissions::from_mode(0o755)).unwrap();

    assert!(BatchStore::open(&store).is_err());

    assert_eq!(
        fs::metadata(&namespace).unwrap().permissions().mode() & 0o777,
        0o755
    );
}

#[test]
fn stale_staging_entry_is_recovered() {
    let (directory, _store, batches) = fixture();

    let staging = directory.path().join(".batches").join(".staging");

    fs::write(&staging, b"abandoned").unwrap();

    batches.append("report", &b"accepted"[..]).unwrap();

    assert!(!staging.exists());

    assert_eq!(read_batch(&batches, "report"), b"accepted");
}

#[test]
fn clearing_is_idempotent() {
    let (directory, _store, batches) = fixture();

    batches.clear("missing").unwrap();

    batches.append("report", &b"payload"[..]).unwrap();

    batches.clear("report").unwrap();
    batches.clear("report").unwrap();

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn empty_append_is_supported() {
    let (_directory, _store, batches) = fixture();

    assert_eq!(batches.append("report", &b""[..],).unwrap(), 0);

    assert!(read_batch(&batches, "report").is_empty());
}
