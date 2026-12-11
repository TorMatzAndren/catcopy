//! Native non-interactive command output capture.
//!
//! A command's output is published only after successful
//! process completion. Failed output is never committed
//! to the selection namespace.

use crate::process_lifecycle::ProcessOwnership;
use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::StoreDirectory;

use std::ffi::OsString;
use std::io::{self, Read};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};

fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(1))
}

/// Stream stdout and validate the command's exit status
/// before returning successful EOF to the storage engine.
struct CommandOutput<'a> {
    child: &'a mut Child,
    stdout: ChildStdout,
    first_byte: Option<u8>,
    status: Option<ExitStatus>,
}

impl Read for CommandOutput<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }

        if let Some(byte) = self.first_byte.take() {
            buffer[0] = byte;
            return Ok(1);
        }

        if let Some(status) = self.status {
            return if status.success() {
                Ok(0)
            } else {
                Err(io::Error::other("Captured command failed"))
            };
        }

        let count = self.stdout.read(buffer)?;

        if count != 0 {
            return Ok(count);
        }

        let status = self.child.wait()?;

        self.status = Some(status);

        if status.success() {
            Ok(0)
        } else {
            Err(io::Error::other("Captured command failed"))
        }
    }
}

/// Execute a command without invoking an implicit shell.
///
/// Stdin and stderr remain inherited. Stdout is streamed
/// through the native selection publication engine.
pub fn run(
    store: &StoreDirectory,
    selection: &str,
    arguments: &[OsString],
    media_type: Option<&MediaType>,
) -> io::Result<()> {
    let (program, arguments) = arguments
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing command to capture"))?;

    let mut command = Command::new(program);

    command
        .args(arguments)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());

    let ownership = ProcessOwnership::configure(&mut command);

    let mut child = match command.spawn() {
        Ok(child) => child,

        Err(error) => {
            let code = match error.kind() {
                io::ErrorKind::NotFound => 127,
                io::ErrorKind::PermissionDenied => 126,
                _ => return Err(error),
            };

            eprintln!("catcopy-native: command launch failed: {error}");

            std::process::exit(code);
        }
    };

    let result = capture(store, selection, &mut child, media_type);

    match result {
        Ok(0) => Ok(()),

        Ok(code) => {
            std::process::exit(code);
        }

        Err(error) => {
            // Storage or transfer failure. Close the
            // output reader before terminating the child.
            if let Err(cleanup_error) = ownership.abort(&mut child) {
                return Err(io::Error::other(format!(
                    "{error}; process cleanup failed: {cleanup_error}"
                )));
            }

            Err(error)
        }
    }
}

fn capture(
    store: &StoreDirectory,
    selection: &str,
    child: &mut Child,
    media_type: Option<&MediaType>,
) -> io::Result<i32> {
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Command stdout is unavailable"))?;

    // Distinguish an empty successful command from
    // a deliberate empty clipboard publication.
    let mut first = [0_u8; 1];

    let count = loop {
        match stdout.read(&mut first) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }

            result => break result?,
        }
    };

    if count == 0 {
        return Ok(exit_code(child.wait()?));
    }

    let mut output = CommandOutput {
        child,
        stdout,
        first_byte: Some(first[0]),
        status: None,
    };

    let publication = match media_type {
        Some(media_type) => {
            let kind = if media_type.essence() == "text/uri-list" {
                PayloadKind::FileReference
            } else if media_type.essence().starts_with("text/") {
                PayloadKind::Text
            } else {
                PayloadKind::Bytes
            };

            store.copy_typed_selection(selection, &mut output, kind, media_type)
        }

        None => store.copy_selection(selection, &mut output, PayloadKind::Bytes),
    };

    if let Some(status) = output.status
        && !status.success()
    {
        return Ok(exit_code(status));
    }

    publication?;

    Ok(0)
}
