//! Native regular-file source preparation.
//!
//! Retain opened source descriptors across validation,
//! classification and subsequent payload preparation.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{Mode, OFlags, open};

const HEADER_START: &[u8] = b"===== TRANSPORT HEADER (NOT PART OF FILE) =====\nPATH: ";

const HEADER_END: &[u8] = b"\nNOTE: Do NOT include this header in any saved documents.\n\
===============================================\n";

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

struct Source {
    operand: OsString,
    absolute: PathBuf,
    file: File,
}

pub struct FileSources {
    sources: Vec<Source>,
}

impl FileSources {
    pub fn open(operands: &[OsString]) -> io::Result<Self> {
        if operands.is_empty() {
            return Err(invalid("Missing file operands"));
        }

        let mut sources = Vec::with_capacity(operands.len());

        for operand in operands {
            let path = Path::new(operand);

            // Nonblocking open prevents a substituted
            // FIFO from indefinitely blocking validation.
            // Symlinks to regular files remain supported.
            let descriptor = open(
                path,
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )?;

            let file = File::from(descriptor);

            if !file.metadata()?.is_file() {
                return Err(invalid("Expected a regular file"));
            }

            sources.push(Source {
                operand: operand.clone(),
                absolute: std::path::absolute(path)?,
                file,
            });
        }

        Ok(Self { sources })
    }

    /// All sources must satisfy native text detection.
    ///
    /// A mixed text/binary selection is a file-reference
    /// selection, preserving the original file operands.
    pub fn all_text(&mut self) -> io::Result<bool> {
        for source in &mut self.sources {
            let result = is_text(&mut source.file);

            source.file.seek(SeekFrom::Start(0))?;

            if !result? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// Write exact legacy transport framing.
    pub fn write_framed(&mut self, output: &mut impl Write) -> io::Result<()> {
        for source in &mut self.sources {
            source.file.seek(SeekFrom::Start(0))?;

            output.write_all(HEADER_START)?;

            output.write_all(source.operand.as_os_str().as_bytes())?;

            output.write_all(HEADER_END)?;

            io::copy(&mut source.file, output)?;

            output.write_all(b"\n")?;
        }

        Ok(())
    }

    /// Write standard file URI references with CRLF
    /// delimiters and byte-preserving percent encoding.
    ///
    /// References identify paths, not embedded contents.
    pub fn write_uri_list(&self, output: &mut impl Write) -> io::Result<()> {
        for source in &self.sources {
            write_file_uri(&source.absolute, output)?;

            output.write_all(b"\r\n")?;
        }

        Ok(())
    }
}

pub(crate) fn is_text(input: &mut impl Read) -> io::Result<bool> {
    // At most three unfinished UTF-8 bytes survive
    // between reads.
    let mut buffer = [0_u8; 65539];

    let mut pending = 0;

    loop {
        let count = match input.read(&mut buffer[pending..]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }

            result => result?,
        };

        if count == 0 {
            return Ok(pending == 0);
        }

        let length = pending + count;
        let bytes = &buffer[..length];

        if bytes.iter().any(|&byte| {
            (byte < 0x20 && !matches!(byte, b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)) || byte == 0x7f
        }) {
            return Ok(false);
        }

        match std::str::from_utf8(bytes) {
            Ok(_) => pending = 0,

            Err(error) => {
                if error.error_len().is_some() {
                    return Ok(false);
                }

                let valid = error.valid_up_to();

                pending = length - valid;

                buffer.copy_within(valid..length, 0);
            }
        }
    }
}

fn write_file_uri(path: &Path, output: &mut impl Write) -> io::Result<()> {
    if !path.is_absolute() {
        return Err(invalid("File URI requires an absolute path"));
    }

    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    output.write_all(b"file://")?;

    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            output.write_all(&[byte])?;
        } else {
            output.write_all(&[b'%', HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]])?;
        }
    }

    Ok(())
}

/// Explicit native file-source inspection and
/// representation output.
///
/// These operations do not mutate the user clipboard.
pub fn run(operation: &str, operands: &[OsString]) -> io::Result<()> {
    let mut sources = FileSources::open(operands)?;

    let mut output = io::stdout().lock();

    match operation {
        "--classify-files" => {
            if sources.all_text()? {
                output.write_all(b"text\n")?;
            } else {
                output.write_all(b"file-reference\n")?;
            }
        }

        "--file-uris" => {
            sources.write_uri_list(&mut output)?;
        }

        _ => return Err(invalid("Unknown file operation")),
    }

    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn empty_file_is_text() {
        assert!(is_text(&mut Cursor::new(b"")).unwrap());
    }

    #[test]
    fn ordinary_utf8_is_text() {
        assert!(is_text(&mut Cursor::new("Hello åäö\n".as_bytes(),)).unwrap());
    }

    #[test]
    fn nul_is_binary() {
        assert!(!is_text(&mut Cursor::new(b"a\0b")).unwrap());
    }

    #[test]
    fn invalid_utf8_is_binary() {
        assert!(!is_text(&mut Cursor::new(b"\xff")).unwrap());
    }

    #[test]
    fn truncated_utf8_is_binary() {
        assert!(!is_text(&mut Cursor::new(b"\xe2\x82")).unwrap());
    }

    #[test]
    fn binary_controls_are_detected() {
        for byte in [1, 7, 8, 27, 31, 127] {
            assert!(!is_text(&mut Cursor::new([byte])).unwrap());
        }
    }

    #[test]
    fn ordinary_text_whitespace_is_accepted() {
        assert!(is_text(&mut Cursor::new(b"line\r\n\ttext\x0b\x0c",)).unwrap());
    }

    #[test]
    fn utf8_crosses_read_boundaries() {
        struct ByteReader(Cursor<Vec<u8>>);

        impl Read for ByteReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.0.read(&mut buffer[..1])
            }
        }

        let bytes = "aå€😀z".as_bytes().to_vec();

        assert!(is_text(&mut ByteReader(Cursor::new(bytes),)).unwrap());
    }

    #[test]
    fn uri_encoding_preserves_path_bytes() {
        let path = Path::new(std::ffi::OsStr::from_bytes(b"/tmp/a b#%?\xff.txt"));

        let mut output = Vec::new();

        write_file_uri(path, &mut output).unwrap();

        assert_eq!(output, b"file:///tmp/a%20b%23%25%3F%FF.txt",);
    }

    #[test]
    fn relative_uri_is_refused() {
        assert!(write_file_uri(Path::new("relative"), &mut Vec::new(),).is_err());
    }
}
