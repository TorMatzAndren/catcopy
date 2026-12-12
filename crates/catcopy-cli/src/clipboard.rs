//! Graphical-session-independent clipboard interface.

use catcopy_core::{MediaType, PayloadId, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy)]
enum Operation {
    Copy,
    Paste,
    Clear,
    Types,
    Watch,
    WatchOwned,
    Inspect,
    Pending,
    PendingInspect,
    PendingPaste,
    Acknowledge,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub fn recognizes(argument: &OsString) -> bool {
    matches!(
        argument.to_str(),
        Some(
            "--copy"
                | "--paste"
                | "--clear"
                | "--types"
                | "--watch"
                | "--watch-owned"
                | "--inspect"
                | "--pending"
                | "--pending-inspect"
                | "--pending-paste"
                | "--acknowledge"
                | "--mime"
                | "--representation"
                | "--once"
                | "--private"
                | "--id"
                | "--selection"
                | "--store"
        )
    )
}

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    let mut operation = None;
    let mut command: Option<Vec<OsString>> = None;
    let mut consume = false;
    let mut private = false;
    let mut expected_id: Option<PayloadId> = None;
    let mut pending_id: Option<PayloadId> = None;
    let mut selection = None;
    let mut directory = None;
    let mut media_type: Option<MediaType> = None;

    let mut representations: Vec<(MediaType, PathBuf)> = Vec::new();

    let mut arguments = arguments.iter();

    while let Some(argument) = arguments.next() {
        match argument.to_str() {
            Some("--") => {
                let remaining: Vec<OsString> = arguments.cloned().collect();

                if remaining.is_empty() {
                    return Err(invalid("Missing command to capture"));
                }

                command = Some(remaining);
                break;
            }

            Some(
                "--copy" | "--paste" | "--clear" | "--types" | "--watch" | "--watch-owned"
                | "--inspect",
            ) => {
                if operation.is_some() {
                    return Err(invalid("Specify exactly one clipboard operation"));
                }

                operation = Some(match argument.to_str() {
                    Some("--copy") => Operation::Copy,
                    Some("--paste") => Operation::Paste,
                    Some("--types") => Operation::Types,
                    Some("--watch") => Operation::Watch,
                    Some("--watch-owned") => Operation::WatchOwned,
                    Some("--inspect") => Operation::Inspect,
                    _ => Operation::Clear,
                });
            }

            Some("--pending") => {
                if operation.is_some() {
                    return Err(invalid("Specify exactly one clipboard operation"));
                }

                operation = Some(Operation::Pending);
            }

            Some("--pending-inspect" | "--pending-paste" | "--acknowledge") => {
                if operation.is_some() {
                    return Err(invalid("Specify exactly one clipboard operation"));
                }

                operation = Some(match argument.to_str() {
                    Some("--pending-inspect") => Operation::PendingInspect,
                    Some("--pending-paste") => Operation::PendingPaste,
                    _ => Operation::Acknowledge,
                });

                let value = arguments
                    .next()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| invalid("Missing pending publication identity"))?;

                pending_id = Some(
                    value
                        .parse::<PayloadId>()
                        .map_err(|_| invalid("Invalid pending publication identity"))?,
                );
            }

            Some("--private") => {
                if private {
                    return Err(invalid("Duplicate privacy option"));
                }

                private = true;
            }

            Some("--once") => {
                if consume {
                    return Err(invalid("Duplicate one-time retrieval option"));
                }

                consume = true;
            }

            Some("--id") => {
                if expected_id.is_some() {
                    return Err(invalid("Duplicate publication identity"));
                }

                let value = arguments
                    .next()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| invalid("Missing publication identity"))?;

                expected_id = Some(
                    value
                        .parse::<PayloadId>()
                        .map_err(|_| invalid("Invalid publication identity"))?,
                );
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

            Some("--representation") => {
                let declaration = arguments
                    .next()
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| invalid("Missing representation MIME type"))?
                    .parse::<MediaType>()?;

                let path = PathBuf::from(
                    arguments
                        .next()
                        .ok_or_else(|| invalid("Missing representation file"))?,
                );

                representations.push((declaration, path));
            }

            _ => {
                return Err(invalid("Unknown native clipboard argument"));
            }
        }
    }

    let operation = operation.ok_or_else(|| invalid("No clipboard operation specified"))?;

    if private && !matches!(operation, Operation::Copy) {
        return Err(invalid("Privacy requires a copy operation"));
    }

    // Until command-capture privacy is implemented,
    // reject before executing a potentially sensitive command.
    if private && command.is_some() {
        return Err(invalid("Private command capture is not yet supported"));
    }

    let history = if private {
        HistoryPolicy::Exclude
    } else {
        HistoryPolicy::Configured
    };

    if media_type.is_some()
        && matches!(
            operation,
            Operation::Clear
                | Operation::Types
                | Operation::Watch
                | Operation::WatchOwned
                | Operation::Inspect
                | Operation::Pending
                | Operation::PendingInspect
                | Operation::Acknowledge
        )
    {
        return Err(invalid("MIME selection requires copy or paste"));
    }

    if !representations.is_empty()
        && (!matches!(operation, Operation::Copy) || media_type.is_some())
    {
        return Err(invalid("Representations require copy without --mime"));
    }

    if expected_id.is_some() && !matches!(operation, Operation::Paste) {
        return Err(invalid("Publication identity requires paste"));
    }

    if consume && !matches!(operation, Operation::Paste) {
        return Err(invalid("One-time retrieval requires paste"));
    }

    if command.is_some() && (!matches!(operation, Operation::Copy) || !representations.is_empty()) {
        return Err(invalid(
            "Command capture requires copy without representations",
        ));
    }

    if selection.is_some()
        && matches!(
            operation,
            Operation::Pending
                | Operation::PendingInspect
                | Operation::PendingPaste
                | Operation::Acknowledge
        )
    {
        return Err(invalid(
            "Pending observations are independent of selection names",
        ));
    }

    let selection = selection.unwrap_or("clipboard");

    // Validate before executing a command with possible
    // side effects.
    if selection.is_empty()
        || selection.len() > 128
        || matches!(selection, "." | "..")
        || !selection
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(invalid("Invalid selection name"));
    }

    let directory = directory.or_else(|| std::env::var_os("CATCOPY_STORE").map(PathBuf::from));

    let store = match directory {
        Some(directory) => StoreDirectory::open(directory)?,
        None => StoreDirectory::open_default()?,
    };

    match operation {
        Operation::Copy => {
            if let Some(command) = command {
                return crate::command_capture::run(
                    &store,
                    selection,
                    &command,
                    media_type.as_ref(),
                );
            }

            if !representations.is_empty() {
                let mut inputs = Vec::new();

                for (declaration, path) in representations {
                    if !path.metadata()?.is_file() {
                        return Err(invalid("Representation source must be a regular file"));
                    }

                    let file = File::open(path)?;

                    if !file.metadata()?.is_file() {
                        return Err(invalid("Representation source must be a regular file"));
                    }

                    inputs.push((declaration, file));
                }

                store.copy_bundle_with_history(selection, inputs, history)?;
            } else if let Some(media_type) = media_type.as_ref() {
                let kind = if media_type.essence() == "text/uri-list" {
                    PayloadKind::FileReference
                } else if media_type.essence().starts_with("text/") {
                    PayloadKind::Text
                } else {
                    PayloadKind::Bytes
                };

                store.copy_typed_selection_with_history(
                    selection,
                    io::stdin().lock(),
                    kind,
                    media_type,
                    history,
                )?;
            } else {
                store.copy_selection_with_history(
                    selection,
                    io::stdin().lock(),
                    PayloadKind::Bytes,
                    history,
                )?;
            }

            Ok(())
        }

        Operation::Paste => {
            let snapshot = if consume {
                store.take_selection(selection, expected_id, media_type.as_ref())?
            } else {
                let snapshot = store.open_selection_snapshot(selection)?;

                match expected_id {
                    Some(id) => snapshot.require_id(id)?,
                    None => snapshot,
                }
            };

            let mut output = io::stdout().lock();

            snapshot.paste(media_type.as_ref(), &mut output)?;

            output.flush()
        }

        Operation::Types => {
            let snapshot = store.open_selection_snapshot(selection)?;

            let mut output = io::stdout().lock();

            for declaration in snapshot.media_types() {
                writeln!(output, "{declaration}")?;
            }

            output.flush()
        }

        Operation::Inspect => crate::inspect_selection::run(&store, selection),

        Operation::Watch => crate::watch::run(&store, selection),

        Operation::WatchOwned => crate::watch::run_owned(&store, selection),

        Operation::Clear => store.clear_selection(selection),

        Operation::Pending => {
            let identities = store.pending_observations()?;

            let mut output = io::stdout().lock();

            for id in identities {
                writeln!(output, "{id}")?;
            }

            output.flush()
        }

        Operation::PendingInspect => {
            let id = pending_id.ok_or_else(|| invalid("Missing pending publication identity"))?;

            let (snapshot, chronology) = store.inspect_pending_observation(id)?;

            crate::inspect_selection::write_metadata_with_chronology(
                snapshot.metadata(),
                "clipboard",
                chronology,
            )
        }

        Operation::PendingPaste => {
            let id = pending_id.ok_or_else(|| invalid("Missing pending publication identity"))?;

            let snapshot = store.open_pending_observation(id)?;

            let mut output = io::stdout().lock();

            snapshot.paste(media_type.as_ref(), &mut output)?;

            output.flush()
        }

        Operation::Acknowledge => {
            let id = pending_id.ok_or_else(|| invalid("Missing pending publication identity"))?;

            store.acknowledge_observation(id)?;

            Ok(())
        }
    }
}
