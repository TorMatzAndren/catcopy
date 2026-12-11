//! Native combined-output command reports.
//!
//! Process ownership, terminal restoration and
//! cancellation reuse the accepted command supervisor.

use crate::batch_cli::prepare_report;
use crate::command_capture::{CommandOutcome, exit_code, supervise, wait_child};

use catcopy_store::{BatchStore, StoreDirectory};

use std::ffi::OsString;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Stdio};

/// Provisional lossless shell-style argument quoting.
///
/// Exact Bash printf %q compatibility is separately
/// qualified. Arguments are never evaluated as shell
/// source by the execution engine.
fn write_argument(destination: &mut impl Write, argument: &OsString) -> io::Result<()> {
    destination.write_all(b"'")?;

    for byte in argument.as_os_str().as_bytes() {
        if *byte == b'\'' {
            destination.write_all(b"'\\''")?;
        } else {
            destination.write_all(&[*byte])?;
        }
    }

    destination.write_all(b"' ")
}

pub fn run(
    store: &StoreDirectory,
    batches: &BatchStore,
    name: &str,
    arguments: &[OsString],
    raw: bool,
) -> io::Result<()> {
    let (program, command_arguments) = arguments
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing batch command"))?;

    let mut output = prepare_report(store)?;

    // Both child streams share the same kernel pipe.
    // No ordering reconstruction or reader thread.
    let (mut reader, writer) = io::pipe()?;

    let mut command = Command::new(program);

    command
        .args(command_arguments)
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("COLUMNS", "100000")
        .stdin(Stdio::inherit())
        .stdout(Stdio::from(writer.try_clone()?))
        .stderr(Stdio::from(writer));

    let outcome = supervise(command, |child, cancellation, pidfd, reaped| {
        let mut buffer = [0_u8; 65536];

        loop {
            if let Some(cancellation) = cancellation {
                cancellation.wait_readable(reader.as_raw_fd())?;
            }

            let count = match reader.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }
                result => result?,
            };

            if count == 0 {
                break;
            }

            output.write_all(&buffer[..count])?;
        }

        let status = wait_child(child, cancellation, pidfd, reaped)?;

        Ok(exit_code(status))
    })?;

    let status = match outcome {
        CommandOutcome::Completed(code) => code,

        CommandOutcome::LaunchFailed { code, error } => {
            writeln!(output, "catcopy-native: command launch failed: {error}")?;

            code
        }
    };

    if !raw {
        let mut normalized = prepare_report(store)?;

        crate::terminal_normalize::normalize(&mut output, &mut normalized)?;

        output = normalized;
    }

    // No batch lock was acquired during execution.
    // Failed commands also produce complete records.

    // Only the small command metadata is buffered.
    // Captured output remains in anonymous storage.
    let mut report = Vec::new();

    report.write_all(b"===== COMMAND =====\n")?;

    for argument in arguments {
        write_argument(&mut report, argument)?;
    }

    write!(
        report,
        "\n===== EXIT STATUS =====\n{status}\n===== OUTPUT =====\n"
    )?;

    output.seek(SeekFrom::Start(0))?;

    let prepared = io::Cursor::new(report).chain(output).chain(&b"\n"[..]);

    batches.append(name, prepared)?;

    if status != 0 {
        std::process::exit(status);
    }

    Ok(())
}
