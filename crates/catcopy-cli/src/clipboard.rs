//! Graphical-session-independent clipboard interface.

use catcopy_core::PayloadKind;
use catcopy_store::StoreDirectory;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
enum Operation {
    Copy,
    Paste,
    Clear,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn recognizes(argument: &OsString) -> bool {
    matches!(
        argument.to_str(),
        Some("--copy" | "--paste" | "--clear" | "--selection" | "--store")
    )
}

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    let mut operation = None;
    let mut selection = None;
    let mut directory = None;

    let mut arguments = arguments.iter();

    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--copy" | "--paste" | "--clear") => {
                if operation.is_some() {
                    return Err(invalid("Specify exactly one clipboard operation"));
                }

                operation = Some(match argument.to_str() {
                    Some("--copy") => Operation::Copy,
                    Some("--paste") => Operation::Paste,
                    _ => Operation::Clear,
                });
            }

            Some("--selection") => {
                if selection.is_some() {
                    return Err(invalid("Duplicate selection option"));
                }

                selection = Some(
                    arguments
                        .next()
                        .and_then(|value| value.to_str())
                        .ok_or_else(|| invalid("Missing selection name"))?,
                );
            }

            Some("--store") => {
                if directory.is_some() {
                    return Err(invalid("Duplicate store option"));
                }

                directory = Some(PathBuf::from(
                    arguments
                        .next()
                        .ok_or_else(|| invalid("Missing store directory"))?,
                ));
            }

            _ => {
                return Err(invalid("Unknown native clipboard argument"));
            }
        }
    }

    let operation = operation.ok_or_else(|| invalid("No clipboard operation specified"))?;

    let selection = selection.unwrap_or("clipboard");

    let directory = directory.or_else(|| std::env::var_os("CATCOPY_STORE").map(PathBuf::from));

    let store = match directory {
        Some(directory) => StoreDirectory::open(directory)?,
        None => StoreDirectory::open_default()?,
    };

    match operation {
        Operation::Copy => {
            store.copy_selection(selection, io::stdin().lock(), PayloadKind::Bytes)?;

            Ok(())
        }

        Operation::Paste => {
            let mut reader = store.open_selection(selection)?;

            let mut output = io::stdout().lock();

            io::copy(&mut reader, &mut output)?;

            if reader.remaining() != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete clipboard payload",
                ));
            }

            output.flush()
        }

        Operation::Clear => store.clear_selection(selection),
    }
}
