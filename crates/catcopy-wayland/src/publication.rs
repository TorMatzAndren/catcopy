//! Native publications exposed to Wayland data sources.
//!
//! Every representation belongs to the same native
//! publication identity. No payload staging is required.

use catcopy_core::{MediaType, PayloadId};

use crate::privacy;
use catcopy_store::{HistoryPolicy, RepresentationReader, SelectionSnapshot, StoreDirectory};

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

        Self::from_snapshot(snapshot).map(Some)
    }

    fn from_snapshot(mut snapshot: SelectionSnapshot) -> io::Result<Self> {
        // History, identity and every representation
        // originate from the same retained inode.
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

            let reader = snapshot.representation_reader(Some(&media))?;

            if reader.len() != representation.integrity.size {
                return Err(io::Error::other("Representation extent changed"));
            }

            readers.insert(representation.media_type, reader);
        }

        if readers.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "No exposable clipboard representations",
            ));
        }

        Ok(Self {
            id: metadata.id,
            history,
            readers,
        })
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

    #[test]
    fn preparation_survives_replacement_and_clear() {
        use std::io::Read;

        let (_directory, store) = fixture();

        let original = b"Retained private publication";

        let first = publish(&store, HistoryPolicy::Exclude, original);

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(snapshot.id(), first.id);

        let replacement = publish(&store, HistoryPolicy::Configured, b"Unrelated replacement");

        assert_ne!(replacement.id, first.id);

        store.clear_selection("clipboard").unwrap();

        // Construct the complete graphical publication
        // only after replacement and pathname removal.
        let retained = Publication::from_snapshot(snapshot).unwrap();

        assert_eq!(retained.id, first.id);

        assert_eq!(retained.hint_value(privacy::KDE_HINT), Some(&b"secret"[..]),);

        let mut reader = retained
            .reader("application/octet-stream")
            .unwrap()
            .unwrap();

        let mut output = Vec::new();

        reader.read_to_end(&mut output).unwrap();

        assert_eq!(output, original);
    }

    #[test]
    fn borrowed_snapshot_readers_are_independent() {
        use std::io::Read;

        let (_directory, store) = fixture();

        publish(&store, HistoryPolicy::Exclude, b"abcdef");

        let mut snapshot = store.open_selection_snapshot("clipboard").unwrap();

        let media: MediaType = "application/octet-stream".parse().unwrap();

        let mut first = snapshot.representation_reader(Some(&media)).unwrap();

        let mut prefix = [0_u8; 2];

        first.read_exact(&mut prefix).unwrap();

        assert_eq!(&prefix, b"ab");

        store.clear_selection("clipboard").unwrap();

        let mut second = snapshot.representation_reader(Some(&media)).unwrap();

        assert_eq!(first.position(), 2);
        assert_eq!(second.position(), 0);

        let mut output = Vec::new();

        second.read_to_end(&mut output).unwrap();

        assert_eq!(output, b"abcdef");

        output.clear();

        first.read_to_end(&mut output).unwrap();

        assert_eq!(output, b"cdef");

        let unavailable: MediaType = "text/html".parse().unwrap();

        assert!(matches!(
            snapshot.representation_reader(
                Some(&unavailable)
            ),
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
        ));
    }
}
