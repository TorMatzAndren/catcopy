//! Recoverable pending clipboard observation evidence.
//!
//! Retention is temporary delivery state, not history.
//! Ordinary payload validation remains unchanged.

use crate::StoreDirectory;

use catcopy_core::PayloadId;

use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, Stat, fstat, openat, renameat, statat, unlinkat,
};

use rustix::process::geteuid;

use std::fs::File;
use std::io;

const PREPARED: &str = ".observation-prepared";
const PENDING: &str = ".observation-pending-";
const STAGING: &str = ".selection-staging";
const CLIPBOARD: &str = ".selection-name-clipboard";

fn denied(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

fn same_inode(a: &Stat, b: &Stat) -> bool {
    a.st_dev == b.st_dev && a.st_ino == b.st_ino
}

fn pending_entry(id: PayloadId) -> String {
    format!("{PENDING}{id}")
}

fn optional_stat(store: &StoreDirectory, name: &str) -> io::Result<Option<Stat>> {
    match statat(store, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(stat)),

        Err(rustix::io::Errno::NOENT) => Ok(None),

        Err(error) => Err(error.into()),
    }
}

fn unlink_optional(store: &StoreDirectory, name: &str) -> io::Result<()> {
    match unlinkat(store, name, AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => Ok(()),

        Err(error) => Err(error.into()),
    }
}

/// Validate a retention preparation independently
/// of the ordinary single-link payload namespace.
///
/// The additional link must be explained by the
/// exact staging or current clipboard namespace.
fn open_prepared(store: &StoreDirectory) -> io::Result<Option<(File, Stat)>> {
    let descriptor = match openat(
        store,
        PREPARED,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(descriptor) => descriptor,

        Err(rustix::io::Errno::NOENT) => {
            return Ok(None);
        }

        Err(error) => return Err(error.into()),
    };

    let stat = fstat(&descriptor)?;

    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_uid != geteuid().as_raw()
        || stat.st_mode & 0o7777 != 0o600
        || !(1..=2).contains(&stat.st_nlink)
    {
        return Err(denied("Invalid observation preparation"));
    }

    let current_matches =
        optional_stat(store, CLIPBOARD)?.is_some_and(|other| same_inode(&stat, &other));

    let staging_matches =
        optional_stat(store, STAGING)?.is_some_and(|other| same_inode(&stat, &other));

    let explained_links =
        1 + if current_matches { 1 } else { 0 } + if staging_matches { 1 } else { 0 };

    if stat.st_nlink != explained_links {
        return Err(denied("Unexplained observation preparation links"));
    }

    Ok(Some((File::from(descriptor), stat)))
}

impl StoreDirectory {
    /// Open a clipboard inode under the existing
    /// selection lock. The caller retains the lock
    /// until namespace validation is complete.
    pub(crate) fn open_retained_clipboard_locked(&self) -> io::Result<crate::SelectionSnapshot> {
        let descriptor = openat(
            self,
            CLIPBOARD,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let stat = fstat(&descriptor)?;

        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || stat.st_uid != geteuid().as_raw()
            || stat.st_mode & 0o7777 != 0o600
            || !(1..=2).contains(&stat.st_nlink)
        {
            return Err(denied("Invalid retained clipboard inode"));
        }

        let snapshot = Self::decode_selection_snapshot(File::from(descriptor))?;

        let entry = pending_entry(snapshot.id());

        let retained_matches =
            optional_stat(self, &entry)?.is_some_and(|other| same_inode(&stat, &other));

        let prepared_matches =
            optional_stat(self, PREPARED)?.is_some_and(|other| same_inode(&stat, &other));

        let explained_links =
            1 + if retained_matches { 1 } else { 0 } + if prepared_matches { 1 } else { 0 };

        if stat.st_nlink != explained_links {
            return Err(denied("Unexplained clipboard retention links"));
        }

        Ok(snapshot)
    }
}

impl StoreDirectory {
    /// Recover interrupted observation preparation.
    ///
    /// Does not enable history retention.
    /// No Register process or network access occurs.
    pub fn recover_observations(&self) -> io::Result<()> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()
    }

    /// Caller holds the selection mutation lock.
    pub(crate) fn recover_observations_locked(&self) -> io::Result<()> {
        if let Some((file, stat)) = open_prepared(self)? {
            let committed =
                optional_stat(self, CLIPBOARD)?.is_some_and(|current| same_inode(&stat, &current));

            if committed {
                let snapshot = Self::decode_selection_snapshot(file)?;

                let destination = pending_entry(snapshot.id());

                // Cooperating publishers share the
                // selection lock. Never overwrite an
                // existing pending publication.
                if optional_stat(self, &destination)?.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "Pending publication already exists",
                    ));
                }

                renameat(self, PREPARED, self, destination.as_str())?;
            } else {
                // An uncommitted preparation is
                // never eligible historical evidence.
                unlink_optional(self, PREPARED)?;
            }
        }

        unlink_optional(self, STAGING)?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use catcopy_core::PayloadKind;

    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    fn fixture() -> (tempfile::TempDir, StoreDirectory, PayloadId) {
        let directory = tempfile::tempdir().expect("temporary directory");

        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

        let store = StoreDirectory::open(directory.path()).unwrap();

        let publication = store
            .copy_selection(
                "clipboard",
                &b"synthetic clipboard fixture"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        (directory, store, publication.id)
    }

    #[test]
    fn committed_preparation_promoted() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        store.recover_observations().unwrap();

        assert!(!root.join(PREPARED).exists());

        let pending = root.join(pending_entry(id));

        assert!(pending.is_file());

        let current = fs::metadata(root.join(CLIPBOARD)).unwrap();

        let retained = fs::metadata(pending).unwrap();

        assert_eq!(current.ino(), retained.ino(),);

        assert_eq!(current.nlink(), 2);

        // Recovery can be repeated.
        store.recover_observations().unwrap();
    }

    #[test]
    fn uncommitted_preparation_discarded() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(STAGING)).unwrap();

        fs::hard_link(root.join(STAGING), root.join(PREPARED)).unwrap();

        store.recover_observations().unwrap();

        assert!(!root.join(PREPARED).exists());
        assert!(!root.join(STAGING).exists());

        assert!(!root.join(pending_entry(id)).exists());

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn orphan_preparation_discarded() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        store.recover_observations().unwrap();

        assert!(!root.join(PREPARED).exists());

        assert!(!root.join(pending_entry(id)).exists());
    }

    #[test]
    fn unrelated_hard_link_rejected() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        fs::hard_link(root.join(PREPARED), root.join("unrelated")).unwrap();

        assert!(store.recover_observations().is_err());

        assert!(root.join(PREPARED).exists());
    }

    #[test]
    fn excess_links_rejected() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        fs::hard_link(root.join(CLIPBOARD), root.join("unrelated")).unwrap();

        assert!(store.recover_observations().is_err());
    }

    #[test]
    fn symlink_preparation_rejected() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        symlink(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        assert!(store.recover_observations().is_err());
    }

    #[test]
    fn insecure_permissions_rejected() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        fs::set_permissions(root.join(PREPARED), fs::Permissions::from_mode(0o644)).unwrap();

        assert!(store.recover_observations().is_err());
    }

    #[test]
    fn existing_pending_entry_not_overwritten() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        let pending = root.join(pending_entry(id));

        fs::write(&pending, b"existing pending evidence").unwrap();

        assert!(store.recover_observations().is_err());

        assert_eq!(fs::read(&pending).unwrap(), b"existing pending evidence",);

        assert!(root.join(PREPARED).exists());
    }

    #[test]
    fn retained_clipboard_snapshot_is_readable() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(id))).unwrap();

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(snapshot.id(), id);

        let mut output = Vec::new();

        snapshot.paste(None, &mut output).unwrap();

        assert_eq!(output, b"synthetic clipboard fixture",);
    }

    #[test]
    fn prepared_clipboard_snapshot_is_readable() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);

        store.recover_observations().unwrap();

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn wrong_pending_identity_is_rejected() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        let other = PayloadId::generate().unwrap();

        assert_ne!(other, id);

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(other))).unwrap();

        assert!(store.open_selection_snapshot("clipboard").is_err());
    }

    #[test]
    fn retained_snapshot_survives_acknowledgement() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        let pending = root.join(pending_entry(id));

        fs::hard_link(root.join(CLIPBOARD), &pending).unwrap();

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        {
            let _lock = store.selection_lock().unwrap();

            fs::remove_file(pending).unwrap();
        }

        assert_eq!(fs::metadata(root.join(CLIPBOARD)).unwrap().nlink(), 1,);

        let mut output = Vec::new();

        snapshot.paste(None, &mut output).unwrap();

        assert_eq!(output, b"synthetic clipboard fixture",);
    }

    #[test]
    fn retained_bundle_snapshot_is_readable() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        let index = store
            .copy_bundle(
                "clipboard",
                vec![
                    ("text/plain".parse().unwrap(), &b"plain fixture"[..]),
                    ("text/html".parse().unwrap(), &b"<b>fixture</b>"[..]),
                ],
            )
            .unwrap();

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(index.id))).unwrap();

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(snapshot.id(), index.id);
        assert_eq!(snapshot.media_types().len(), 2);

        let requested = "text/html".parse().unwrap();

        let mut output = Vec::new();

        snapshot.paste(Some(&requested), &mut output).unwrap();

        assert_eq!(output, b"<b>fixture</b>",);
    }

    #[test]
    fn other_named_selection_links_remain_forbidden() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        let metadata = store
            .copy_selection("internal", &b"internal fixture"[..], PayloadKind::Bytes)
            .unwrap();

        fs::hard_link(
            root.join(".selection-name-internal"),
            root.join(pending_entry(metadata.id)),
        )
        .unwrap();

        assert!(store.open_selection_snapshot("internal").is_err());
    }

    #[test]
    fn third_clipboard_link_remains_forbidden() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(id))).unwrap();

        fs::hard_link(root.join(CLIPBOARD), root.join("unexpected-link")).unwrap();

        assert!(store.open_selection_snapshot("clipboard").is_err());
    }

    fn prepare_committed(root: &std::path::Path) {
        fs::hard_link(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();
    }

    fn assert_pending(root: &std::path::Path, id: PayloadId) {
        assert!(!root.join(PREPARED).exists());

        assert!(root.join(pending_entry(id)).is_file());
    }

    #[test]
    fn replacement_recovers_committed_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        let next = store
            .copy_selection(
                "clipboard",
                &b"subsequent publication"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        assert_pending(root, id);

        assert_ne!(id, next.id);

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            next.id,
        );

        assert_eq!(
            fs::metadata(root.join(pending_entry(id))).unwrap().nlink(),
            1,
        );
    }

    #[test]
    fn conditional_replacement_recovers_committed_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        let next = store
            .copy_bundle_if(
                "clipboard",
                Some(id),
                vec![(
                    "text/plain".parse().unwrap(),
                    &b"conditional publication"[..],
                )],
            )
            .unwrap()
            .unwrap();

        assert_pending(root, id);

        assert_ne!(next.id, id);

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            next.id,
        );
    }

    #[test]
    fn declined_replacement_still_recovers_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        let result = store
            .copy_bundle_if(
                "clipboard",
                None,
                vec![("text/plain".parse().unwrap(), &b"declined publication"[..])],
            )
            .unwrap();

        assert!(result.is_none());

        assert_pending(root, id);

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn clearing_recovers_committed_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        store.clear_selection("clipboard").unwrap();

        assert_pending(root, id);

        assert!(!root.join(CLIPBOARD).exists());

        assert_eq!(
            fs::metadata(root.join(pending_entry(id))).unwrap().nlink(),
            1,
        );
    }

    #[test]
    fn consuming_recovers_committed_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        let snapshot = store.take_selection("clipboard", Some(id), None).unwrap();

        assert_pending(root, id);

        assert!(!root.join(CLIPBOARD).exists());

        let mut output = Vec::new();

        snapshot.paste(None, &mut output).unwrap();

        assert_eq!(output, b"synthetic clipboard fixture",);
    }

    #[test]
    fn unrelated_mutation_recovers_committed_observation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        prepare_committed(root);

        store
            .copy_selection(
                "internal",
                &b"independent selection"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        assert_pending(root, id);

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn mutation_discards_uncommitted_preparation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(STAGING)).unwrap();

        fs::hard_link(root.join(STAGING), root.join(PREPARED)).unwrap();

        store.clear_selection("clipboard").unwrap();

        assert!(!root.join(PREPARED).exists());
        assert!(!root.join(STAGING).exists());
        assert!(!root.join(CLIPBOARD).exists());

        assert!(!root.join(pending_entry(id)).exists());
    }

    #[test]
    fn invalid_preparation_blocks_destructive_mutation() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        symlink(root.join(CLIPBOARD), root.join(PREPARED)).unwrap();

        assert!(store.clear_selection("clipboard").is_err());

        assert!(
            store
                .copy_selection("clipboard", &b"replacement"[..], PayloadKind::Bytes,)
                .is_err()
        );

        fs::remove_file(root.join(PREPARED)).unwrap();

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn legacy_reader_supports_retained_single_selection() {
        use std::io::Read;

        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(id))).unwrap();

        let mut reader = store.open_selection("clipboard").unwrap();

        let mut output = Vec::new();

        reader.read_to_end(&mut output).unwrap();

        assert_eq!(output, b"synthetic clipboard fixture",);
    }

    #[test]
    fn legacy_reader_supports_retained_bundle() {
        use std::io::Read;

        let (directory, store, _) = fixture();
        let root = directory.path();

        let bundle = store
            .copy_bundle(
                "clipboard",
                vec![("text/plain".parse().unwrap(), &b"bundle fixture"[..])],
            )
            .unwrap();

        fs::hard_link(root.join(CLIPBOARD), root.join(pending_entry(bundle.id))).unwrap();

        let mut reader = store.open_bundle("clipboard").unwrap();

        let mut output = Vec::new();

        reader
            .representation(None)
            .unwrap()
            .read_to_end(&mut output)
            .unwrap();

        assert_eq!(output, b"bundle fixture");
    }

    #[test]
    fn reader_format_boundaries_preserved() {
        let (_directory, store, _) = fixture();

        assert!(store.open_bundle("clipboard").is_err());

        store
            .copy_bundle(
                "clipboard",
                vec![("text/plain".parse().unwrap(), &b"bundle fixture"[..])],
            )
            .unwrap();

        assert!(store.open_selection("clipboard").is_err());
    }

    #[test]
    fn ordinary_single_link_validation_preserved() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join("unrelated")).unwrap();

        assert!(store.open_selection_snapshot("clipboard").is_err());
    }
}
