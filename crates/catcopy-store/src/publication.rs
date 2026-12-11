//! Native atomic payload publication.
//!
//! All filesystem operations are relative to the
//! qualified store directory descriptor.

use crate::media_format::{encode_header, write_extension};
use catcopy_core::MediaType;

use crate::{StoreDirectory, format::HEADER_SIZE};

use catcopy_core::{ContentIntegrity, PayloadId, PayloadKind, PayloadMetadata, transfer_stream};

use rustix::fs::{AtFlags, CWD, Mode, OFlags, fchmod, linkat, openat};

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;

impl StoreDirectory {
    /// Publish an independent immutable-by-contract payload.
    ///
    /// The caller's stream is consumed exactly once.
    /// Successful publication never replaces an existing entry.
    ///
    /// Atomic visibility is guaranteed on a supporting
    /// filesystem. Directory crash durability is not yet
    /// part of this interface.
    pub fn publish(&self, source: impl Read, kind: PayloadKind) -> io::Result<PayloadMetadata> {
        let id = PayloadId::generate().map_err(|error| io::Error::other(error.to_string()))?;

        self.publish_with_id(source, kind, id, None)
    }

    /// Publish only if the received bytes match
    /// independently supplied content integrity.
    ///
    /// A mismatch never creates a published entry.
    /// Expected integrity must come from a trusted source.
    ///
    /// A fresh local publication identity is assigned.
    pub fn publish_verified(
        &self,
        source: impl Read,
        kind: PayloadKind,
        expected: ContentIntegrity,
    ) -> io::Result<PayloadMetadata> {
        let id = PayloadId::generate().map_err(|error| io::Error::other(error.to_string()))?;

        self.publish_with_id(source, kind, id, Some(expected))
    }

    fn publish_with_id(
        &self,
        source: impl Read,
        kind: PayloadKind,
        id: PayloadId,
        expected: Option<ContentIntegrity>,
    ) -> io::Result<PayloadMetadata> {
        let name = id.to_string();

        let (file, metadata) = self.stage_payload(source, kind, id, expected)?;

        // Publish the completed anonymous inode.
        // linkat cannot replace an existing entry.
        //
        // The procfs descriptor reference permits
        // unprivileged publication without resolving
        // the original store directory pathname.
        let descriptor_path = format!("/proc/self/fd/{}", file.as_raw_fd());

        linkat(
            CWD,
            descriptor_path.as_str(),
            self,
            name.as_str(),
            AtFlags::SYMLINK_FOLLOW,
        )?;

        Ok(metadata)
    }
}

impl StoreDirectory {
    /// Prepare a complete anonymous payload.
    ///
    /// No directory entry is created by this operation.
    pub(crate) fn stage_payload(
        &self,
        source: impl Read,
        kind: PayloadKind,
        id: PayloadId,
        expected: Option<ContentIntegrity>,
    ) -> io::Result<(File, PayloadMetadata)> {
        self.stage_typed_payload(source, kind, id, expected, None)
    }

    pub(crate) fn stage_typed_payload(
        &self,
        source: impl Read,
        kind: PayloadKind,
        id: PayloadId,
        expected: Option<ContentIntegrity>,
        media_type: Option<&MediaType>,
    ) -> io::Result<(File, PayloadMetadata)> {
        // Anonymous staging has no directory entry.
        // The kernel releases unpublished storage when
        // its final descriptor closes.
        let descriptor = openat(
            self,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;

        // Establish exact permissions regardless of umask.
        fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

        let mut file = File::from(descriptor);

        file.write_all(&[0_u8; HEADER_SIZE])?;

        if let Some(media_type) = media_type {
            write_extension(&mut file, media_type)?;
        }

        let integrity = match expected {
            Some(expected) => {
                // Consume at most the expected length plus
                // one byte to detect oversized input.
                let limit = expected.size.saturating_add(1);

                let actual = transfer_stream(source.take(limit), &mut file)?;

                if actual != expected {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Imported payload integrity mismatch",
                    ));
                }

                actual
            }
            None => transfer_stream(source, &mut file)?,
        };

        let metadata = PayloadMetadata {
            id,
            kind,
            integrity,
        };

        file.seek(SeekFrom::Start(0))?;

        file.write_all(&encode_header(&metadata, media_type))?;

        file.sync_all()?;

        Ok((file, metadata))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn collision_cannot_replace_existing_payload() {
        let fixture = tempfile::tempdir().unwrap();

        std::fs::set_permissions(
            fixture.path(),
            <std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(0o700),
        )
        .unwrap();
        let store = StoreDirectory::open(fixture.path()).unwrap();

        let id = PayloadId::from_bytes([0xA5; 16]);

        store
            .publish_with_id(&b"original"[..], PayloadKind::Bytes, id, None)
            .unwrap();

        let path = fixture.path().join(id.to_string());

        let original = fs::read(&path).unwrap();

        let error = store
            .publish_with_id(&b"replacement"[..], PayloadKind::Bytes, id, None)
            .unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);

        assert_eq!(fs::read(path).unwrap(), original);

        assert_eq!(fs::read_dir(fixture.path()).unwrap().count(), 1);
    }
}
