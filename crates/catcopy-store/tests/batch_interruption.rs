//! Actual process interruption of native batch writes.
//!
//! The child writes a partial record, signals readiness,
//! and blocks before returning successful EOF.
//! The parent then terminates it with SIGKILL.

use catcopy_store::{BatchStore, StoreDirectory};

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CHILD_STORE: &str = "CATCOPY_BATCH_INTERRUPT_STORE";

const CHILD_READY: &str = "CATCOPY_BATCH_INTERRUPT_READY";

const PARTIAL: &[u8] = b"uncommitted child output";

struct InterruptedSource {
    ready: PathBuf,
    written: bool,
}

impl Read for InterruptedSource {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }

        if !self.written {
            assert!(buffer.len() >= PARTIAL.len());

            buffer[..PARTIAL.len()].copy_from_slice(PARTIAL);

            self.written = true;

            return Ok(PARTIAL.len());
        }

        // Reaching the second read establishes that
        // io::copy accepted the preceding partial record.
        fs::write(&self.ready, b"ready")?;

        // Never return successful EOF.
        // The parent must terminate this process.
        loop {
            thread::park();
        }
    }
}

#[test]
fn interrupted_batch_child() {
    let Some(directory) = std::env::var_os(CHILD_STORE) else {
        return;
    };

    let ready = PathBuf::from(std::env::var_os(CHILD_READY).unwrap());

    let store = StoreDirectory::open(directory).unwrap();

    let batches = BatchStore::open(&store).unwrap();

    let source = InterruptedSource {
        ready,
        written: false,
    };

    let result = batches.append("report", source);

    panic!("Interrupted append unexpectedly returned: {result:?}");
}

/// Ensure failed assertions cannot leave a blocked
/// qualification child running.
struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn interrupt_writer(directory: &Path, ready: &Path, inspect: impl FnOnce()) {
    let executable = std::env::current_exe().unwrap();

    let child = Command::new(executable)
        .args([
            "--exact",
            "interrupted_batch_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_STORE, directory)
        .env(CHILD_READY, ready)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();

    let mut child = ChildGuard(child);

    let deadline = Instant::now() + Duration::from_secs(3);

    loop {
        if ready.exists() {
            break;
        }

        assert!(
            child.0.try_wait().unwrap().is_none(),
            "Qualification child exited prematurely"
        );

        assert!(
            Instant::now() < deadline,
            "Qualification child readiness timeout"
        );

        thread::sleep(Duration::from_millis(5));
    }

    inspect();

    child.0.kill().unwrap();

    let status = child.0.wait().unwrap();

    assert_eq!(
        status.signal(),
        Some(9),
        "Expected actual SIGKILL termination"
    );
}

fn read_all(batches: &BatchStore) -> Vec<u8> {
    let mut output = Vec::new();

    batches
        .open_batch("report")
        .unwrap()
        .read_to_end(&mut output)
        .unwrap();

    output
}

#[test]
fn actual_interruption_preserves_transactions() {
    for existing in [false, true] {
        let directory = tempfile::tempdir().unwrap();

        let ready_directory = tempfile::tempdir().unwrap();

        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

        let ready = ready_directory.path().join("ready");

        let store = StoreDirectory::open(directory.path()).unwrap();

        let batches = BatchStore::open(&store).unwrap();

        let namespace = directory.path().join(".batches");

        let data = namespace.join("batch-report");

        let commit = namespace.join("commit-report");

        let original = b"previous committed record";

        let mut original_reader = None;

        if existing {
            batches.append("report", &original[..]).unwrap();

            original_reader = Some(batches.open_batch("report").unwrap());
        }

        let old_commit = if existing {
            Some(fs::read(&commit).unwrap())
        } else {
            None
        };

        interrupt_writer(directory.path(), &ready, || {
            if existing {
                let raw = fs::read(&data).unwrap();

                let expected = [&original[..], PARTIAL].concat();

                assert_eq!(raw, expected);

                assert_eq!(fs::read(&commit).unwrap(), *old_commit.as_ref().unwrap(),);

                // An already opened reader never
                // waits for the writer's lock and
                // cannot observe its pending tail.
                let mut visible = Vec::new();

                original_reader
                    .as_mut()
                    .unwrap()
                    .read_to_end(&mut visible)
                    .unwrap();

                assert_eq!(visible, original);

                println!("PASS: Active reader excludes pending tail");
            } else {
                assert!(!data.exists());
                assert!(!commit.exists());

                println!("PASS: Initial generation remains anonymous");
            }
        });

        if existing {
            assert_eq!(fs::read(&commit).unwrap(), old_commit.unwrap(),);

            assert_eq!(read_all(&batches), original,);

            assert_eq!(
                fs::metadata(&data).unwrap().len(),
                (original.len() + PARTIAL.len()) as u64,
            );

            println!("PASS: Actual SIGKILL leaves only invisible tail");
        } else {
            assert!(batches.open_batch("report").is_err());

            assert_eq!(fs::read_dir(&namespace).unwrap().count(), 0,);

            println!("PASS: SIGKILL releases unpublished generation");
        }

        // This must acquire the lock released by
        // process termination and recover the tail.
        batches.append("report", &b"recovered"[..]).unwrap();

        let expected = if existing {
            [&original[..], &b"recovered"[..]].concat()
        } else {
            b"recovered".to_vec()
        };

        assert_eq!(read_all(&batches), expected,);

        assert_eq!(fs::read(&data).unwrap(), expected,);

        assert_eq!(fs::read_dir(&namespace).unwrap().count(), 2,);

        println!("PASS: Subsequent writer recovers exact transaction");

        batches.clear("report").unwrap();

        assert_eq!(fs::read_dir(&namespace).unwrap().count(), 0,);

        println!("PASS: Complete release after interruption");
    }
}
