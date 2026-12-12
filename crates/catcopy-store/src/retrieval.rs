//! Descriptor-relative payload retrieval and release.
//!
//! Metadata inspection is distinct from content verification.
//! Published entries are immutable by API contract.

use crate::{StoreDirectory, media_format::read_header};

use catcopy_core::MediaType;
use catcopy_core::{PayloadId, PayloadMetadata, inspect_stream};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, openat, unlinkat};

use rustix::process::geteuid;

use std::fs::File;
use std::io::{self, Read, Take};

/// A payload stream positioned after its storage header.
///
/// Reading is bounded by the declared payload size.
/// Integrity verification is a separate operation.
#[derive(Debug)]
pub struct PayloadReader {
    metadata: PayloadMetadata,
    media_type: Option<MediaType>,
    reader: Take<File>,
}

impl PayloadReader {
    /// Explicit stored declaration, if present.
    pub fn media_type(&self) -> Option<&MediaType> {
        self.media_type.as_ref()
    }

    /// Untyped payloads are exposed as opaque bytes.
    pub fn effective_media_type(&self) -> &str {
        self.media_type()
            .map_or("application/octet-stream", MediaType::as_str)
    }

    pub fn metadata(&self) -> &PayloadMetadata {
        &self.metadata
    }

    /// History eligibility of this retained inode.
    pub fn history_policy(&self) -> io::Result<crate::HistoryPolicy> {
        crate::publication_privacy::read(self.reader.get_ref())
    }

    pub fn remaining(&self) -> u64 {
        self.reader.limit()
    }
}

impl Read for PayloadReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.reader.read(buffer)
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn denied(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

impl StoreDirectory {
    /// Open a published payload without following symlinks.
    ///
    /// Validates type, ownership, permissions, link count,
    /// format version, identity and stored length.
    ///
    /// Does not independently verify the content digest.
    pub fn open_payload(&self, id: PayloadId) -> io::Result<PayloadReader> {
        self.open_entry(&id.to_string(), Some(id))
    }

    pub(crate) fn open_payload_file(&self, name: &str, require_link: bool) -> io::Result<File> {
        let descriptor = openat(
            self,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )?;

        let stat = fstat(&descriptor)?;

        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(invalid("Payload is not a regular file"));
        }

        if stat.st_uid != geteuid().as_raw() {
            return Err(denied("Payload has incorrect ownership"));
        }

        if stat.st_mode & 0o7777 != 0o600 {
            return Err(denied("Payload permissions must be 0600"));
        }

        if stat.st_nlink > 1 || (stat.st_nlink == 0 && require_link) {
            return Err(denied("Payload must have exactly one link"));
        }

        let file = File::from(descriptor);

        Ok(file)
    }

    pub(crate) fn open_entry(
        &self,
        name: &str,
        expected_id: Option<PayloadId>,
    ) -> io::Result<PayloadReader> {
        let file = self.open_payload_file(name, expected_id.is_some())?;

        Self::decode_payload_file(file, expected_id)
    }

    pub(crate) fn decode_payload_file(
        mut file: File,
        expected_id: Option<PayloadId>,
    ) -> io::Result<PayloadReader> {
        let (metadata, media_type, prefix_length) = read_header(&mut file)?;

        if expected_id.is_some_and(|id| metadata.id != id) {
            return Err(invalid("Payload identity mismatch"));
        }

        let expected_length = metadata
            .integrity
            .size
            .checked_add(prefix_length)
            .ok_or_else(|| invalid("Payload length overflow"))?;

        let actual_length = file.metadata()?.len();

        if actual_length != expected_length {
            return Err(invalid("Stored payload length mismatch"));
        }

        let reader = file.take(metadata.integrity.size);

        Ok(PayloadReader {
            metadata,
            media_type,
            reader,
        })
    }

    /// Inspect structurally validated metadata.
    ///
    /// Does not establish content integrity.
    pub fn inspect(&self, id: PayloadId) -> io::Result<PayloadMetadata> {
        let reader = self.open_payload(id)?;

        Ok(*reader.metadata())
    }

    /// Independently verify the stored payload bytes.
    pub fn verify(&self, id: PayloadId) -> io::Result<PayloadMetadata> {
        let mut reader = self.open_payload(id)?;

        let metadata = *reader.metadata();

        let actual = inspect_stream(&mut reader)?;

        if actual != metadata.integrity {
            return Err(invalid("Payload integrity mismatch"));
        }

        Ok(metadata)
    }

    /// Remove a published entry from the store.
    ///
    /// Existing open descriptors remain readable.
    /// New opens fail once removal completes.
    ///
    /// This is namespace removal, not secure erasure.
    pub fn remove(&self, id: PayloadId) -> io::Result<()> {
        // Refuse malformed or unsafe entries.
        let _reader = self.open_payload(id)?;

        let name = id.to_string();

        unlinkat(self, name.as_str(), AtFlags::empty())?;

        Ok(())
    }
}

impl PayloadReader {
    pub(crate) fn into_representation_reader(mut self) -> io::Result<crate::RepresentationReader> {
        self.representation_reader()
    }

    pub(crate) fn representation_reader(&mut self) -> io::Result<crate::RepresentationReader> {
        use std::io::Seek;

        let length = self.reader.limit();

        let offset = self.reader.get_mut().stream_position()?;

        let file = self.reader.get_ref().try_clone()?;

        crate::RepresentationReader::new(file, offset, length)
    }
}
