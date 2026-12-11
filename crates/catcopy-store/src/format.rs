//! Initial internal storage format.
//!
//! Integer fields use little-endian byte order.
//! This is not a public network protocol.

use catcopy_core::{ContentDigest, ContentIntegrity, PayloadId, PayloadKind, PayloadMetadata};

use std::io;

pub const HEADER_SIZE: usize = 64;

const MAGIC: [u8; 4] = *b"CCPY";
const VERSION: u16 = 1;

pub fn encode(metadata: &PayloadMetadata) -> [u8; HEADER_SIZE] {
    let mut header = [0_u8; HEADER_SIZE];

    header[..4].copy_from_slice(&MAGIC);

    header[4..6].copy_from_slice(&VERSION.to_le_bytes());

    header[6] = match metadata.kind {
        PayloadKind::Bytes => 1,
        PayloadKind::Text => 2,
        PayloadKind::FileReference => 3,
        PayloadKind::Artifact => 4,
    };

    header[8..24].copy_from_slice(metadata.id.as_bytes());

    header[24..32].copy_from_slice(&metadata.integrity.size.to_le_bytes());

    header[32..64].copy_from_slice(metadata.integrity.sha256.as_bytes());

    header
}

pub fn decode(header: &[u8]) -> io::Result<PayloadMetadata> {
    let invalid = |message| io::Error::new(io::ErrorKind::InvalidData, message);

    let header: &[u8; HEADER_SIZE] = header
        .try_into()
        .map_err(|_| invalid("Invalid header length"))?;

    if header[..4] != MAGIC {
        return Err(invalid("Invalid storage signature"));
    }

    let version = u16::from_le_bytes([header[4], header[5]]);

    if version != VERSION {
        return Err(invalid("Unsupported storage version"));
    }

    if header[7] != 0 {
        return Err(invalid("Invalid reserved field"));
    }

    let kind = match header[6] {
        1 => PayloadKind::Bytes,
        2 => PayloadKind::Text,
        3 => PayloadKind::FileReference,
        4 => PayloadKind::Artifact,
        _ => return Err(invalid("Unknown payload kind")),
    };

    let mut id = [0_u8; 16];
    id.copy_from_slice(&header[8..24]);

    let mut size = [0_u8; 8];
    size.copy_from_slice(&header[24..32]);

    let mut digest = [0_u8; 32];
    digest.copy_from_slice(&header[32..64]);

    Ok(PayloadMetadata {
        id: PayloadId::from_bytes(id),
        kind,
        integrity: ContentIntegrity {
            size: u64::from_le_bytes(size),
            sha256: ContentDigest::from_bytes(digest),
        },
    })
}
