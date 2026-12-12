//! Bounded nonblocking outgoing representation transfers.
//!
//! The caller owns scheduling and readiness notification.
//! One step performs at most one bounded representation
//! read and one successful pipe write.

use catcopy_store::RepresentationReader;

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};

use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

pub const SCRATCH_SIZE: usize = 65536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Advanced(usize),
    Blocked,
    Complete,
    Disconnected,
}

pub struct Transfer {
    reader: RepresentationReader,
    destination: File,
    sent: u64,
    finished: bool,
}

impl AsFd for Transfer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.destination.as_fd()
    }
}

impl Transfer {
    /// Adopt the supplied outgoing descriptor.
    ///
    /// The descriptor is placed into nonblocking mode
    /// before any payload is written.
    pub fn new(reader: RepresentationReader, destination: OwnedFd) -> io::Result<Self> {
        if reader.position() != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Outgoing reader must start at zero",
            ));
        }

        let flags = fcntl_getfl(&destination)?;

        fcntl_setfl(&destination, flags | OFlags::NONBLOCK)?;

        Ok(Self {
            reader,
            destination: File::from(destination),
            sent: 0,
            finished: false,
        })
    }

    pub fn sent(&self) -> u64 {
        self.sent
    }

    pub fn remaining(&self) -> u64 {
        self.reader.len() - self.sent
    }

    /// Advance this transfer without waiting for pipe
    /// capacity. The scratch buffer belongs to the caller
    /// and may be reused across unrelated transfers.
    ///
    /// Only successfully written bytes advance the offset.
    /// Any unwritten suffix remains in the retained inode.
    ///
    /// The caller must drop completed or disconnected
    /// transfers promptly to close the destination.
    pub fn step(&mut self, scratch: &mut [u8; SCRATCH_SIZE]) -> io::Result<Progress> {
        if self.finished {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Outgoing transfer already terminated",
            ));
        }

        if self.remaining() == 0 {
            self.finished = true;

            return Ok(Progress::Complete);
        }

        let count = self.reader.read_at(scratch, self.sent)?;

        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete outgoing representation",
            ));
        }

        loop {
            match self.destination.write(&scratch[..count]) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "Outgoing descriptor made no progress",
                    ));
                }

                Ok(written) => {
                    self.sent += written as u64;

                    if self.remaining() == 0 {
                        self.finished = true;

                        return Ok(Progress::Complete);
                    }

                    return Ok(Progress::Advanced(written));
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }

                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(Progress::Blocked);
                }

                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                    self.finished = true;

                    return Ok(Progress::Disconnected);
                }

                Err(error) => return Err(error),
            }
        }
    }
}
