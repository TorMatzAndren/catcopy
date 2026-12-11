//! Versioned media-type extension for typed selections.
//!
//! Version 1 remains the original 64-byte payload header.
//! Version 2 adds a little-endian u16 declaration length
//! and the validated media-type declaration before payload.
//!
//! Integrity continues to describe payload bytes only.

use crate::format::{HEADER_SIZE, decode, encode};

use catcopy_core::{MAX_MEDIA_TYPE_LENGTH, MediaType, PayloadMetadata};

use std::io::{self, Read, Write};

const TYPED_VERSION: u16 = 2;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Encode an ordinary header or a typed header.
///
/// The extension is serialized separately so that large
/// payloads need not be buffered or copied.
pub fn encode_header(
    metadata: &PayloadMetadata,
    media_type: Option<&MediaType>,
) -> [u8; HEADER_SIZE] {
    let mut header = encode(metadata);

    if media_type.is_some() {
        header[4..6].copy_from_slice(&TYPED_VERSION.to_le_bytes());
    }

    header
}

/// Write the optional typed metadata extension.
pub fn write_extension(mut destination: impl Write, media_type: &MediaType) -> io::Result<u64> {
    let bytes = media_type.as_str().as_bytes();

    let length = u16::try_from(bytes.len()).map_err(|_| invalid("Media-type length overflow"))?;

    destination.write_all(&length.to_le_bytes())?;

    destination.write_all(bytes)?;

    Ok(2 + u64::from(length))
}

/// Read either storage version.
///
/// Returns metadata, optional media type and total
/// prefix length before the original payload.
pub fn read_header(mut source: impl Read) -> io::Result<(PayloadMetadata, Option<MediaType>, u64)> {
    let mut header = [0_u8; HEADER_SIZE];

    source.read_exact(&mut header)?;

    let version = u16::from_le_bytes([header[4], header[5]]);

    if version != TYPED_VERSION {
        return Ok((decode(&header)?, None, HEADER_SIZE as u64));
    }

    // Reuse every existing structural validation.
    // Only the recognized version field is translated.
    header[4..6].copy_from_slice(&1_u16.to_le_bytes());

    let metadata = decode(&header)?;

    let mut length_bytes = [0_u8; 2];

    source.read_exact(&mut length_bytes)?;

    let length = usize::from(u16::from_le_bytes(length_bytes));

    if length == 0 || length > MAX_MEDIA_TYPE_LENGTH {
        return Err(invalid("Invalid media-type extension length"));
    }

    let mut bytes = vec![0_u8; length];

    source.read_exact(&mut bytes)?;

    let declaration =
        std::str::from_utf8(&bytes).map_err(|_| invalid("Invalid media-type encoding"))?;

    let media_type: MediaType = declaration
        .parse()
        .map_err(|_| invalid("Malformed stored media type"))?;

    Ok((
        metadata,
        Some(media_type),
        HEADER_SIZE as u64 + 2 + length as u64,
    ))
}
