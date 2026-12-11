//! Legacy explicit stdout transport.
//!
//! Preserves original file framing and raw stdin bytes.
//! This module does not select or access a clipboard.

use crate::file_source::FileSources;

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;

pub fn run_stdout(files: &[OsString]) -> io::Result<()> {
    let mut output = io::stdout().lock();

    if files.is_empty() {
        io::copy(&mut io::stdin().lock(), &mut output)?;

        return output.flush();
    }

    let mut sources = FileSources::open(files)?;

    sources.write_framed(&mut output)?;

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
