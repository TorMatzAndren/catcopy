//! Native multi-representation clipboard format.
//!
//! Layout:
//!   4 bytes: CCPB signature
//!   2 bytes: format version, little endian
//!   2 bytes: representation count, little endian
//!  16 bytes: bundle identity
//!
//! Each directory entry:
//!   2 bytes: media-type declaration length
//!   8 bytes: payload length
//!  32 bytes: payload SHA-256
//!   N bytes: validated media-type declaration
//!
//! Original payloads follow in directory order.
//! Offsets are derived from validated lengths.

use catcopy_core::{ContentDigest, ContentIntegrity, MAX_MEDIA_TYPE_LENGTH, MediaType, PayloadId};

use std::collections::HashSet;
use std::io::{self, Read, Write};

const MAGIC: &[u8; 4] = b"CCPB";
const VERSION: u16 = 1;

pub const HEADER_SIZE: u64 = 24;
pub const ENTRY_PREFIX_SIZE: u64 = 42;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Representation {
    pub media_type: MediaType,
    pub integrity: ContentIntegrity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepresentationLocation {
    pub representation: Representation,
    pub offset: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleIndex {
    pub id: PayloadId,
    entries: Vec<RepresentationLocation>,
    directory_size: u64,
    total_size: u64,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn add(a: u64, b: u64) -> io::Result<u64> {
    a.checked_add(b)
        .ok_or_else(|| invalid("Bundle length overflow"))
}

impl BundleIndex {
    pub fn new(id: PayloadId, representations: Vec<Representation>) -> io::Result<Self> {
        if representations.is_empty() {
            return Err(invalid("Empty representation bundle"));
        }

        u16::try_from(representations.len())
            .map_err(|_| invalid("Representation count overflow"))?;

        let mut names = HashSet::new();
        let mut directory_size = HEADER_SIZE;

        for representation in &representations {
            let name = representation.media_type.as_str();

            if !names.insert(name) {
                return Err(invalid("Duplicate media-type declaration"));
            }

            directory_size = add(directory_size, ENTRY_PREFIX_SIZE)?;

            directory_size = add(directory_size, name.len() as u64)?;
        }

        let mut offset = directory_size;
        let mut entries = Vec::new();

        for representation in representations {
            let next = add(offset, representation.integrity.size)?;

            entries.push(RepresentationLocation {
                representation,
                offset,
            });

            offset = next;
        }

        Ok(Self {
            id,
            entries,
            directory_size,
            total_size: offset,
        })
    }

    pub fn entries(&self) -> &[RepresentationLocation] {
        &self.entries
    }

    pub fn directory_size(&self) -> u64 {
        self.directory_size
    }

    pub fn total_size(&self) -> u64 {
        self.total_size
    }

    /// The first representation is the default.
    pub fn default_representation(&self) -> &RepresentationLocation {
        &self.entries[0]
    }

    pub fn find(&self, media_type: &MediaType) -> Option<&RepresentationLocation> {
        self.entries
            .iter()
            .find(|entry| &entry.representation.media_type == media_type)
    }

    pub fn write(&self, mut destination: impl Write) -> io::Result<()> {
        let count = u16::try_from(self.entries.len())
            .map_err(|_| invalid("Representation count overflow"))?;

        destination.write_all(MAGIC)?;
        destination.write_all(&VERSION.to_le_bytes())?;
        destination.write_all(&count.to_le_bytes())?;
        destination.write_all(self.id.as_bytes())?;

        for entry in &self.entries {
            let representation = &entry.representation;

            let name = representation.media_type.as_str().as_bytes();

            let length =
                u16::try_from(name.len()).map_err(|_| invalid("Media-type length overflow"))?;

            destination.write_all(&length.to_le_bytes())?;

            destination.write_all(&representation.integrity.size.to_le_bytes())?;

            destination.write_all(representation.integrity.sha256.as_bytes())?;

            destination.write_all(name)?;
        }

        Ok(())
    }

    /// Read and validate a directory from a complete
    /// bundle of known file length.
    ///
    /// Does not read or authenticate payload bytes.
    pub fn read(mut source: impl Read, file_length: u64) -> io::Result<Self> {
        if file_length < HEADER_SIZE {
            return Err(invalid("Incomplete bundle header"));
        }

        let mut header = [0_u8; HEADER_SIZE as usize];

        source.read_exact(&mut header)?;

        if &header[..4] != MAGIC {
            return Err(invalid("Invalid bundle signature"));
        }

        let version = u16::from_le_bytes([header[4], header[5]]);

        if version != VERSION {
            return Err(invalid("Unsupported bundle version"));
        }

        let count = usize::from(u16::from_le_bytes([header[6], header[7]]));

        if count == 0 {
            return Err(invalid("Empty representation bundle"));
        }

        // Every entry requires its fixed prefix and
        // at least three bytes for a concrete type.
        let minimum = add(HEADER_SIZE, count as u64 * (ENTRY_PREFIX_SIZE + 3))?;

        if minimum > file_length {
            return Err(invalid("Incomplete representation directory"));
        }

        let mut identity = [0_u8; 16];

        identity.copy_from_slice(&header[8..24]);

        let id = PayloadId::from_bytes(identity);

        let mut representations = Vec::new();
        let mut consumed = HEADER_SIZE;

        for _ in 0..count {
            consumed = add(consumed, ENTRY_PREFIX_SIZE)?;

            if consumed > file_length {
                return Err(invalid("Incomplete representation entry"));
            }

            let mut prefix = [0_u8; 42];

            source.read_exact(&mut prefix)?;

            let length = usize::from(u16::from_le_bytes([prefix[0], prefix[1]]));

            if length == 0 || length > MAX_MEDIA_TYPE_LENGTH {
                return Err(invalid("Invalid media-type length"));
            }

            consumed = add(consumed, length as u64)?;

            if consumed > file_length {
                return Err(invalid("Incomplete media-type declaration"));
            }

            let mut size_bytes = [0_u8; 8];
            size_bytes.copy_from_slice(&prefix[2..10]);

            let size = u64::from_le_bytes(size_bytes);

            let mut digest = [0_u8; 32];
            digest.copy_from_slice(&prefix[10..42]);

            let mut declaration = vec![0_u8; length];

            source.read_exact(&mut declaration)?;

            let declaration = std::str::from_utf8(&declaration)
                .map_err(|_| invalid("Invalid media-type encoding"))?;

            let media_type: MediaType = declaration
                .parse()
                .map_err(|_| invalid("Invalid stored media type"))?;

            representations.push(Representation {
                media_type,
                integrity: ContentIntegrity {
                    size,
                    sha256: ContentDigest::from_bytes(digest),
                },
            });
        }

        let index = Self::new(id, representations)?;

        if index.directory_size != consumed {
            return Err(invalid("Noncanonical representation directory"));
        }

        if index.total_size != file_length {
            return Err(invalid("Bundle length mismatch"));
        }

        Ok(index)
    }
}
