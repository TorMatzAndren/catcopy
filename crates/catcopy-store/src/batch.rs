//! Incremental transactional command-report storage.
//!
//! Committed report bytes are immutable. Appends extend
//! the data generation and atomically advance its
//! committed-length boundary.

use crate::StoreDirectory;

use rustix::fd::OwnedFd;
use rustix::fs::{
    AtFlags, CWD, FileType, FlockOperation, Mode, OFlags, fchmod, flock, fstat, linkat, mkdirat,
    openat, renameat, unlinkat,
};
use rustix::io::Errno;
use rustix::process::geteuid;

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Take, Write};
use std::os::fd::AsRawFd;

const DIRECTORY: &str = ".batches";
const STAGING: &str = ".staging";
const EXPORT_STAGING: &str = ".export-staging";
const MAGIC: &[u8; 8] = b"CCBT0001";
const COMMIT_SIZE: usize = 32;

pub struct BatchStore {
    directory: OwnedFd,
}

/// A retained, bounded view of committed report bytes.
///
/// Later appends cannot become visible through this
/// reader. Clearing does not invalidate its descriptor.
pub struct BatchReader {
    reader: Take<File>,
    length: u64,
}

impl BatchReader {
    pub fn len(&self) -> u64 {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn remaining(&self) -> u64 {
        self.reader.limit()
    }
}

impl Read for BatchReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.reader.read(buffer)?;

        if count == 0 && !buffer.is_empty() && self.reader.limit() != 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Committed batch data is incomplete",
            ));
        }

        Ok(count)
    }
}

#[derive(Clone, Copy)]
struct Commit {
    device: u64,
    inode: u64,
    length: u64,
}

impl Commit {
    fn encode(self) -> [u8; COMMIT_SIZE] {
        let mut bytes = [0_u8; COMMIT_SIZE];

        bytes[..8].copy_from_slice(MAGIC);

        bytes[8..16].copy_from_slice(&self.device.to_le_bytes());

        bytes[16..24].copy_from_slice(&self.inode.to_le_bytes());

        bytes[24..32].copy_from_slice(&self.length.to_le_bytes());

        bytes
    }

    fn decode(bytes: [u8; COMMIT_SIZE]) -> io::Result<Self> {
        if &bytes[..8] != MAGIC {
            return Err(invalid("Invalid batch commit signature"));
        }

        Ok(Self {
            device: u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
            inode: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
            length: u64::from_le_bytes(bytes[24..32].try_into().unwrap()),
        })
    }

    fn for_file(file: &File, length: u64) -> io::Result<Self> {
        let metadata = fstat(file)?;

        Ok(Self {
            device: metadata.st_dev,
            inode: metadata.st_ino,
            length,
        })
    }

    fn validate(self, file: &File) -> io::Result<()> {
        let metadata = fstat(file)?;

        if metadata.st_dev != self.device || metadata.st_ino != self.inode {
            return Err(invalid("Batch data identity mismatch"));
        }

        let length = u64::try_from(metadata.st_size).map_err(io::Error::other)?;

        if length < self.length {
            return Err(invalid("Batch shorter than committed length"));
        }

        Ok(())
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn entry_name(name: &str) -> io::Result<String> {
    if name.is_empty()
        || name.len() > 128
        || matches!(name, "." | "..")
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid batch name",
        ));
    }

    Ok(format!("batch-{name}"))
}

impl BatchStore {
    /// Validate a batch identifier before accepting input.
    pub fn validate_name(name: &str) -> io::Result<()> {
        entry_name(name).map(|_| ())
    }

    pub fn open(store: &StoreDirectory) -> io::Result<Self> {
        match mkdirat(store, DIRECTORY, Mode::from_bits_truncate(0o700)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }

        let directory = openat(
            store,
            DIRECTORY,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let metadata = fstat(&directory)?;

        if metadata.st_uid != geteuid().as_raw() || metadata.st_mode & 0o7777 != 0o700 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Insecure batch directory",
            ));
        }

        Ok(Self { directory })
    }

    fn lock(&self, operation: FlockOperation) -> io::Result<OwnedFd> {
        let descriptor = openat(
            &self.directory,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        flock(&descriptor, operation)?;

        Ok(descriptor)
    }

    fn open_entry(&self, entry: &str, writable: bool) -> io::Result<File> {
        let access = if writable {
            OFlags::RDWR
        } else {
            OFlags::RDONLY
        };

        let descriptor = openat(
            &self.directory,
            entry,
            access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let metadata = fstat(&descriptor)?;

        if FileType::from_raw_mode(metadata.st_mode) != FileType::RegularFile
            || metadata.st_uid != geteuid().as_raw()
            || metadata.st_mode & 0o7777 != 0o600
            || metadata.st_nlink != 1
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Invalid batch storage entry",
            ));
        }

        Ok(File::from(descriptor))
    }

    fn read_commit(&self, name: &str) -> io::Result<Option<Commit>> {
        let mut file = match self.open_entry(name, false) {
            Ok(file) => file,

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }

            Err(error) => return Err(error),
        };

        if file.metadata()?.len() != COMMIT_SIZE as u64 {
            return Err(invalid("Incorrect batch commit length"));
        }

        let mut bytes = [0_u8; COMMIT_SIZE];

        file.read_exact(&mut bytes)?;

        Ok(Some(Commit::decode(bytes)?))
    }

    fn anonymous_file(&self) -> io::Result<File> {
        let descriptor = openat(
            &self.directory,
            ".",
            OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;

        fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

        Ok(File::from(descriptor))
    }

    fn link_file(&self, file: &File, entry: &str) -> io::Result<()> {
        let path = format!("/proc/self/fd/{}", file.as_raw_fd(),);

        linkat(
            CWD,
            path.as_str(),
            &self.directory,
            entry,
            AtFlags::SYMLINK_FOLLOW,
        )?;

        Ok(())
    }

    fn remove_optional(&self, entry: &str) -> io::Result<()> {
        match unlinkat(&self.directory, entry, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn publish_commit(&self, name: &str, commit: Commit) -> io::Result<()> {
        let mut staged = self.anonymous_file()?;

        staged.write_all(&commit.encode())?;
        staged.sync_all()?;

        self.link_file(&staged, STAGING)?;

        if let Err(error) = renameat(&self.directory, STAGING, &self.directory, name) {
            let _ = self.remove_optional(STAGING);

            return Err(error.into());
        }

        Ok(())
    }

    pub fn open_batch(&self, name: &str) -> io::Result<BatchReader> {
        let entry = entry_name(name)?;
        let commit_name = format!("commit-{name}");

        let _lock = self.lock(FlockOperation::LockShared)?;

        let commit = self
            .read_commit(&commit_name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No committed batch"))?;

        let file = self.open_entry(&entry, false)?;

        commit.validate(&file)?;

        Ok(BatchReader {
            reader: file.take(commit.length),
            length: commit.length,
        })
    }

    /// Append only newly prepared report bytes.
    ///
    /// The caller must complete command execution
    /// before entering this transaction.
    pub fn append(&self, name: &str, mut source: impl Read) -> io::Result<u64> {
        let entry = entry_name(name)?;
        let commit_name = format!("commit-{name}");

        let _lock = self.lock(FlockOperation::LockExclusive)?;

        self.remove_optional(STAGING)?;

        if let Some(previous) = self.read_commit(&commit_name)? {
            let mut file = self.open_entry(&entry, true)?;

            previous.validate(&file)?;

            // Recover an interrupted append without
            // changing any previously committed byte.
            file.set_len(previous.length)?;

            file.seek(SeekFrom::Start(previous.length))?;

            let result = (|| {
                let appended = io::copy(&mut source, &mut file)?;

                let length = previous
                    .length
                    .checked_add(appended)
                    .ok_or_else(|| invalid("Batch length overflow"))?;

                file.sync_data()?;

                self.publish_commit(&commit_name, Commit { length, ..previous })?;

                Ok(appended)
            })();

            if result.is_err() {
                // Commit publication has not succeeded.
                // Best-effort immediate tail recovery.
                // The old commit remains authoritative.
                let _ = file.set_len(previous.length);
            }

            return result;
        }

        // Without a commit record, an existing validated
        // data entry is an unpublished generation.
        match self.open_entry(&entry, false) {
            Ok(_orphan) => {
                self.remove_optional(&entry)?;
            }

            Err(error) if error.kind() == io::ErrorKind::NotFound => {}

            Err(error) => return Err(error),
        }

        let mut file = self.anonymous_file()?;

        let appended = io::copy(&mut source, &mut file)?;

        file.sync_all()?;

        let commit = Commit::for_file(&file, appended)?;

        self.link_file(&file, &entry)?;

        if let Err(error) = self.publish_commit(&commit_name, commit) {
            let _ = self.remove_optional(&entry);

            return Err(error);
        }

        Ok(appended)
    }

    /// Resolve the retained private directory to its
    /// filesystem path and verify its current identity.
    fn directory_path(&self) -> io::Result<std::path::PathBuf> {
        use std::os::unix::fs::MetadataExt;

        let path = std::fs::read_link(format!("/proc/self/fd/{}", self.directory.as_raw_fd()))?;

        let metadata = std::fs::symlink_metadata(&path)?;
        let retained = fstat(&self.directory)?;

        if !path.is_absolute()
            || !metadata.is_dir()
            || metadata.dev() != retained.st_dev
            || metadata.ino() != retained.st_ino
        {
            return Err(invalid("Batch directory identity changed"));
        }

        Ok(path)
    }

    /// Materialize a private, independently published
    /// snapshot containing only committed report bytes.
    ///
    /// The returned path is refreshed by subsequent
    /// exports and retired by explicit batch clearing.
    pub fn export_snapshot(&self, name: &str) -> io::Result<std::path::PathBuf> {
        let entry = entry_name(name)?;
        let commit_name = format!("commit-{name}");
        let export_name = format!("export-{name}.txt");

        let _lock = self.lock(FlockOperation::LockExclusive)?;

        self.remove_optional(EXPORT_STAGING)?;

        let commit = self
            .read_commit(&commit_name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No committed batch"))?;

        let file = self.open_entry(&entry, false)?;

        commit.validate(&file)?;

        let path = self.directory_path()?.join(&export_name);

        // A pre-existing export must meet the same
        // private regular-file contract as other entries.
        match self.open_entry(&export_name, false) {
            Ok(_previous) => {}

            Err(error) if error.kind() == io::ErrorKind::NotFound => {}

            Err(error) => return Err(error),
        }

        let mut reader = BatchReader {
            reader: file.take(commit.length),
            length: commit.length,
        };

        let mut staged = self.anonymous_file()?;

        let copied = io::copy(&mut reader, &mut staged)?;

        if copied != commit.length {
            return Err(invalid("Incomplete batch snapshot export"));
        }

        staged.sync_all()?;

        self.link_file(&staged, EXPORT_STAGING)?;

        if let Err(error) = renameat(
            &self.directory,
            EXPORT_STAGING,
            &self.directory,
            export_name.as_str(),
        ) {
            let _ = self.remove_optional(EXPORT_STAGING);

            return Err(error.into());
        }

        Ok(path)
    }

    pub fn clear(&self, name: &str) -> io::Result<()> {
        let entry = entry_name(name)?;
        let commit_name = format!("commit-{name}");
        let export_name = format!("export-{name}.txt");

        let _lock = self.lock(FlockOperation::LockExclusive)?;

        self.remove_optional(STAGING)?;
        self.remove_optional(EXPORT_STAGING)?;

        let commit = self.read_commit(&commit_name)?;

        // Reject unsafe export entries before retiring
        // any existing committed report.
        match self.open_entry(&export_name, false) {
            Ok(_export) => {}

            Err(error) if error.kind() == io::ErrorKind::NotFound => {}

            Err(error) => return Err(error),
        }

        match self.open_entry(&entry, false) {
            Ok(file) => {
                if let Some(commit) = commit {
                    commit.validate(&file)?;
                }

                // Retire visibility before unlinking
                // the data generation.
                self.remove_optional(&commit_name)?;
                self.remove_optional(&entry)?;
                self.remove_optional(&export_name)
            }

            Err(error) if error.kind() == io::ErrorKind::NotFound && commit.is_none() => {
                self.remove_optional(&export_name)
            }

            Err(error) => Err(error),
        }
    }
}
