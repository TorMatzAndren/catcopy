//! Independently retained native representation access.
//!
//! The descriptor retains the original publication inode.
//! Positional reads do not share or mutate its seek cursor.
//! No intermediate payload copy is required.

use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;

pub struct RepresentationReader {
    file: File,
    offset: u64,
    length: u64,
    position: u64,
}

impl RepresentationReader {
    pub(crate) fn new(file: File, offset: u64, length: u64) -> io::Result<Self> {
        let end = offset.checked_add(length).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Representation extent overflow")
        })?;

        if end > file.metadata()?.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete representation extent",
            ));
        }

        Ok(Self {
            file,
            offset,
            length,
            position: 0,
        })
    }

    pub fn len(&self) -> u64 {
        self.length
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    pub fn remaining(&self) -> u64 {
        self.length - self.position
    }

    /// Retain the same inode and representation extent,
    /// with an independent sequential reader position.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            file: self.file.try_clone()?,
            offset: self.offset,
            length: self.length,
            position: self.position,
        })
    }

    /// Read relative to the representation, not the
    /// containing native file.
    ///
    /// Never expose headers or adjacent representations.
    pub fn read_at(&self, output: &mut [u8], position: u64) -> io::Result<usize> {
        if position >= self.length || output.is_empty() {
            return Ok(0);
        }

        let available = self.length - position;

        let count = output
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX));

        let offset = self.offset.checked_add(position).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Representation position overflow",
            )
        })?;

        loop {
            match self.file.read_at(&mut output[..count], offset) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Retained representation truncated",
                    ));
                }

                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }

                result => return result,
            }
        }
    }
}

impl Read for RepresentationReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = self.read_at(output, self.position)?;

        self.position += count as u64;

        Ok(count)
    }
}
