//! Deterministic shell-compatible report presentation.
//!
//! Command arguments are never evaluated as shell
//! source. Quoting is exclusively a presentation
//! operation.
//
//! The reference presentation locale is C.

use std::ffi::OsStr;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;

fn requires_ansi_quote(byte: u8) -> bool {
    !(0x20..=0x7e).contains(&byte)
}

fn shell_special(byte: u8) -> bool {
    matches!(
        byte,
        0x20 | 0x21
            | 0x22
            | 0x24
            | 0x26
            | 0x27
            | 0x28
            | 0x29
            | 0x2a
            | 0x2c
            | 0x3b
            | 0x3c
            | 0x3e
            | 0x3f
            | 0x5b
            | 0x5c
            | 0x5d
            | 0x5e
            | 0x60
            | 0x7b
            | 0x7c
            | 0x7d
    )
}

fn write_ansi_quoted(destination: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    destination.write_all(b"$'")?;

    for &byte in bytes {
        match byte {
            0x07 => destination.write_all(b"\\a")?,
            0x08 => destination.write_all(b"\\b")?,
            0x09 => destination.write_all(b"\\t")?,
            0x0a => destination.write_all(b"\\n")?,
            0x0b => destination.write_all(b"\\v")?,
            0x0c => destination.write_all(b"\\f")?,
            0x0d => destination.write_all(b"\\r")?,
            0x1b => destination.write_all(b"\\E")?,
            b'\\' => destination.write_all(b"\\\\")?,
            b'\'' => destination.write_all(b"\\'")?,

            0x20..=0x7e => {
                destination.write_all(&[byte])?;
            }

            _ => {
                write!(destination, "\\{byte:03o}",)?;
            }
        }
    }

    destination.write_all(b"'")
}

pub fn write_argument(destination: &mut impl Write, argument: &OsStr) -> io::Result<()> {
    let bytes = argument.as_bytes();

    if bytes.is_empty() {
        return destination.write_all(b"'' ");
    }

    if bytes.iter().copied().any(requires_ansi_quote) {
        write_ansi_quoted(destination, bytes)?;
    } else {
        for (index, &byte) in bytes.iter().enumerate() {
            if shell_special(byte) || (index == 0 && matches!(byte, 0x23 | 0x7e)) {
                destination.write_all(b"\\")?;
            }

            destination.write_all(&[byte])?;
        }
    }

    destination.write_all(b" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(bytes: &[u8]) -> Vec<u8> {
        let mut output = Vec::new();

        write_argument(&mut output, OsStr::from_bytes(bytes)).unwrap();

        output
    }

    #[test]
    fn ordinary_arguments_remain_readable() {
        assert_eq!(quote(b"ls"), b"ls ");
        assert_eq!(quote(b"-lah"), b"-lah ");
        assert_eq!(quote(b"/home/user"), b"/home/user ");
    }

    #[test]
    fn empty_argument_is_explicit() {
        assert_eq!(quote(b""), b"'' ");
    }

    #[test]
    fn whitespace_is_represented() {
        assert_eq!(quote(b"two words"), b"two\\ words ");

        assert_eq!(quote(b"a\nb"), b"$'a\\nb' ");
    }

    #[test]
    fn shell_metacharacters_are_escaped() {
        assert_eq!(quote(b"$(command)"), b"\\$\\(command\\) ");

        assert_eq!(quote(b"#comment"), b"\\#comment ");
    }

    #[test]
    fn control_bytes_are_visible() {
        assert_eq!(quote(b"\x07\x08\t\n\r\x1b"), b"$'\\a\\b\\t\\n\\r\\E' ");
    }

    #[test]
    fn arbitrary_non_utf8_bytes_are_preserved() {
        assert_eq!(quote(b"\xff\x80"), b"$'\\377\\200' ");
    }
}
