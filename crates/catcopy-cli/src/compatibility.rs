//! User-facing CatCopy compatibility policy.
//!
//! The compatibility interface translates established
//! user operations into native data-exchange operations.
//!
//! Internal transport remains explicitly addressed and
//! independent of the user clipboard.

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

  c --clipboard
  c --stdout
  c --quiet
  c --verbose

  c --copy
  c --paste
  c --inspect
  c --types
  c --watch
  c --clear

  c --version
  c --help

Default stdin capture publishes to the native clipboard.
No graphical session or external clipboard utility is required.

Successful stdin capture is silent unless --verbose is selected.

This development interface currently qualifies stdin capture.
Remaining legacy sources and destinations are not yet enabled.
";

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    // Explicit native clipboard operations remain
    // accessible through either executable name.
    if arguments.first().is_some_and(crate::clipboard::recognizes) {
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

    for argument in arguments {
        match argument.to_str() {
            Some("--stdout" | "--clipboard") => {
                if destination.is_some() {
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

            _ => {
                return Err(invalid("Compatibility operation not yet implemented"));
            }
        }
    }

    if io::stdin().is_terminal() {
        io::stderr().lock().write_all(HELP.as_bytes())?;

        return Err(invalid("No capture source specified"));
    }

    let destination = destination.unwrap_or(Destination::Clipboard);

    match destination {
        Destination::Clipboard => {
            crate::clipboard::run(&[OsString::from("--copy")])?;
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
