//! Validated media-type declarations.
//!
//! Media types describe representations, not ownership,
//! authorization or independently verified content.

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::str::FromStr;

/// Bounds metadata, not payload size.
pub const MAX_MEDIA_TYPE_LENGTH: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MediaType(String);

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Invalid media-type declaration",
    )
}

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn token(input: &str) -> (&str, &str) {
    let length = input.bytes().take_while(|byte| token_byte(*byte)).count();

    input.split_at(length)
}

fn whitespace(input: &str) -> &str {
    input.trim_start_matches([' ', '\t'])
}

fn parameter_value(input: &str) -> io::Result<&str> {
    if !input.starts_with('"') {
        let (value, remainder) = token(input);

        if value.is_empty() {
            return Err(invalid());
        }

        return Ok(remainder);
    }

    let mut escaped = false;

    for (index, byte) in input.bytes().enumerate().skip(1) {
        if escaped {
            if byte != b'\t' && !(0x20..=0x7e).contains(&byte) {
                return Err(invalid());
            }

            escaped = false;
            continue;
        }

        match byte {
            b'\\' => escaped = true,

            b'"' => return Ok(&input[index + 1..]),

            b'\t' | 0x20..=0x7e => {}

            _ => return Err(invalid()),
        }
    }

    Err(invalid())
}

impl MediaType {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The type/subtype portion without parameters.
    pub fn essence(&self) -> &str {
        self.0
            .split(';')
            .next()
            .unwrap_or_default()
            .trim_end_matches([' ', '\t'])
    }
}

impl fmt::Display for MediaType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for MediaType {
    type Err = io::Error;

    fn from_str(input: &str) -> io::Result<Self> {
        if input.len() > MAX_MEDIA_TYPE_LENGTH || !input.is_ascii() {
            return Err(invalid());
        }

        let input = input.trim_matches([' ', '\t']);

        let (major, remainder) = token(input);

        let remainder = remainder.strip_prefix('/').ok_or_else(invalid)?;

        let (minor, mut remainder) = token(remainder);

        if major.is_empty() || minor.is_empty() || major.contains('*') || minor.contains('*') {
            return Err(invalid());
        }

        let essence_length = major.len() + 1 + minor.len();

        let mut parameters = HashSet::new();

        loop {
            remainder = whitespace(remainder);

            if remainder.is_empty() {
                break;
            }

            remainder = remainder.strip_prefix(';').ok_or_else(invalid)?;

            let (name, rest) = token(whitespace(remainder));

            if name.is_empty() || !parameters.insert(name.to_ascii_lowercase()) {
                return Err(invalid());
            }

            let value = whitespace(rest).strip_prefix('=').ok_or_else(invalid)?;

            remainder = parameter_value(whitespace(value))?;
        }

        // Media type and subtype are case-insensitive.
        // Parameter values may be case-sensitive.
        let normalized = format!(
            "{}{}",
            input[..essence_length].to_ascii_lowercase(),
            &input[essence_length..],
        );

        Ok(Self(normalized))
    }
}
