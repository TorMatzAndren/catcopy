//! Structured native clipboard metadata.
//!
//! JSON output contains metadata only. The underlying
//! selection snapshot is retained throughout inspection.

use catcopy_store::StoreDirectory;

use std::io::{self, Write};

/// Encode a JSON string without introducing a serialization
/// dependency for this small, fixed-schema projection.
fn json_string(output: &mut impl Write, value: &str) -> io::Result<()> {
    output.write_all(b"\"")?;

    for character in value.chars() {
        match character {
            '"' => output.write_all(b"\\\"")?,
            '\\' => output.write_all(b"\\\\")?,
            '\n' => output.write_all(b"\\n")?,
            '\r' => output.write_all(b"\\r")?,
            '\t' => output.write_all(b"\\t")?,
            '\u{08}' => output.write_all(b"\\b")?,
            '\u{0c}' => output.write_all(b"\\f")?,

            value if value <= '\u{1f}' => {
                write!(output, "\\u{:04x}", u32::from(value),)?;
            }

            value => {
                let mut bytes = [0_u8; 4];

                output.write_all(value.encode_utf8(&mut bytes).as_bytes())?;
            }
        }
    }

    output.write_all(b"\"")
}

pub fn run(store: &StoreDirectory, selection: &str) -> io::Result<()> {
    let snapshot = store.open_selection_snapshot(selection)?;

    let metadata = snapshot.metadata();

    write_metadata(metadata, selection)
}

pub(crate) fn write_metadata(
    metadata: catcopy_store::SelectionMetadata,
    selection: &str,
) -> io::Result<()> {
    write_metadata_with_chronology(metadata, selection, None)
}

pub(crate) fn write_metadata_with_chronology(
    metadata: catcopy_store::SelectionMetadata,
    selection: &str,
    chronology: Option<catcopy_store::ObservationChronology>,
) -> io::Result<()> {
    let mut output = io::stdout().lock();

    output.write_all(b"{\"schema_version\":1,\"selection\":")?;

    json_string(&mut output, selection)?;

    output.write_all(b",\"id\":")?;

    json_string(&mut output, &metadata.id.to_string())?;

    if let Some(chronology) = chronology {
        write!(
            output,
            ",\"publication_sequence\":{},\"published_unix_seconds\":{},\"published_nanoseconds\":{}",
            chronology.sequence, chronology.unix_seconds, chronology.nanoseconds,
        )?;
    }

    output.write_all(b",\"verified\":false,\"representations\":[")?;

    for (index, representation) in metadata.representations.iter().enumerate() {
        if index != 0 {
            output.write_all(b",")?;
        }

        output.write_all(b"{\"mime_type\":")?;

        json_string(&mut output, &representation.media_type)?;

        write!(
            output,
            ",\"byte_count\":{},\"sha256\":",
            representation.integrity.size,
        )?;

        json_string(&mut output, &representation.integrity.sha256.to_string())?;

        write!(output, ",\"default\":{}}}", index == 0,)?;
    }

    output.write_all(b"]}\n")?;

    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_escaping() {
        let mut output = Vec::new();

        json_string(&mut output, "a\"b\\c\n\r\t\u{08}\u{0c}\u{01}Å").unwrap();

        assert_eq!(
            String::from_utf8(output).unwrap(),
            "\"a\\\"b\\\\c\\n\\r\\t\\b\\f\\u0001Å\"",
        );
    }

    #[test]
    fn empty_json_string() {
        let mut output = Vec::new();

        json_string(&mut output, "").unwrap();

        assert_eq!(output, b"\"\"");
    }
}
