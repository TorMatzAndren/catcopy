//! Legacy ordinary command capture policy.
//!
//! Reuses native command supervision without changing
//! the explicit native clipboard transaction policy.

use crate::command_capture::{CommandOutcome, exit_code, supervise, wait_child};

use catcopy_core::PayloadKind;
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub fn run(
    arguments: &[OsString],
    stdout: bool,
    quiet: bool,
    remote_host: Option<&OsStr>,
    history: HistoryPolicy,
) -> io::Result<()> {
    if history == HistoryPolicy::Exclude && (remote_host.is_some() || stdout) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Private capture requires a local clipboard destination",
        ));
    }

    if let Some(host) = remote_host {
        crate::remote::validate_host(host)?;

        if stdout {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Conflicting command destinations",
            ));
        }
    }

    let (program, operands) = arguments
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing command to capture"))?;

    let store = match std::env::var_os("CATCOPY_STORE") {
        Some(directory) => StoreDirectory::open(PathBuf::from(directory))?,

        None => StoreDirectory::open_default()?,
    };

    let mut prepared = crate::batch_cli::prepare_report(&store)?;

    let mut command = Command::new(program);

    command
        .args(operands)
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());

    let outcome = supervise(command, |child, cancellation, pidfd, reaped| {
        let mut output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("Missing command stdout pipe"))?;

        let mut buffer = [0_u8; 65536];

        loop {
            if let Some(cancellation) = cancellation {
                cancellation.wait_readable(output.as_raw_fd())?;
            }

            let count = match output.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }

                result => result?,
            };

            if count == 0 {
                break;
            }

            prepared.write_all(&buffer[..count])?;
        }

        let status = wait_child(child, cancellation, pidfd, reaped)?;

        Ok(exit_code(status))
    })?;

    let status = match outcome {
        CommandOutcome::Completed(status) => status,

        CommandOutcome::LaunchFailed { code, error } => {
            eprintln!("catcopy-native: command launch failed: {error}");

            std::process::exit(code);
        }
    };

    // Preserve legacy command semantics: successful
    // empty output is a valid publication, but failure
    // without output must not erase the old clipboard.
    if status != 0 && prepared.metadata()?.len() == 0 {
        eprintln!("Command failed without output (status {status}); destination unchanged");

        std::process::exit(status);
    }

    prepared.seek(SeekFrom::Start(0))?;

    if let Some(host) = remote_host {
        crate::remote::send_prepared(host, prepared)?;
    } else if stdout {
        let mut output = io::stdout().lock();

        io::copy(&mut prepared, &mut output)?;

        output.flush()?;
    } else {
        store.copy_selection_with_history(
            "clipboard",
            &mut prepared,
            PayloadKind::Bytes,
            history,
        )?;
    }

    if !quiet {
        let mut output = io::stderr().lock();

        if let Some(host) = remote_host {
            writeln!(
                output,
                "Copied to remote clipboard: {}",
                host.to_string_lossy(),
            )?;
        } else if !stdout {
            output.write_all(b"Copied to clipboard\n")?;
        }

        output.write_all(b"Captured command output:")?;

        for argument in arguments {
            output.write_all(b" ")?;

            output.write_all(argument.as_os_str().as_bytes())?;
        }

        output.write_all(b"\n")?;

        output.flush()?;
    }

    if status != 0 {
        std::process::exit(status);
    }

    Ok(())
}
