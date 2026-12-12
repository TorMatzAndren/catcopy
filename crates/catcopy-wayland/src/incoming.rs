//! Bounded incoming representation acquisition.
//!
//! Incoming payload length is established by EOF.
//! Incomplete representations remain anonymous and
//! cannot replace the native selection.

use catcopy_store::StoreDirectory;

use rustix::fs::{Mode, OFlags, fchmod, fcntl_getfl, fcntl_setfl, openat};

use rustix::pipe::{PipeFlags, pipe_with};

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use crate::outgoing::SCRATCH_SIZE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Advanced(usize),
    Blocked,
    Complete,
}

pub struct Incoming {
    source: File,
    staging: File,
    received: u64,
    complete: bool,
    failed: bool,
}

impl AsFd for Incoming {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.source.as_fd()
    }
}

impl Incoming {
    /// Establish an incoming pipe with a nonblocking
    /// receiving end and an ordinary blocking writer.
    ///
    /// The writer can be passed directly to a Wayland
    /// data-offer receive request.
    pub fn new(store: &StoreDirectory) -> io::Result<(Self, OwnedFd)> {
        let (receive, send) = pipe_with(PipeFlags::CLOEXEC)?;

        let flags = fcntl_getfl(&receive)?;

        fcntl_setfl(&receive, flags | OFlags::NONBLOCK)?;

        let descriptor = openat(
            store,
            ".",
            OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;

        fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

        Ok((
            Self {
                source: File::from(receive),
                staging: File::from(descriptor),
                received: 0,
                complete: false,
                failed: false,
            },
            send,
        ))
    }

    pub fn received(&self) -> u64 {
        self.received
    }

    /// Perform one bounded pipe read.
    ///
    /// WouldBlock leaves the current staging inode
    /// and byte count intact.
    ///
    /// A failed transfer cannot subsequently be
    /// presented as a completed representation.
    pub fn step(&mut self, scratch: &mut [u8; SCRATCH_SIZE]) -> io::Result<Progress> {
        if self.complete || self.failed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Incoming transfer already terminated",
            ));
        }

        let result = self.advance(scratch);

        if result.is_err() {
            self.failed = true;
        }

        result
    }

    fn advance(&mut self, scratch: &mut [u8; SCRATCH_SIZE]) -> io::Result<Progress> {
        let count = loop {
            match self.source.read(scratch) {
                Ok(count) => break count,

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }

                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(Progress::Blocked);
                }

                Err(error) => return Err(error),
            }
        };

        if count == 0 {
            self.complete = true;

            return Ok(Progress::Complete);
        }

        let received = self
            .received
            .checked_add(count as u64)
            .ok_or_else(|| io::Error::other("Incoming representation length overflow"))?;

        self.staging.write_all(&scratch[..count])?;

        self.received = received;

        Ok(Progress::Advanced(count))
    }

    /// Recover a completed anonymous representation.
    ///
    /// No selection or history state is modified.
    /// The caller can subsequently pass the file to
    /// the native atomic bundle publication API.
    pub fn finish(mut self) -> io::Result<File> {
        if !self.complete || self.failed {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Incoming representation incomplete",
            ));
        }

        if self.staging.metadata()?.len() != self.received {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Incoming representation extent mismatch",
            ));
        }

        self.staging.seek(SeekFrom::Start(0))?;

        Ok(self.staging)
    }
}
