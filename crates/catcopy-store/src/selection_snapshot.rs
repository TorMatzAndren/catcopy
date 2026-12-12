//! Unified single and multi-representation snapshots.
//!
//! Format detection and decoding always operate on
//! the same retained file descriptor.

use crate::{BundleReader, PayloadReader, StoreDirectory, selection::selection_entry};

use catcopy_core::{ContentIntegrity, MediaType, PayloadId};

use std::io::{self, Read, Seek, SeekFrom, Write};

/// Metadata for one representation.
///
/// Integrity describes the stored payload declaration.
/// Inspection does not freshly verify payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentationMetadata {
    pub media_type: String,
    pub integrity: ContentIntegrity,
}

/// Metadata from one retained selection snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionMetadata {
    pub id: PayloadId,
    pub representations: Vec<RepresentationMetadata>,
}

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
        if name == "clipboard" {
            let _lock = self.selection_lock()?;

            return self.open_retained_clipboard_locked();
        }

        self.open_selection_snapshot_locked(name)
    }

    /// Internal snapshot acquisition for callers
    /// already holding the selection mutation lock.
    pub(crate) fn open_selection_snapshot_locked(
        &self,
        name: &str,
    ) -> io::Result<SelectionSnapshot> {
        if name == "clipboard" {
            return self.open_retained_clipboard_locked();
        }

        let entry = selection_entry(name)?;

        let file = self.open_payload_file(&entry, false)?;

        Self::decode_selection_snapshot(file)
    }

    pub(crate) fn decode_selection_snapshot(
        mut file: std::fs::File,
    ) -> io::Result<SelectionSnapshot> {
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
    /// Obtain history eligibility from this snapshot,
    /// not from a later lookup of the selection pathname.
    pub fn history_policy(&self) -> io::Result<crate::HistoryPolicy> {
        match self {
            Self::Single(reader) => reader.history_policy(),
            Self::Bundle(reader) => reader.history_policy(),
        }
    }

    /// Obtain publication identity without allocating
    /// a complete metadata projection.
    pub fn id(&self) -> PayloadId {
        match self {
            Self::Single(reader) => reader.metadata().id,
            Self::Bundle(reader) => reader.index().id,
        }
    }

    /// Require this exact publication identity.
    ///
    /// The returned snapshot retains its original
    /// descriptor across later selection replacement.
    pub fn require_id(self, expected: PayloadId) -> io::Result<Self> {
        if self.id() != expected {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Requested clipboard publication is no longer current",
            ));
        }

        Ok(self)
    }

    /// Inspect metadata without reading payload bytes.
    pub fn metadata(&self) -> SelectionMetadata {
        match self {
            Self::Single(reader) => SelectionMetadata {
                id: reader.metadata().id,
                representations: vec![RepresentationMetadata {
                    media_type: reader.effective_media_type().to_owned(),
                    integrity: reader.metadata().integrity,
                }],
            },

            Self::Bundle(reader) => SelectionMetadata {
                id: reader.index().id,
                representations: reader
                    .index()
                    .entries()
                    .iter()
                    .map(|entry| RepresentationMetadata {
                        media_type: entry.representation.media_type.as_str().to_owned(),
                        integrity: entry.representation.integrity,
                    })
                    .collect(),
            },
        }
    }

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

impl SelectionSnapshot {
    /// Retain one exact representation independently
    /// of subsequent selection replacement.
    ///
    /// Existing MIME validation remains authoritative.
    /// This does not consume or clear the native selection.
    pub fn into_representation_reader(
        self,
        requested: Option<&MediaType>,
    ) -> io::Result<crate::RepresentationReader> {
        match self {
            Self::Single(reader) => {
                if let Some(requested) = requested
                    && reader.effective_media_type() != requested.as_str()
                {
                    return Err(unavailable());
                }

                reader.into_representation_reader()
            }

            Self::Bundle(reader) => reader.into_representation_reader(requested),
        }
    }
}

impl SelectionSnapshot {
    /// Construct an independent positional reader from
    /// this retained publication without reopening its
    /// selection pathname or consuming the snapshot.
    ///
    /// Repeated calls retain the same publication inode.
    /// Representation positions remain independent.
    ///
    /// The mutable borrow accommodates the existing
    /// single-payload stream position interface.
    pub fn representation_reader(
        &mut self,
        requested: Option<&MediaType>,
    ) -> io::Result<crate::RepresentationReader> {
        match self {
            Self::Single(reader) => {
                if let Some(requested) = requested
                    && reader.effective_media_type() != requested.as_str()
                {
                    return Err(unavailable());
                }

                reader.representation_reader()
            }

            Self::Bundle(reader) => reader.representation_reader(requested),
        }
    }
}
