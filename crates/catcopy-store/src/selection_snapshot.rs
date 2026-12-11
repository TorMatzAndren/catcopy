//! Unified single and multi-representation snapshots.
//!
//! Format detection and decoding always operate on
//! the same retained file descriptor.

use crate::{BundleReader, PayloadReader, StoreDirectory, selection::selection_entry};

use catcopy_core::MediaType;

use std::io::{self, Read, Seek, SeekFrom, Write};

pub enum SelectionSnapshot {
    Single(PayloadReader),
    Bundle(BundleReader),
}

fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "Requested MIME representation is unavailable",
    )
}

fn incomplete() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "Incomplete clipboard payload")
}

impl StoreDirectory {
    pub fn open_selection_snapshot(&self, name: &str) -> io::Result<SelectionSnapshot> {
        let entry = selection_entry(name)?;

        let mut file = self.open_payload_file(&entry, false)?;

        let mut signature = [0_u8; 4];

        file.read_exact(&mut signature)?;

        file.seek(SeekFrom::Start(0))?;

        match &signature {
            b"CCPY" => Ok(SelectionSnapshot::Single(Self::decode_payload_file(
                file, None,
            )?)),

            b"CCPB" => Ok(SelectionSnapshot::Bundle(BundleReader::from_file(file)?)),

            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unrecognized selection format",
            )),
        }
    }
}

impl SelectionSnapshot {
    pub fn media_types(&self) -> Vec<&str> {
        match self {
            Self::Single(reader) => {
                vec![reader.effective_media_type()]
            }

            Self::Bundle(reader) => reader
                .index()
                .entries()
                .iter()
                .map(|entry| entry.representation.media_type.as_str())
                .collect(),
        }
    }

    /// Stream one representation to a destination.
    ///
    /// The caller controls destination flushing.
    /// Payload integrity is not independently verified
    /// by this ordinary paste operation.
    pub fn paste(
        self,
        requested: Option<&MediaType>,
        mut destination: impl Write,
    ) -> io::Result<u64> {
        match self {
            Self::Single(mut reader) => {
                if let Some(requested) = requested
                    && reader.effective_media_type() != requested.as_str()
                {
                    return Err(unavailable());
                }

                let size = io::copy(&mut reader, &mut destination)?;

                if reader.remaining() != 0 {
                    return Err(incomplete());
                }

                Ok(size)
            }

            Self::Bundle(mut reader) => {
                let mut representation = reader.representation(requested)?;

                let size = io::copy(&mut representation, &mut destination)?;

                if representation.limit() != 0 {
                    return Err(incomplete());
                }

                Ok(size)
            }
        }
    }
}
