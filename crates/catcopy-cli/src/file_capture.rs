//! Compatibility file publication using native sources
//! and the existing transactional selection engine.

use crate::file_source::FileSources;

use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::ffi::{OsStr, OsString};
use std::io::{self, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileMode {
    Auto,
    Text,
    Reference,
}

pub fn run(
    files: &[OsString],
    mode: FileMode,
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

        if stdout || mode == FileMode::Reference {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid remote file destination",
            ));
        }
    }

    if stdout && mode == FileMode::Reference {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "File references require a clipboard destination",
        ));
    }

    let mut sources = FileSources::open(files)?;

    if stdout {
        let mut output = io::stdout().lock();

        sources.write_framed(&mut output)?;
        output.flush()?;

        if !quiet {
            report_status(b"Captured file(s):", files)?;
        }

        return Ok(());
    }

    let store = match std::env::var_os("CATCOPY_STORE") {
        Some(directory) => StoreDirectory::open(PathBuf::from(directory))?,

        None => StoreDirectory::open_default()?,
    };

    let reference = match mode {
        FileMode::Auto => !sources.all_text()?,
        FileMode::Text => false,
        FileMode::Reference => true,
    };

    if let Some(host) = remote_host {
        if reference {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "Remote file attachments require artifact transport; use --text for explicit framed byte transport",
            ));
        }

        let mut prepared = crate::batch_cli::prepare_report(&store)?;

        sources.write_framed(&mut prepared)?;

        crate::remote::send_prepared(host, prepared)?;

        if !quiet {
            writeln!(
                io::stderr().lock(),
                "Copied to remote clipboard: {}",
                host.to_string_lossy(),
            )?;

            report_status(b"Captured file(s):", files)?;
        }

        return Ok(());
    }

    // Finish preparation before selection publication.
    // Failed file reads cannot replace the clipboard.
    let mut prepared = crate::batch_cli::prepare_report(&store)?;

    if reference {
        sources.write_uri_list(&mut prepared)?;
        prepared.seek(SeekFrom::Start(0))?;

        let media_type: MediaType = "text/uri-list".parse()?;

        store.copy_typed_selection_with_history(
            "clipboard",
            &mut prepared,
            PayloadKind::FileReference,
            &media_type,
            history,
        )?;

        if !quiet {
            report_status(b"Copied file reference(s):", files)?;
        }
    } else {
        sources.write_framed(&mut prepared)?;
        prepared.seek(SeekFrom::Start(0))?;

        // Validate the actual prepared representation,
        // including framing and original filename bytes.
        // Source contents may have changed since initial
        // classification.
        let text = crate::file_source::is_text(&mut prepared)?;

        prepared.seek(SeekFrom::Start(0))?;

        if text {
            let media_type: MediaType = "text/plain;charset=utf-8".parse()?;

            store.copy_typed_selection_with_history(
                "clipboard",
                &mut prepared,
                PayloadKind::Text,
                &media_type,
                history,
            )?;
        } else {
            store.copy_selection_with_history(
                "clipboard",
                &mut prepared,
                PayloadKind::Bytes,
                history,
            )?;
        }

        if !quiet {
            writeln!(io::stderr().lock(), "Copied to clipboard")?;

            report_status(b"Captured file(s):", files)?;
        }
    }

    Ok(())
}

fn report_status(prefix: &[u8], files: &[OsString]) -> io::Result<()> {
    let mut output = io::stderr().lock();

    output.write_all(prefix)?;

    for file in files {
        output.write_all(b" ")?;

        output.write_all(file.as_os_str().as_bytes())?;
    }

    output.write_all(b"\n")?;

    output.flush()
}
