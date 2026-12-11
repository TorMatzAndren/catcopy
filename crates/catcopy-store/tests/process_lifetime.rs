use catcopy_core::PayloadKind;
use catcopy_store::StoreDirectory;

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const TRANSFER_SIZE: usize = 8 * 1024 * 1024;
const CHILD_ENV: &str = "CATCOPY_TEST_CHILD_STORE";

struct ControlledSource {
    remaining: usize,
}

impl Read for ControlledSource {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            println!("CATCOPY_STAGING_READY");
            io::stdout().flush()?;

            // Parent terminates this process.
            loop {
                thread::park();
            }
        }

        let count = self.remaining.min(buffer.len());

        buffer[..count].fill(0xA5);

        self.remaining -= count;

        Ok(count)
    }
}

/// Ensure a failed parent assertion cannot leave
/// a blocked qualification subprocess running.
struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn publication_child() {
    let Some(path) = std::env::var_os(CHILD_ENV) else {
        return;
    };

    let store = StoreDirectory::open(Path::new(&path)).unwrap();

    store
        .publish(
            ControlledSource {
                remaining: TRANSFER_SIZE,
            },
            PayloadKind::Artifact,
        )
        .unwrap();

    panic!("Controlled publication unexpectedly completed");
}

#[test]
fn forced_termination_releases_anonymous_publication() {
    let fixture = tempfile::tempdir().unwrap();

    fs::set_permissions(fixture.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(fixture.path()).unwrap();

    let existing = store
        .publish(&b"existing independent publication"[..], PayloadKind::Text)
        .unwrap();

    let child = Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("publication_child")
        .arg("--nocapture")
        .env(CHILD_ENV, fixture.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut child = ChildGuard(child);

    let pid = child.0.id();

    let descriptor_directory = format!("/proc/{pid}/fd");

    let deadline = Instant::now() + Duration::from_secs(10);

    // Observe the actual staged file through procfs.
    let staged_inode = loop {
        assert!(
            child.0.try_wait().unwrap().is_none(),
            "Publication child exited prematurely"
        );

        let mut observed = None;

        if let Ok(entries) = fs::read_dir(&descriptor_directory) {
            for entry in entries.flatten() {
                let Ok(metadata) = fs::metadata(entry.path()) else {
                    continue;
                };

                if metadata.is_file()
                    && metadata.nlink() == 0
                    && metadata.len() == TRANSFER_SIZE as u64 + 64
                    && metadata.mode() & 0o7777 == 0o600
                {
                    observed = Some(metadata.ino());
                    break;
                }
            }
        }

        if let Some(inode) = observed {
            break inode;
        }

        assert!(
            Instant::now() < deadline,
            "Anonymous staged payload was not observed"
        );

        thread::sleep(Duration::from_millis(10));
    };

    println!(
        "PASS: Anonymous inode {staged_inode}, \
         {TRANSFER_SIZE} payload bytes"
    );

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);

    assert_eq!(store.verify(existing.id).unwrap(), existing);

    println!("PASS: Incomplete transfer has no directory entry");

    child.0.kill().unwrap();

    let status = child.0.wait().unwrap();

    assert_eq!(status.signal(), Some(9));

    println!("PASS: Actual Rust publisher received SIGKILL");

    assert!(!Path::new(&descriptor_directory).exists());

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);

    assert_eq!(store.verify(existing.id).unwrap(), existing);

    println!("PASS: No abandoned staging entry");

    println!("PASS: Existing publication remains intact");

    let subsequent = store
        .publish(&b"subsequent publication"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(store.verify(subsequent.id).unwrap(), subsequent);

    store.remove(subsequent.id).unwrap();
    store.remove(existing.id).unwrap();

    assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 0);

    println!("PASS: Subsequent publication and removal succeed");
}
