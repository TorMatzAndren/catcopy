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
        2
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

#[test]
fn retained_reader_cannot_see_later_appends() {
    let (_directory, _store, batches) = fixture();

    batches.append("report", &b"first"[..]).unwrap();

    let mut reader = batches.open_batch("report").unwrap();

    assert_eq!(reader.len(), 5);
    assert_eq!(reader.remaining(), 5);

    batches.append("report", &b"second"[..]).unwrap();

    let mut bytes = Vec::new();

    reader.read_to_end(&mut bytes).unwrap();

    assert_eq!(bytes, b"first");
    assert_eq!(reader.remaining(), 0);

    assert_eq!(read_batch(&batches, "report"), b"firstsecond");
}

#[test]
fn interrupted_tail_remains_invisible() {
    use std::io::Write;

    let (directory, _store, batches) = fixture();

    batches.append("report", &b"committed"[..]).unwrap();

    let path = directory.path().join(".batches").join("batch-report");

    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();

    file.write_all(b"uncommitted").unwrap();

    drop(file);

    assert_eq!(read_batch(&batches, "report"), b"committed");

    batches.append("report", &b"-new"[..]).unwrap();

    assert_eq!(read_batch(&batches, "report"), b"committed-new");

    assert_eq!(fs::read(&path).unwrap(), b"committed-new");
}

#[test]
fn cleared_generation_remains_independent() {
    let (_directory, _store, batches) = fixture();

    batches.append("report", &b"original"[..]).unwrap();

    let mut old = batches.open_batch("report").unwrap();

    batches.clear("report").unwrap();

    batches.append("report", &b"replacement"[..]).unwrap();

    let mut output = Vec::new();

    old.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"original");

    assert_eq!(read_batch(&batches, "report"), b"replacement");
}

#[test]
fn inconsistent_data_identity_is_rejected() {
    let (directory, _store, batches) = fixture();

    batches.append("report", &b"original"[..]).unwrap();

    let namespace = directory.path().join(".batches");

    let path = namespace.join("batch-report");

    // Retain the original inode to ensure the replacement
    // receives a distinct identity.
    fs::rename(&path, namespace.join("original-retained")).unwrap();

    fs::write(&path, b"modified").unwrap();

    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

    assert!(batches.open_batch("report").is_err());

    assert!(batches.append("report", &b"new"[..],).is_err());

    assert!(batches.clear("report").is_err());

    assert_eq!(fs::read(&path).unwrap(), b"modified");
}

#[test]
fn corrupt_commit_fails_closed() {
    let (directory, _store, batches) = fixture();

    batches.append("report", &b"original"[..]).unwrap();

    let commit = directory.path().join(".batches").join("commit-report");

    fs::write(&commit, b"corrupt").unwrap();

    assert!(batches.open_batch("report").is_err());

    assert!(batches.append("report", &b"new"[..],).is_err());

    assert!(batches.clear("report").is_err());

    assert_eq!(fs::read(commit).unwrap(), b"corrupt");
}

#[test]
fn truncated_committed_data_is_rejected() {
    let (directory, _store, batches) = fixture();

    batches.append("report", &b"committed"[..]).unwrap();

    let path = directory.path().join(".batches").join("batch-report");

    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(3)
        .unwrap();

    assert!(batches.open_batch("report").is_err());

    assert!(batches.append("report", &b"new"[..],).is_err());
}

#[test]
fn unpublished_generation_is_recovered() {
    let (directory, _store, batches) = fixture();

    let path = directory.path().join(".batches").join("batch-report");

    fs::write(&path, b"uncommitted generation").unwrap();

    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

    assert!(batches.open_batch("report").is_err());

    batches.append("report", &b"accepted"[..]).unwrap();

    assert_eq!(read_batch(&batches, "report"), b"accepted");
}

#[test]
fn incremental_append_retains_data_inode() {
    use std::os::unix::fs::MetadataExt;

    let (directory, _store, batches) = fixture();

    batches.append("report", &b"first"[..]).unwrap();

    let path = directory.path().join(".batches").join("batch-report");

    let before = fs::metadata(&path).unwrap();

    batches.append("report", &b"second"[..]).unwrap();

    let after = fs::metadata(&path).unwrap();

    assert_eq!(before.ino(), after.ino());
    assert_eq!(before.dev(), after.dev());

    assert_eq!(fs::read(path).unwrap(), b"firstsecond");
}

#[test]
fn export_excludes_uncommitted_tail() {
    use std::io::Write;

    let (directory, _store, batches) = fixture();

    batches.append("report", &b"committed"[..]).unwrap();

    let data = directory.path().join(".batches").join("batch-report");

    let mut raw = fs::OpenOptions::new().append(true).open(&data).unwrap();

    raw.write_all(b"pending").unwrap();

    let path = batches.export_snapshot("report").unwrap();

    assert_eq!(fs::read(path).unwrap(), b"committed");
    assert_eq!(fs::read(data).unwrap(), b"committedpending");
}

#[test]
fn exported_snapshot_is_independent() {
    let (directory, _store, batches) = fixture();

    batches.append("report", &b"original"[..]).unwrap();

    let namespace = directory.path().join(".batches");

    let path = batches.export_snapshot("report").unwrap();

    let mut retained = fs::File::open(&path).unwrap();

    batches.append("report", &b"-new"[..]).unwrap();

    assert_eq!(fs::read(&path).unwrap(), b"original");

    assert_eq!(batches.export_snapshot("report").unwrap(), path);

    assert_eq!(fs::read(&path).unwrap(), b"original-new");

    let mut old = Vec::new();

    retained.read_to_end(&mut old).unwrap();

    assert_eq!(old, b"original");

    assert_eq!(fs::read_dir(&namespace).unwrap().count(), 3);

    batches.clear("report").unwrap();

    assert!(!path.exists());

    assert_eq!(fs::read_dir(namespace).unwrap().count(), 0);
}

#[test]
fn unsafe_export_is_refused_and_preserved() {
    let (directory, _store, batches) = fixture();

    batches.append("report", &b"report data"[..]).unwrap();

    let unrelated = directory.path().join("unrelated");

    fs::write(&unrelated, b"protected").unwrap();

    let export = directory.path().join(".batches").join("export-report.txt");

    symlink(&unrelated, &export).unwrap();

    assert!(batches.export_snapshot("report").is_err());
    assert!(batches.clear("report").is_err());

    assert_eq!(fs::read(&unrelated).unwrap(), b"protected");
    assert_eq!(read_batch(&batches, "report"), b"report data");

    assert!(
        fs::symlink_metadata(&export)
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn missing_batch_cannot_export_snapshot() {
    let (directory, _store, batches) = fixture();

    assert!(batches.export_snapshot("missing").is_err());

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn abandoned_export_staging_is_recovered() {
    let (directory, _store, batches) = fixture();

    let staging = directory.path().join(".batches").join(".export-staging");

    fs::write(&staging, b"abandoned").unwrap();

    batches.append("report", &b"accepted"[..]).unwrap();

    let path = batches.export_snapshot("report").unwrap();

    assert!(!staging.exists());
    assert_eq!(fs::read(path).unwrap(), b"accepted");

    fs::write(&staging, b"abandoned again").unwrap();

    batches.clear("report").unwrap();

    assert!(!staging.exists());

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        0
    );
}
