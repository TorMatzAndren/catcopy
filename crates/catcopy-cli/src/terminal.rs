//! Legacy explicit stdout transport.
//!
//! Preserves original file framing and raw stdin bytes.
//! This module does not select or access a clipboard.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

const HEADER_START: &[u8] = b"===== TRANSPORT HEADER (NOT PART OF FILE) =====\nPATH: ";

const HEADER_END: &[u8] = b"\nNOTE: Do NOT include this header in any saved documents.\n\
===============================================\n";

pub fn run_stdout(files: &[OsString]) -> io::Result<()> {
    let mut output = io::stdout().lock();

    if files.is_empty() {
        io::copy(&mut io::stdin().lock(), &mut output)?;

        return output.flush();
    }

    // Validate and open all operands before emitting
    // file framing or payload data.
    let mut sources = Vec::with_capacity(files.len());

    for operand in files {
        let path = Path::new(operand);

        if !path.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a regular file",
            ));
        }

        let source = File::open(path)?;

        if !source.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a regular file",
            ));
        }

        sources.push((operand, source));
    }

    for (operand, mut source) in sources {
        output.write_all(HEADER_START)?;

        output.write_all(operand.as_os_str().as_bytes())?;

        output.write_all(HEADER_END)?;

        io::copy(&mut source, &mut output)?;

        output.write_all(b"\n")?;
    }

    output.flush()?;

    let mut status = io::stderr().lock();

    status.write_all(b"Captured file(s):")?;

    for operand in files {
        status.write_all(b" ")?;
        status.write_all(operand.as_os_str().as_bytes())?;
    }

    status.write_all(b"\n")?;

    status.flush()
}
