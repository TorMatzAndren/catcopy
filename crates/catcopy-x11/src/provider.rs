//! Native clipboard representations exposed through X11.
//!
//! Anonymous files retain one publication independently
//! of subsequent native selection replacement.

use catcopy_core::{MediaType, PayloadId};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use rustix::fs::{Mode, OFlags, fchmod, openat};

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use x11rb::{
    protocol::xproto::{Atom, ConnectionExt as _},
    rust_connection::RustConnection,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub struct Representation {
    file: File,
    size: u64,
    property_type: Atom,
}

pub struct Publication {
    pub id: PayloadId,
    pub history: HistoryPolicy,
    representations: Vec<Representation>,
    targets: BTreeMap<Atom, usize>,
}

fn atom(connection: &RustConnection, name: &[u8]) -> Result<Atom> {
    Ok(connection.intern_atom(false, name)?.reply()?.atom)
}

fn anonymous(store: &StoreDirectory) -> io::Result<File> {
    let descriptor = openat(
        store,
        ".",
        OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
        Mode::from_bits_truncate(0o600),
    )?;

    fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

    Ok(File::from(descriptor))
}

/// Streaming UTF-8 validation without retaining
/// the complete representation in process memory.
fn valid_utf8(file: &mut File) -> io::Result<bool> {
    file.seek(SeekFrom::Start(0))?;

    let mut buffer = [0_u8; 65539];
    let mut pending = 0;

    loop {
        let count = loop {
            match file.read(&mut buffer[pending..]) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    continue;
                }

                result => break result?,
            }
        };

        if count == 0 {
            return Ok(pending == 0);
        }

        let length = pending + count;

        if buffer[..length].contains(&0) {
            return Ok(false);
        }

        match std::str::from_utf8(&buffer[..length]) {
            Ok(_) => pending = 0,

            Err(error) => {
                if error.error_len().is_some() {
                    return Ok(false);
                }

                let offset = error.valid_up_to();

                pending = length - offset;

                buffer.copy_within(offset..length, 0);
            }
        }
    }
}

impl Publication {
    pub fn prepare(connection: &RustConnection, store: &StoreDirectory) -> Result<Option<Self>> {
        let snapshot = match store.open_selection_snapshot("clipboard") {
            Ok(snapshot) => snapshot,

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }

            Err(error) => return Err(error.into()),
        };

        let history = snapshot.history_policy()?;

        let metadata = snapshot.metadata();

        let id = metadata.id;

        let mut publication = Self {
            id,
            history,
            representations: Vec::new(),
            targets: BTreeMap::new(),
        };

        for representation in metadata.representations {
            let media: MediaType = representation.media_type.parse()?;

            // Each representation must originate from
            // the same native publication identity.
            let snapshot = store.open_selection_snapshot("clipboard")?.require_id(id)?;

            let mut file = anonymous(store)?;

            let size = snapshot.paste(Some(&media), &mut file)?;

            if size != representation.integrity.size {
                return Err("Representation length changed".into());
            }

            let mime = representation.media_type;

            let target = atom(connection, mime.as_bytes())?;

            let is_text = if mime.starts_with("text/plain") || mime == "application/octet-stream" {
                valid_utf8(&mut file)?
            } else {
                false
            };

            file.seek(SeekFrom::Start(0))?;

            let index = publication.representations.len();

            publication.representations.push(Representation {
                file,
                size,
                property_type: target,
            });

            publication.targets.insert(target, index);

            if is_text {
                for alias in [
                    b"UTF8_STRING".as_slice(),
                    b"text/plain",
                    b"text/plain;charset=utf-8",
                ] {
                    let alias = atom(connection, alias)?;

                    publication.targets.entry(alias).or_insert(index);
                }
            }
        }

        // Do not publish a mixture of generations.
        store.open_selection_snapshot("clipboard")?.require_id(id)?;

        Ok(Some(publication))
    }

    pub fn targets(&self) -> impl Iterator<Item = Atom> + '_ {
        self.targets.keys().copied()
    }

    /// Retain the requested representation independently
    /// of subsequent clipboard replacement.
    ///
    /// Consumers must use positional reads because cloned
    /// descriptors share the underlying seek position.
    pub fn retain(&self, target: Atom) -> io::Result<Option<(File, u64)>> {
        let Some(index) = self.targets.get(&target) else {
            return Ok(None);
        };

        let representation = &self.representations[*index];

        Ok(Some((
            representation.file.try_clone()?,
            representation.size,
        )))
    }

    /// Direct X11 transfers are bounded by the server
    /// request size. Larger representations use
    /// the independent incremental transfer engine.
    pub fn direct(&mut self, target: Atom, maximum: usize) -> io::Result<Option<(Atom, Vec<u8>)>> {
        let Some(index) = self.targets.get(&target) else {
            return Ok(None);
        };

        let representation = &mut self.representations[*index];

        if representation.size > maximum as u64 {
            return Ok(None);
        }

        representation.file.seek(SeekFrom::Start(0))?;

        let mut bytes = Vec::with_capacity(representation.size as usize);

        representation.file.read_to_end(&mut bytes)?;

        if bytes.len() as u64 != representation.size {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Incomplete retained representation",
            ));
        }

        let property_type = if target == representation.property_type {
            representation.property_type
        } else {
            target
        };

        Ok(Some((property_type, bytes)))
    }
}
