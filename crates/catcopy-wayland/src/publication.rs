//! Native publications exposed to Wayland data sources.
//!
//! Every representation belongs to the same native
//! publication identity. No payload staging is required.

use catcopy_core::{MediaType, PayloadId};
use catcopy_store::{HistoryPolicy, RepresentationReader, StoreDirectory};

use std::collections::BTreeMap;
use std::io;

pub struct Publication {
    pub id: PayloadId,
    readers: BTreeMap<String, RepresentationReader>,
}

impl Publication {
    pub fn prepare(store: &StoreDirectory) -> io::Result<Option<Self>> {
        let snapshot = match store.open_selection_snapshot("clipboard") {
            Ok(snapshot) => snapshot,

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }

            Err(error) => return Err(error),
        };

        // Until graphical privacy indication support
        // is qualified, fail closed for private data.
        if snapshot.history_policy()? == HistoryPolicy::Exclude {
            return Err(io::Error::other(
                "Private Wayland publication not yet supported",
            ));
        }

        let metadata = snapshot.metadata();

        let mut readers = BTreeMap::new();

        for representation in metadata.representations {
            let media: MediaType = representation
                .media_type
                .parse()
                .map_err(|_| io::Error::other("Invalid stored MIME declaration"))?;

            let reader = store
                .open_selection_snapshot("clipboard")?
                .require_id(metadata.id)?
                .into_representation_reader(Some(&media))?;

            if reader.len() != representation.integrity.size {
                return Err(io::Error::other("Representation extent changed"));
            }

            readers.insert(representation.media_type, reader);
        }

        store
            .open_selection_snapshot("clipboard")?
            .require_id(metadata.id)?;

        Ok(Some(Self {
            id: metadata.id,
            readers,
        }))
    }

    pub fn types(&self) -> impl Iterator<Item = &str> {
        self.readers.keys().map(String::as_str)
    }

    pub fn reader(&self, media: &str) -> io::Result<Option<RepresentationReader>> {
        self.readers
            .get(media)
            .map(RepresentationReader::try_clone)
            .transpose()
    }
}
