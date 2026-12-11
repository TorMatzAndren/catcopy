//! Graphical-session-independent clipboard interface.

use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::StoreDirectory;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
enum Operation {
    Copy,
    Paste,
    Clear,
    Types,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn recognizes(argument: &OsString) -> bool {
    matches!(
        argument.to_str(),
        Some("--copy" | "--paste" | "--clear" | "--types" | "--mime" | "--selection" | "--store")
    )
}

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    let mut operation = None;
    let mut selection = None;
    let mut directory = None;
    let mut media_type: Option<MediaType> = None;

    let mut arguments = arguments.iter();

    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--copy" | "--paste" | "--clear" | "--types") => {
                if operation.is_some() {
                    return Err(invalid("Specify exactly one clipboard operation"));
                }

                operation = Some(match argument.to_str() {
                    Some("--copy") => Operation::Copy,
                    Some("--paste") => Operation::Paste,
                    Some("--types") => Operation::Types,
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

            Some("--mime") => {
                if media_type.is_some() {
                    return Err(invalid("Duplicate MIME option"));
                }

                let declaration = arguments
                    .next()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| invalid("Missing MIME declaration"))?;

                media_type = Some(declaration.parse::<MediaType>()?);
            }

            _ => {
                return Err(invalid("Unknown native clipboard argument"));
            }
        }
    }

    let operation = operation.ok_or_else(|| invalid("No clipboard operation specified"))?;

    if media_type.is_some() && matches!(operation, Operation::Clear | Operation::Types) {
        return Err(invalid("MIME selection requires copy or paste"));
    }

    let selection = selection.unwrap_or("clipboard");

    let directory = directory.or_else(|| std::env::var_os("CATCOPY_STORE").map(PathBuf::from));

    let store = match directory {
        Some(directory) => StoreDirectory::open(directory)?,
        None => StoreDirectory::open_default()?,
    };

    match operation {
        Operation::Copy => {
            if let Some(media_type) = media_type.as_ref() {
                let kind = if media_type.essence() == "text/uri-list" {
                    PayloadKind::FileReference
                } else if media_type.essence().starts_with("text/") {
                    PayloadKind::Text
                } else {
                    PayloadKind::Bytes
                };

                store.copy_typed_selection(selection, io::stdin().lock(), kind, media_type)?;
            } else {
                store.copy_selection(selection, io::stdin().lock(), PayloadKind::Bytes)?;
            }

            Ok(())
        }

        Operation::Paste => {
            let mut reader = store.open_selection(selection)?;

            if let Some(requested) = media_type.as_ref()
                && reader.effective_media_type() != requested.as_str()
            {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    "Requested MIME representation is unavailable",
                ));
            }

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

        Operation::Types => {
            let reader = store.open_selection(selection)?;

            let mut output = io::stdout().lock();

            writeln!(output, "{}", reader.effective_media_type(),)?;

            output.flush()
        }

        Operation::Clear => store.clear_selection(selection),
    }
}
