//! Optional authenticated SSH clipboard transport.
//!
//! OpenSSH owns authentication and channel integrity.
//! Native storage owns complete payload publication.

use catcopy_core::PayloadKind;
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::command_capture::{CommandOutcome, exit_code, supervise, wait_child};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn open_store() -> io::Result<StoreDirectory> {
    match std::env::var_os("CATCOPY_STORE") {
        Some(directory) => StoreDirectory::open(PathBuf::from(directory)),

        None => StoreDirectory::open_default(),
    }
}

/// Validate destinations before consuming input or
/// executing a source command.
///
/// Host arguments are never interpolated into a
/// remote shell command.
pub(crate) fn validate_host(host: &OsStr) -> io::Result<&str> {
    let host = host
        .to_str()
        .ok_or_else(|| invalid("SSH destination must be UTF-8"))?;

    if !host
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        || !host.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b'@' | b':')
        })
    {
        return Err(invalid("Invalid SSH destination"));
    }

    Ok(host)
}

/// Explicit local host names do not require SSH.
///
/// A user-qualified destination remains an SSH
/// destination even when its host is local.
pub(crate) fn is_local_target(host: &OsStr) -> bool {
    if matches!(host.to_str(), Some("localhost" | "127.0.0.1")) {
        return true;
    }

    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .is_some_and(|name| host == OsStr::new(name.trim_end()))
}

/// Transfer an already prepared, complete payload.
///
/// The remote command contains only a fixed operation
/// and a decimal byte count.
pub(crate) fn send_prepared(
    host: &OsStr,
    mut payload: File,
    history: HistoryPolicy,
) -> io::Result<()> {
    let host = validate_host(host)?;

    let size = payload.metadata()?.len();

    payload.seek(SeekFrom::Start(0))?;

    let operation = match history {
        HistoryPolicy::Configured => "--receive-clipboard",
        HistoryPolicy::Exclude => "--receive-private-clipboard",
    };

    let remote_command = format!("catcopy-native {operation} {size}");

    let mut command = Command::new("ssh");

    command
        .args([
            "-o",
            "BatchMode=yes",
            "-T",
            "--",
            host,
            remote_command.as_str(),
        ])
        .stdin(Stdio::from(payload))
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let outcome = supervise(command, |child, cancellation, pidfd, reaped| {
        let status = wait_child(child, cancellation, pidfd, reaped)?;

        Ok(exit_code(status))
    })?;

    match outcome {
        CommandOutcome::Completed(0) => Ok(()),

        CommandOutcome::Completed(status) => Err(io::Error::other(format!(
            "SSH clipboard delivery failed (status {status}); remote publication state may be uncertain"
        ))),

        CommandOutcome::LaunchFailed { code, error } => Err(io::Error::other(format!(
            "Unable to launch SSH (status {code}): {error}"
        ))),
    }
}

pub fn send_stdin(host: &OsStr, history: HistoryPolicy) -> io::Result<()> {
    validate_host(host)?;

    let store = open_store()?;

    let mut payload = crate::batch_cli::prepare_report(&store)?;

    io::copy(&mut io::stdin().lock(), &mut payload)?;

    send_prepared(host, payload, history)
}

pub fn receive(size: &OsStr, history: HistoryPolicy) -> io::Result<()> {
    let size = size
        .to_str()
        .ok_or_else(|| invalid("Invalid declared payload length"))?;

    if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid("Invalid declared payload length"));
    }

    let size = size
        .parse::<u64>()
        .map_err(|_| invalid("Invalid declared payload length"))?;

    let store = open_store()?;

    let mut prepared = crate::batch_cli::prepare_report(&store)?;

    let mut input = io::stdin().lock();

    let received = io::copy(&mut (&mut input).take(size), &mut prepared)?;

    if received != size {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Incomplete remote clipboard payload",
        ));
    }

    // Reject excess input as well as truncation.
    let mut extra = [0_u8; 1];

    if input.read(&mut extra)? != 0 {
        return Err(invalid("Remote clipboard payload exceeds declared length"));
    }

    prepared.seek(SeekFrom::Start(0))?;

    store.copy_selection_with_history("clipboard", &mut prepared, PayloadKind::Bytes, history)?;

    Ok(())
}
