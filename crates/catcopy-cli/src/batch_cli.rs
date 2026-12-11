//! Native batch transport.
//!
//! External report input is prepared before entering
//! the batch mutation transaction. No command execution
//! or user-controlled stdin wait holds the batch lock.

use catcopy_store::{BatchStore, StoreDirectory};

use rustix::fs::{Mode, OFlags, fchmod, openat};

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

enum Operation {
    Append,
    Show,
    Clear,
    Command(Vec<OsString>, bool),
}

pub fn run(arguments: &[OsString]) -> io::Result<()> {
    let [flag, name, rest @ ..] = arguments else {
        return Err(invalid("Expected --batch NAME OPERATION"));
    };

    if flag != "--batch" {
        return Err(invalid("Invalid batch operation"));
    }

    let name = name
        .to_str()
        .ok_or_else(|| invalid("Batch name must be UTF-8"))?;

    BatchStore::validate_name(name)?;

    let operation = match rest {
        [operation] if operation == "--append" => Operation::Append,

        [operation] if operation == "--show" => Operation::Show,

        [operation] if operation == "--clear" => Operation::Clear,

        [separator, command @ ..] if separator == "--" && !command.is_empty() => {
            Operation::Command(command.to_vec(), false)
        }

        [raw, separator, command @ ..]
            if raw == "--raw" && separator == "--" && !command.is_empty() =>
        {
            Operation::Command(command.to_vec(), true)
        }

        _ => return Err(invalid("Invalid batch operation")),
    };

    let store = match std::env::var_os("CATCOPY_STORE") {
        Some(path) => StoreDirectory::open(std::path::PathBuf::from(path))?,

        None => StoreDirectory::open_default()?,
    };

    let batches = BatchStore::open(&store)?;

    match operation {
        Operation::Command(arguments, raw) => {
            crate::batch_command::run(&store, &batches, name, &arguments, raw)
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
            let mut reader = batches.open_batch(name)?;

            let mut stdout = io::stdout().lock();

            io::copy(&mut reader, &mut stdout)?;

            stdout.flush()
        }

        Operation::Clear => batches.clear(name),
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
