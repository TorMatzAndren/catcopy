//! Independent named command-report storage.
//!
//! Batch mutations never acquire the clipboard selection
//! mutation lock. Batch readers retain immutable snapshots.

use crate::StoreDirectory;

use rustix::fd::OwnedFd;
use rustix::fs::{
    AtFlags, CWD, FileType, FlockOperation, Mode, OFlags, fchmod, flock, fstat, linkat, mkdirat,
    openat, renameat, unlinkat,
};
use rustix::io::Errno;
use rustix::process::geteuid;

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::AsRawFd;

const DIRECTORY: &str = ".batches";
const STAGING: &str = ".staging";

pub struct BatchStore {
    directory: OwnedFd,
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
    /// Establish a private namespace beneath the
    /// already validated native storage directory.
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

    fn lock(&self) -> io::Result<OwnedFd> {
        let descriptor = openat(
            &self.directory,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        flock(&descriptor, FlockOperation::LockExclusive)?;

        Ok(descriptor)
    }

    fn open_entry(&self, entry: &str) -> io::Result<File> {
        let descriptor = openat(
            &self.directory,
            entry,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let metadata = fstat(&descriptor)?;

        if FileType::from_raw_mode(metadata.st_mode) != FileType::RegularFile
            || metadata.st_uid != geteuid().as_raw()
            || metadata.st_mode & 0o7777 != 0o600
            || metadata.st_nlink > 1
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Invalid batch storage entry",
            ));
        }

        Ok(File::from(descriptor))
    }

    /// Retain the current complete batch snapshot.
    ///
    /// Replacement or clearing does not invalidate
    /// a previously opened reader.
    pub fn open_batch(&self, name: &str) -> io::Result<File> {
        self.open_entry(&entry_name(name)?)
    }

    fn remove_optional(&self, entry: &str) -> io::Result<()> {
        match unlinkat(&self.directory, entry, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Atomically append a prepared report.
    ///
    /// This initial implementation creates a replacement
    /// snapshot containing the old bytes and new report.
    ///
    /// The input must be prepared before this operation.
    /// Do not hold the batch lock around command execution.
    pub fn append(&self, name: &str, mut source: impl Read) -> io::Result<u64> {
        let entry = entry_name(name)?;

        let _lock = self.lock()?;

        self.remove_optional(STAGING)?;

        let previous = match self.open_entry(&entry) {
            Ok(file) => Some(file),

            Err(error) if error.kind() == io::ErrorKind::NotFound => None,

            Err(error) => return Err(error),
        };

        let descriptor = openat(
            &self.directory,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;

        fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

        let mut staged = File::from(descriptor);

        if let Some(mut previous) = previous {
            io::copy(&mut previous, &mut staged)?;
        }

        let appended = io::copy(&mut source, &mut staged)?;

        staged.sync_all()?;

        let descriptor_path = format!("/proc/self/fd/{}", staged.as_raw_fd(),);

        linkat(
            CWD,
            descriptor_path.as_str(),
            &self.directory,
            STAGING,
            AtFlags::SYMLINK_FOLLOW,
        )?;

        if let Err(error) = renameat(&self.directory, STAGING, &self.directory, entry.as_str()) {
            let _ = self.remove_optional(STAGING);

            return Err(error.into());
        }

        Ok(appended)
    }

    /// Clear a batch without affecting other batches
    /// or clipboard and artifact storage.
    pub fn clear(&self, name: &str) -> io::Result<()> {
        let entry = entry_name(name)?;

        let _lock = self.lock()?;

        self.remove_optional(STAGING)?;

        match self.open_entry(&entry) {
            Ok(_snapshot) => self.remove_optional(&entry),

            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),

            Err(error) => Err(error),
        }
    }
}
