//! Publication identity, independent of content and transport.

use crate::{ContentIntegrity, PayloadKind};
use std::fmt;
use std::str::FromStr;

/// Identifies a publication, not its contents or access authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PayloadId([u8; 16]);

impl PayloadId {
    /// Generate an identifier using operating-system randomness.
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut bytes = [0_u8; 16];

        getrandom::fill(&mut bytes)?;

        Ok(Self(bytes))
    }

    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Display for PayloadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in self.0 {
            write!(formatter, "{byte:02x}")?;
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidPayloadId;

impl fmt::Display for InvalidPayloadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Invalid payload identifier")
    }
}

impl std::error::Error for InvalidPayloadId {}

impl FromStr for PayloadId {
    type Err = InvalidPayloadId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let input = value.as_bytes();

        if input.len() != 32 {
            return Err(InvalidPayloadId);
        }

        fn nibble(byte: u8) -> Result<u8, InvalidPayloadId> {
            match byte {
                b'0'..=b'9' => Ok(byte - b'0'),
                b'a'..=b'f' => Ok(byte - b'a' + 10),
                _ => Err(InvalidPayloadId),
            }
        }

        let mut bytes = [0_u8; 16];

        for (index, pair) in input.as_chunks::<2>().0.iter().enumerate() {
            bytes[index] = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }

        Ok(Self(bytes))
    }
}

/// Transport-independent metadata.
///
/// This structure is not a wire format.
/// Neither identity nor metadata grants access permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayloadMetadata {
    pub id: PayloadId,
    pub kind: PayloadKind,
    pub integrity: ContentIntegrity,
}
