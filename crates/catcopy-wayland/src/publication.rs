//! Native publications exposed to Wayland data sources.
//!
//! Every representation belongs to the same native
//! publication identity. No payload staging is required.

use catcopy_core::{MediaType, PayloadId};

use crate::privacy;
use catcopy_store::{HistoryPolicy, RepresentationReader, StoreDirectory};

use std::collections::BTreeMap;
use std::io;

pub struct Publication {
    pub id: PayloadId,
    history: HistoryPolicy,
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

        // History eligibility belongs to the
        // retained native publication descriptor.
        let history = snapshot.history_policy()?;

        let metadata = snapshot.metadata();

        let mut readers = BTreeMap::new();

        for representation in metadata.representations {
            // Reserve privacy metadata for the adapter.
            // User-supplied payload MIME declarations
            // cannot impersonate its generated hints.
            if privacy::is_hint(&representation.media_type) {
                continue;
            }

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

        if readers.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "No exposable clipboard representations",
            ));
        }

        Ok(Some(Self {
            id: metadata.id,
            history,
            readers,
        }))
    }

    pub fn types(&self) -> impl Iterator<Item = &str> {
        let hints = if self.history == HistoryPolicy::Exclude {
            &privacy::OUTGOING_HINTS[..]
        } else {
            &[]
        };

        self.readers
            .keys()
            .map(String::as_str)
            .chain(hints.iter().copied())
    }

    pub fn hint_value(&self, media: &str) -> Option<&'static [u8]> {
        if self.history == HistoryPolicy::Exclude {
            privacy::hint_value(media)
        } else {
            None
        }
    }

    pub fn reader(&self, media: &str) -> io::Result<Option<RepresentationReader>> {
        self.readers
            .get(media)
            .map(RepresentationReader::try_clone)
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcopy_core::PayloadKind;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn fixture() -> (tempfile::TempDir, StoreDirectory) {
        let directory = tempfile::tempdir().unwrap();

        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

        let store = StoreDirectory::open(directory.path()).unwrap();

        (directory, store)
    }

    fn publish(store: &StoreDirectory, history: HistoryPolicy, payload: &[u8]) -> Publication {
        let media: MediaType = "application/octet-stream".parse().unwrap();

        store
            .copy_typed_selection_with_history(
                "clipboard",
                payload,
                PayloadKind::Bytes,
                &media,
                history,
            )
            .unwrap();

        Publication::prepare(store).unwrap().unwrap()
    }

    #[test]
    fn private_source_advertises_indications() {
        let (_directory, store) = fixture();

        let publication = publish(&store, HistoryPolicy::Exclude, b"private fixture");

        let types = publication.types().collect::<Vec<_>>();

        assert!(types.contains(&privacy::KDE_HINT));
        assert!(types.contains(&privacy::NATIVE_HINT));

        assert_eq!(
            publication.hint_value(privacy::KDE_HINT),
            Some(&b"secret"[..]),
        );

        assert_eq!(
            publication.hint_value(privacy::NATIVE_HINT),
            Some(&b"exclude"[..]),
        );

        assert!(publication.reader(privacy::KDE_HINT).unwrap().is_none());
    }

    #[test]
    fn ordinary_source_has_no_indications() {
        let (_directory, store) = fixture();

        let publication = publish(&store, HistoryPolicy::Configured, b"ordinary fixture");

        let types = publication.types().collect::<Vec<_>>();

        assert_eq!(types, vec!["application/octet-stream"],);

        assert_eq!(publication.hint_value(privacy::KDE_HINT), None,);
    }

    #[test]
    fn retained_source_preserves_original_policy() {
        let (_directory, store) = fixture();

        let private = publish(&store, HistoryPolicy::Exclude, b"identical fixture");

        let ordinary = publish(&store, HistoryPolicy::Configured, b"identical fixture");

        assert_ne!(private.id, ordinary.id);

        assert!(private.hint_value(privacy::KDE_HINT).is_some());

        assert!(ordinary.hint_value(privacy::KDE_HINT).is_none());

        store.clear_selection("clipboard").unwrap();

        assert!(private.hint_value(privacy::NATIVE_HINT).is_some());
    }
}
