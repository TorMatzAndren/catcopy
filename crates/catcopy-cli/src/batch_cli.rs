//! Native batch transport.
//!
//! External report input is prepared before entering
//! the batch mutation transaction. No command execution
//! or user-controlled stdin wait holds the batch lock.

use catcopy_store::{BatchStore, HistoryPolicy, StoreDirectory};

use rustix::fs::{Mode, OFlags, fchmod, openat};

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[derive(Clone)]
enum Destination {
    Stdout,
    Clipboard,
    Remote(OsString),
}

enum Operation {
    Append,
    Show,
    Path,
    Clear,
    Command(Vec<OsString>, bool),
}

struct Options {
    name: String,
    operation: Operation,
    destination: Option<Destination>,
    store: Option<std::path::PathBuf>,
    history: HistoryPolicy,
}

/// Recognize batch requests without interpreting tokens
/// belonging to a command after the execution separator.
pub fn recognizes(arguments: &[OsString]) -> bool {
    let mut index = 0;

    while index < arguments.len() {
        match arguments[index].to_str() {
            Some("--") => return false,
            Some("--batch") => return true,
            Some("--store" | "--to" | "--selection" | "--mime" | "--id") => {
                index += 2;
            }
            Some("--representation") => index += 3,
            _ => index += 1,
        }
    }

    false
}

fn parse(arguments: &[OsString], compatibility: bool) -> io::Result<Options> {
    let mut name = None;
    let mut operation = None;
    let mut destination = None;
    let mut store = None;
    let mut raw = false;
    let mut private = false;
    let mut index = 0;

    while index < arguments.len() {
        match arguments[index].to_str() {
            Some("--batch") => {
                if name.is_some() {
                    return Err(invalid("Duplicate batch selector"));
                }

                index += 1;

                let value = arguments
                    .get(index)
                    .and_then(|value| value.to_str())
                    .ok_or_else(|| invalid("Missing batch name"))?;

                BatchStore::validate_name(value)?;

                name = Some(value.to_owned());
            }

            Some("--store") => {
                if store.is_some() {
                    return Err(invalid("Duplicate store selector"));
                }

                index += 1;

                let value = arguments
                    .get(index)
                    .ok_or_else(|| invalid("Missing store path"))?;

                store = Some(std::path::PathBuf::from(value));
            }

            Some("--to") => {
                if !compatibility {
                    return Err(invalid(
                        "Remote batch destinations require the compatibility interface",
                    ));
                }

                if destination.is_some() {
                    return Err(invalid("Duplicate batch destination"));
                }

                index += 1;

                let host = arguments
                    .get(index)
                    .ok_or_else(|| invalid("Missing SSH destination"))?;

                crate::remote::validate_host(host.as_os_str())?;

                destination = Some(if crate::remote::is_local_target(host.as_os_str()) {
                    Destination::Clipboard
                } else {
                    Destination::Remote(host.clone())
                });
            }

            Some("--stdout" | "--clipboard") => {
                if destination.is_some() {
                    return Err(invalid("Duplicate batch destination"));
                }

                destination = Some(if arguments[index] == "--clipboard" {
                    Destination::Clipboard
                } else {
                    Destination::Stdout
                });
            }

            Some("--append" | "--show" | "--clear" | "--path") => {
                if operation.is_some() {
                    return Err(invalid("Multiple batch operations"));
                }

                operation = Some(match arguments[index].to_str() {
                    Some("--append") => Operation::Append,
                    Some("--show") => Operation::Show,
                    Some("--path") => Operation::Path,
                    Some("--clear") => Operation::Clear,
                    _ => unreachable!(),
                });
            }

            Some("--private") => {
                if private {
                    return Err(invalid("Duplicate privacy option"));
                }

                private = true;
            }

            Some("--raw") => {
                if raw {
                    return Err(invalid("Duplicate raw option"));
                }

                raw = true;
            }

            Some("--") => {
                if operation.is_some() {
                    return Err(invalid("Multiple batch operations"));
                }

                let command = &arguments[index + 1..];

                if command.is_empty() {
                    return Err(invalid("Missing batch command"));
                }

                operation = Some(Operation::Command(command.to_vec(), raw));

                break;
            }

            _ => return Err(invalid("Invalid batch option")),
        }

        index += 1;
    }

    let name = name.ok_or_else(|| invalid("Missing batch selector"))?;

    let operation = operation.ok_or_else(|| invalid("Missing batch operation"))?;

    if raw && !matches!(&operation, Operation::Command(..)) {
        return Err(invalid("Raw mode requires a command"));
    }

    if destination.is_some() && !matches!(&operation, Operation::Show | Operation::Command(..)) {
        return Err(invalid("Destination requires batch show or command"));
    }

    if private && !matches!(&operation, Operation::Show | Operation::Command(..)) {
        return Err(invalid("Batch privacy requires clipboard export"));
    }

    Ok(Options {
        name,
        operation,
        destination,
        store,
        history: if private {
            HistoryPolicy::Exclude
        } else {
            HistoryPolicy::Configured
        },
    })
}

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    run_with_policy(arguments, false, false)
}

/// User-facing batch capture intentionally publishes
/// accumulated reports unless another destination
/// has been explicitly selected.
pub fn run_compatibility(arguments: &[OsString], quiet: bool) -> io::Result<()> {
    run_with_policy(arguments, true, quiet)
}

fn run_with_policy(arguments: &[OsString], compatibility: bool, quiet: bool) -> io::Result<()> {
    let mut options = parse(arguments, compatibility)?;

    if compatibility
        && options.destination.is_none()
        && matches!(&options.operation, Operation::Show | Operation::Command(..))
    {
        options.destination = Some(Destination::Clipboard);
    }

    // Validate privacy before opening the batch store,
    // preparing output or executing a source command.
    if options.history == HistoryPolicy::Exclude
        && !matches!(
            &options.destination,
            Some(Destination::Clipboard | Destination::Remote(_))
        )
    {
        return Err(invalid(
            "Private batch export requires a clipboard destination",
        ));
    }

    let name = options.name.as_str();

    let store = match options
        .store
        .or_else(|| std::env::var_os("CATCOPY_STORE").map(std::path::PathBuf::from))
    {
        Some(path) => StoreDirectory::open(path)?,
        None => StoreDirectory::open_default()?,
    };

    let batches = BatchStore::open(&store)?;

    match options.operation {
        Operation::Command(arguments, raw) => {
            let status = crate::batch_command::run(&store, &batches, name, &arguments, raw)?;

            if let Some(destination) = &options.destination {
                export_batch(&store, &batches, name, destination, options.history)?;
            }

            if compatibility && !quiet {
                if let Some(destination) = &options.destination {
                    report_destination(destination)?;
                }

                writeln!(
                    io::stderr().lock(),
                    "Appended command output to batch: {name}"
                )?;
            }

            if status != 0 {
                std::process::exit(status);
            }

            Ok(())
        }

        Operation::Append => {
            // Anonymous input preparation. Failed or
            // interrupted input cannot become a report.
            let mut prepared = prepare_report(&store)?;

            {
                let mut stdin = io::stdin().lock();

                io::copy(&mut stdin, &mut prepared)?;
            }

            prepared.seek(SeekFrom::Start(0))?;

            batches.append(name, prepared)?;

            Ok(())
        }

        Operation::Show => {
            let destination = options.destination.unwrap_or(Destination::Stdout);

            export_batch(&store, &batches, name, &destination, options.history)?;

            if compatibility && !quiet {
                report_destination(&destination)?;

                writeln!(io::stderr().lock(), "Captured batch: {name}")?;
            }

            Ok(())
        }

        Operation::Path => {
            use std::os::unix::ffi::OsStrExt;

            let path = batches.export_snapshot(name)?;

            let mut stdout = io::stdout().lock();

            stdout.write_all(path.as_os_str().as_bytes())?;
            stdout.write_all(b"\n")?;

            stdout.flush()
        }

        Operation::Clear => {
            batches.clear(name)?;

            if compatibility && !quiet {
                writeln!(io::stderr().lock(), "Cleared batch: {name}")?;
            }

            Ok(())
        }
    }
}

/// Private anonymous preparation file shared by batch
/// input and command-report capture.
pub(crate) fn prepare_report(store: &StoreDirectory) -> io::Result<File> {
    let descriptor = openat(
        store,
        ".",
        OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
        Mode::from_bits_truncate(0o600),
    )?;

    fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

    Ok(File::from(descriptor))
}

/// Export one consistent committed report snapshot.
///
/// Export does not consume or mutate the batch.
fn export_batch(
    store: &StoreDirectory,
    batches: &BatchStore,
    name: &str,
    destination: &Destination,
    history: HistoryPolicy,
) -> io::Result<()> {
    let mut reader = batches.open_batch(name)?;

    match destination {
        Destination::Stdout => {
            let mut stdout = io::stdout().lock();

            io::copy(&mut reader, &mut stdout)?;

            stdout.flush()
        }

        Destination::Clipboard => {
            store.copy_selection_with_history(
                "clipboard",
                &mut reader,
                catcopy_core::PayloadKind::Bytes,
                history,
            )?;

            Ok(())
        }

        Destination::Remote(host) => {
            // Materialize the committed snapshot before
            // establishing the network connection.
            let mut prepared = prepare_report(store)?;

            io::copy(&mut reader, &mut prepared)?;

            drop(reader);

            crate::remote::send_prepared(host.as_os_str(), prepared, history)
        }
    }
}

fn report_destination(destination: &Destination) -> io::Result<()> {
    match destination {
        Destination::Stdout => Ok(()),

        Destination::Clipboard => {
            writeln!(io::stderr().lock(), "Copied to clipboard")
        }

        Destination::Remote(host) => {
            writeln!(
                io::stderr().lock(),
                "Copied to remote clipboard: {}",
                host.to_string_lossy(),
            )
        }
    }
}
