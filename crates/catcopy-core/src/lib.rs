#![forbid(unsafe_code)]

//! Native CatCopy payload primitives.
//!
//! Independent of graphical sessions, networking,
//! application buses and storage policy.

mod identity;

pub use identity::{InvalidPayloadId, PayloadId, PayloadMetadata};

use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadKind {
    Bytes,
    Text,
    FileReference,
    Artifact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContentDigest([u8; 32]);

impl ContentDigest {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Display for ContentDigest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentIntegrity {
    pub size: u64,
    pub sha256: ContentDigest,
}

/// Calculate integrity without loading the complete
/// payload into memory.
///
/// Content integrity is not ownership or access authority.
pub fn inspect_stream(source: impl Read) -> io::Result<ContentIntegrity> {
    transfer_stream(source, io::sink())
}

/// Transfer bytes and calculate their integrity in one pass.
///
/// Memory use is independent of payload size.
///
/// On failure, the destination may contain a partial payload.
/// Atomic publication is the caller's responsibility.
///
/// Success does not imply durable storage. The caller owns
/// destination flushing, synchronization and publication.
pub fn transfer_stream(
    mut source: impl Read,
    mut destination: impl Write,
) -> io::Result<ContentIntegrity> {
    let mut hasher = Sha256::new();
    let mut size = 0_u64;
    let mut buffer = [0_u8; 65536];

    loop {
        let count = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }
            Err(error) => return Err(error),
        };

        let next_size = size
            .checked_add(count as u64)
            .ok_or_else(|| io::Error::other("Payload size overflow"))?;

        destination.write_all(&buffer[..count])?;

        hasher.update(&buffer[..count]);

        size = next_size;
    }

    Ok(ContentIntegrity {
        size,
        sha256: ContentDigest(hasher.finalize().into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn empty_payload() {
        let result = inspect_stream(&b""[..]).unwrap();

        assert_eq!(result.size, 0);
        assert_eq!(
            result.sha256.to_string(),
            "e3b0c44298fc1c149afbf4c8996fb924\
             27ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn standard_sha256_vector() {
        let result = inspect_stream(&b"abc"[..]).unwrap();

        assert_eq!(result.size, 3);
        assert_eq!(
            result.sha256.to_string(),
            "ba7816bf8f01cfea414140de5dae2223\
             b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn binary_payload() {
        let data: Vec<u8> = (0_u8..=255).collect();

        let result = inspect_stream(&data[..]).unwrap();

        assert_eq!(result.size, 256);
        assert_eq!(
            result.sha256.to_string(),
            "40aff2e9d2d8922e47afd4648e696749\
             7158785fbd1da870e7110266bf944880"
        );
    }

    #[test]
    fn streaming_payload() {
        let data = vec![0xA5; 1024 * 1024 + 17];

        let expected = Sha256::digest(&data);

        let result = inspect_stream(Cursor::new(&data)).unwrap();

        assert_eq!(result.size, data.len() as u64);
        assert_eq!(&result.sha256.as_bytes()[..], &expected[..]);
    }

    #[test]
    fn payload_kinds_are_distinct() {
        assert_ne!(PayloadKind::FileReference, PayloadKind::Artifact);

        assert_ne!(PayloadKind::Text, PayloadKind::Bytes);
    }

    #[test]
    fn read_failure_is_propagated() {
        struct BrokenReader;

        impl Read for BrokenReader {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::other("Injected read failure"))
            }
        }

        assert!(inspect_stream(BrokenReader).is_err());
    }

    #[test]
    fn interrupted_read_is_retried() {
        struct InterruptedReader(bool);

        impl Read for InterruptedReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                if !self.0 {
                    self.0 = true;

                    return Err(io::Error::from(io::ErrorKind::Interrupted));
                }

                let mut source = &b"abc"[..];
                let count = source.read(buffer)?;

                // Finish after one successful read.
                self.0 = false;

                Ok(count)
            }
        }

        let source = InterruptedReader(false).take(3);

        assert_eq!(
            inspect_stream(source).unwrap(),
            inspect_stream(&b"abc"[..]).unwrap()
        );
    }
}

mod media_type;

pub use media_type::{MAX_MEDIA_TYPE_LENGTH, MediaType};
