//! Native non-interactive command output capture.
//!
//! A command's output is published only after successful
//! process completion. Failed output is never committed
//! to the selection namespace.

use crate::process_lifecycle::ProcessOwnership;
use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use crate::cancellation::Cancellation;
use crate::terminal_ownership::TerminalOwnership;
use rustix::process::{Pid, PidfdFlags, pidfd_open};
use std::ffi::OsString;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};

pub(crate) fn exit_code(status: ExitStatus) -> i32 {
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
    cancellation: Option<&'a Cancellation>,
    pidfd: Option<&'a OwnedFd>,
    reaped: &'a mut bool,
}

impl Read for CommandOutput<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }

        if let Some(cancellation) = self.cancellation {
            cancellation.check()?;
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

        if let Some(cancellation) = self.cancellation {
            cancellation.wait_readable(self.stdout.as_raw_fd())?;
        }

        let count = self.stdout.read(buffer)?;

        if count != 0 {
            return Ok(count);
        }

        let status = wait_child(self.child, self.cancellation, self.pidfd, self.reaped)?;

        self.status = Some(status);

        if status.success() {
            Ok(0)
        } else {
            Err(io::Error::other("Captured command failed"))
        }
    }
}

pub(crate) fn wait_child(
    child: &mut Child,
    cancellation: Option<&Cancellation>,
    pidfd: Option<&OwnedFd>,
    reaped: &mut bool,
) -> io::Result<ExitStatus> {
    if let (Some(cancellation), Some(pidfd)) = (cancellation, pidfd) {
        cancellation.wait_readable(pidfd.as_raw_fd())?;
    }

    let status = child.wait()?;
    *reaped = true;

    if let Some(cancellation) = cancellation {
        cancellation.check()?;
    }

    Ok(status)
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
    history: HistoryPolicy,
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

    let outcome = supervise(command, |child, cancellation, pidfd, reaped| {
        capture(
            store,
            CapturePublication {
                selection,
                media_type,
                history,
            },
            child,
            cancellation,
            pidfd,
            reaped,
        )
    })?;

    let code = match outcome {
        CommandOutcome::Completed(code) => code,

        CommandOutcome::LaunchFailed { code, error } => {
            eprintln!("catcopy-native: command launch failed: {error}");

            code
        }
    };

    if code != 0 {
        std::process::exit(code);
    }

    Ok(())
}

/// Distinguish completed commands from launch failures.
///
/// Infrastructure failures remain ordinary io::Error
/// values and must not be presented as command results.
pub(crate) enum CommandOutcome {
    Completed(i32),
    LaunchFailed { code: i32, error: io::Error },
}

/// Shared standalone command supervision.
///
/// Capture policies supply their output consumer.
/// Process ownership and cleanup remain centralized.
pub(crate) fn supervise(
    mut command: Command,
    consumer: impl FnOnce(
        &mut Child,
        Option<&Cancellation>,
        Option<&OwnedFd>,
        &mut bool,
    ) -> io::Result<i32>,
) -> io::Result<CommandOutcome> {
    let mut terminal = TerminalOwnership::discover()?;

    let ownership = ProcessOwnership::configure(&mut command);

    let cancellation = if ownership == ProcessOwnership::IndependentGroup {
        Some(Cancellation::install()?)
    } else {
        None
    };

    if let Some(cancellation) = &cancellation {
        cancellation.check()?;
    }

    let mut child = match command.spawn() {
        Ok(child) => child,

        Err(error) => {
            let code = match error.kind() {
                io::ErrorKind::NotFound => 127,
                io::ErrorKind::PermissionDenied => 126,
                _ => return Err(error),
            };

            return Ok(CommandOutcome::LaunchFailed { code, error });
        }
    };

    // Command may retain copies of configured stdio
    // descriptors. Release them before consuming output.
    drop(command);

    if let Some(terminal) = &mut terminal
        && let Err(error) = terminal.transfer(&child)
    {
        ownership.abort_unreaped(&mut child)?;

        return Err(error);
    }

    let mut reaped = false;

    let result = (|| {
        let pidfd = if cancellation.is_some() {
            let raw = i32::try_from(child.id()).map_err(io::Error::other)?;

            let pid =
                Pid::from_raw(raw).ok_or_else(|| io::Error::other("Invalid child identity"))?;

            Some(pidfd_open(pid, PidfdFlags::empty())?)
        } else {
            None
        };

        consumer(
            &mut child,
            cancellation.as_ref(),
            pidfd.as_ref(),
            &mut reaped,
        )
    })();

    let restoration = match &mut terminal {
        Some(terminal) => terminal.restore(),
        None => Ok(()),
    };

    if let Some(signal) = cancellation.as_ref().and_then(Cancellation::signal) {
        if !reaped {
            ownership.terminate_unreaped(&mut child)?;
        }

        std::process::exit(128 + signal);
    }

    if let Err(error) = restoration {
        if !reaped {
            ownership.abort_unreaped(&mut child)?;
        }

        return Err(error);
    }

    match result {
        Ok(code) => Ok(CommandOutcome::Completed(code)),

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

struct CapturePublication<'a> {
    selection: &'a str,
    media_type: Option<&'a MediaType>,
    history: HistoryPolicy,
}

fn capture(
    store: &StoreDirectory,
    publication: CapturePublication<'_>,
    child: &mut Child,
    cancellation: Option<&Cancellation>,
    pidfd: Option<&OwnedFd>,
    reaped: &mut bool,
) -> io::Result<i32> {
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Command stdout is unavailable"))?;

    // Distinguish an empty successful command from
    // a deliberate empty clipboard publication.
    let mut first = [0_u8; 1];

    let count = loop {
        if let Some(cancellation) = cancellation {
            cancellation.wait_readable(stdout.as_raw_fd())?;
        }

        match stdout.read(&mut first) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }

            result => break result?,
        }
    };

    if count == 0 {
        return Ok(exit_code(wait_child(child, cancellation, pidfd, reaped)?));
    }

    let mut output = CommandOutput {
        child,
        stdout,
        first_byte: Some(first[0]),
        status: None,
        cancellation,
        pidfd,
        reaped,
    };

    let publication_result = match publication.media_type {
        Some(media_type) => {
            let kind = if media_type.essence() == "text/uri-list" {
                PayloadKind::FileReference
            } else if media_type.essence().starts_with("text/") {
                PayloadKind::Text
            } else {
                PayloadKind::Bytes
            };

            store.copy_typed_selection_with_history(
                publication.selection,
                &mut output,
                kind,
                media_type,
                publication.history,
            )
        }

        None => store.copy_selection_with_history(
            publication.selection,
            &mut output,
            PayloadKind::Bytes,
            publication.history,
        ),
    };

    if let Some(status) = output.status
        && !status.success()
    {
        return Ok(exit_code(status));
    }

    publication_result?;

    Ok(0)
}
