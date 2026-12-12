//! User-facing CatCopy compatibility policy.
//!
//! The compatibility interface translates established
//! user operations into native data-exchange operations.
//!
//! Internal transport remains explicitly addressed and
//! independent of the user clipboard.

use crate::file_capture::FileMode;
use catcopy_store::HistoryPolicy;

use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal, Write};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Clipboard,
    Stdout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusMode {
    Auto,
    Quiet,
    Verbose,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn recognizes(executable: &OsStr) -> bool {
    matches!(
        Path::new(executable).file_name().and_then(OsStr::to_str),
        Some("c" | "catcopy")
    )
}

const HELP: &str = "\
CatCopy 1.0 — native compatibility interface

Usage:
  command | c
  command | tee >(c)
  command 2>&1 | tee >(c)

  c FILE [FILE ...]
  c --file FILE [FILE ...]
  c --text FILE [FILE ...]
  c --stdout FILE [FILE ...]

  c --clipboard
  c --stdout
  c --quiet
  c --verbose
  c --private
  c --private FILE [FILE ...]
  c --private -- COMMAND [ARG ...]
  c --private --to HOST

  c --copy
  c --paste
  c --inspect
  c --types
  c --watch
  c --watch-owned
  c --pending
  c --pending-inspect ID
  c --pending-paste ID
  c --acknowledge ID
  c --clear

  c --batch NAME --clear
  c --batch NAME -- COMMAND [ARG ...]
  c --batch NAME --raw -- COMMAND [ARG ...]
  c --batch NAME --show
  c --batch NAME --path
  c --batch NAME --append

  c -- COMMAND [ARG ...]
  c --stdout -- COMMAND [ARG ...]

  c --backend native
  c --backend auto
  c --backends

  c --to HOST
  c --to HOST FILE [FILE ...]
  c --to HOST -- COMMAND [ARG ...]
  c --to HOST --batch NAME -- COMMAND [ARG ...]
  c --to HOST --batch NAME --show

  c --version
  c --help

Default stdin capture publishes to the native clipboard.
No graphical session or external clipboard utility is required.

Successful stdin capture is silent unless --verbose is selected.

Files are classified natively as text or file references.
Mixed selections use file references.
Explicit --file and --text override classification.

The native backend is independent of graphical sessions.
Optional X11 and Wayland session adapters synchronize native selections.
Legacy external clipboard utilities are not native backends.

Private capture excludes the publication from native history.
Graphical privacy indications are advisory, not access controls.

Compatibility command capture preserves nonempty diagnostic output
from failed commands and preserves the command exit status.
Successful empty output is a valid compatibility publication.

Explicit native --copy -- COMMAND uses transactional capture:
failed commands and empty output leave the selection unchanged.

Batch privacy applies to clipboard export, not batch accumulation.
Remote stdin and framed file capture use optional SSH.
Remote command capture executes locally.
Remote batch destinations deliver committed local reports.
Remote destinations require a compatible native CatCopy receiver.
";

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    let (forwarded, report) = crate::backend::resolve(arguments)?;

    if report {
        return crate::backend::report();
    }

    let arguments = forwarded.as_slice();

    // Batch recognition precedes ordinary source parsing.
    if crate::batch_cli::recognizes(arguments) {
        return run_batch(arguments);
    }

    // Explicit native clipboard operations remain
    // accessible through either executable name.
    let native_first = arguments.iter().find(|argument| *argument != "--private");

    if native_first.is_some_and(crate::clipboard::recognizes) {
        return crate::clipboard::run(arguments);
    }

    match arguments {
        [option] if option == "--help" || option == "-h" || option == "help" => {
            io::stdout().lock().write_all(HELP.as_bytes())?;

            return Ok(());
        }

        [option] if option == "--version" => {
            writeln!(io::stdout().lock(), "catcopy {}", env!("CARGO_PKG_VERSION"))?;

            return Ok(());
        }

        _ => {}
    }

    let mut destination = None;
    let mut status = StatusMode::Auto;
    let mut file_mode = FileMode::Auto;
    let mut files = Vec::new();
    let mut command = None;
    let mut remote_host: Option<&OsString> = None;
    let mut skip_operand = false;
    let mut private = false;

    for (index, argument) in arguments.iter().enumerate() {
        if skip_operand {
            skip_operand = false;
            continue;
        }

        match argument.to_str() {
            Some("--") => {
                if !files.is_empty() || file_mode != FileMode::Auto {
                    return Err(invalid(
                        "Command capture cannot be combined with file sources",
                    ));
                }

                let remaining = &arguments[index + 1..];

                if remaining.is_empty() {
                    return Err(invalid("Missing command to capture"));
                }

                command = Some(remaining);

                break;
            }

            Some("--private") => {
                if private {
                    return Err(invalid("Duplicate privacy option"));
                }

                private = true;
            }

            Some("--to") => {
                if remote_host.is_some() || destination.is_some() {
                    return Err(invalid("Conflicting capture destinations"));
                }

                let host = arguments
                    .get(index + 1)
                    .ok_or_else(|| invalid("Missing SSH destination"))?;

                crate::remote::validate_host(host.as_os_str())?;

                remote_host = Some(host);
                skip_operand = true;
            }

            Some("--stdout" | "--clipboard") => {
                if destination.is_some() || remote_host.is_some() {
                    return Err(invalid("Duplicate capture destination"));
                }

                destination = Some(if argument == "--stdout" {
                    Destination::Stdout
                } else {
                    Destination::Clipboard
                });
            }

            Some("--quiet" | "--verbose") => {
                if status != StatusMode::Auto {
                    return Err(invalid("Duplicate status option"));
                }

                status = if argument == "--quiet" {
                    StatusMode::Quiet
                } else {
                    StatusMode::Verbose
                };
            }

            Some("--file" | "--text") => {
                if file_mode != FileMode::Auto {
                    return Err(invalid("Duplicate file source mode"));
                }

                file_mode = if argument == "--file" {
                    FileMode::Reference
                } else {
                    FileMode::Text
                };
            }

            _ if argument.as_encoded_bytes().starts_with(b"-") => {
                return Err(invalid("Compatibility operation not yet implemented"));
            }

            _ => files.push(argument.clone()),
        }
    }

    let remote_host = remote_host
        .map(OsString::as_os_str)
        .filter(|host| !crate::remote::is_local_target(host));

    if private && destination == Some(Destination::Stdout) {
        return Err(invalid("Private capture requires a clipboard destination"));
    }

    let history = if private {
        HistoryPolicy::Exclude
    } else {
        HistoryPolicy::Configured
    };

    if let Some(command) = command {
        return crate::compatibility_command::run(
            command,
            destination == Some(Destination::Stdout),
            status == StatusMode::Quiet,
            remote_host,
            history,
        );
    }

    if !files.is_empty() {
        return crate::file_capture::run(
            &files,
            file_mode,
            destination == Some(Destination::Stdout),
            status == StatusMode::Quiet,
            remote_host,
            history,
        );
    }

    if file_mode != FileMode::Auto {
        return Err(invalid("Missing file operands"));
    }

    if io::stdin().is_terminal() {
        io::stderr().lock().write_all(HELP.as_bytes())?;

        return Err(invalid("No capture source specified"));
    }

    if let Some(host) = remote_host {
        crate::remote::send_stdin(host, history)?;

        if status == StatusMode::Verbose {
            let mut output = io::stderr().lock();

            writeln!(
                output,
                "Copied to remote clipboard: {}",
                host.to_string_lossy(),
            )?;

            writeln!(output, "Captured stdin")?;

            output.flush()?;
        }

        return Ok(());
    }

    let destination = destination.unwrap_or(Destination::Clipboard);

    match destination {
        Destination::Clipboard => {
            let mut options = vec![OsString::from("--copy")];

            if private {
                options.push(OsString::from("--private"));
            }

            crate::clipboard::run(&options)?;
        }

        Destination::Stdout => {
            crate::terminal::run_stdout(&[])?;
        }
    }

    if status == StatusMode::Verbose {
        let mut output = io::stderr().lock();

        if destination == Destination::Clipboard {
            writeln!(output, "Copied to clipboard")?;
        }

        writeln!(output, "Captured stdin")?;

        output.flush()?;
    }

    Ok(())
}

/// Remove compatibility-only status options without
/// interpreting command arguments or option values.
fn run_batch(arguments: &[OsString]) -> io::Result<()> {
    let mut forwarded = Vec::new();

    let mut status = StatusMode::Auto;

    let mut index = 0;

    while index < arguments.len() {
        let argument = &arguments[index];

        match argument.to_str() {
            Some("--") => {
                forwarded.extend_from_slice(&arguments[index..]);

                break;
            }

            Some("--batch" | "--store" | "--to") => {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| invalid("Missing batch option value"))?;

                forwarded.push(argument.clone());
                forwarded.push(value.clone());

                index += 2;

                continue;
            }

            Some("--quiet" | "--verbose") => {
                if status != StatusMode::Auto {
                    return Err(invalid("Duplicate status option"));
                }

                status = if argument == "--quiet" {
                    StatusMode::Quiet
                } else {
                    StatusMode::Verbose
                };
            }

            _ => forwarded.push(argument.clone()),
        }

        index += 1;
    }

    crate::batch_cli::run_compatibility(&forwarded, status == StatusMode::Quiet)
}
