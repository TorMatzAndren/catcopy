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

/// History eligibility of an individual publication.
///
/// Configured follows the store retention policy.
/// Exclude bypasses history retention without changing
/// clipboard visibility or other publishers' policies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryPolicy {
    #[default]
    Configured,
    Exclude,
}

const SEQUENCE: &str = ".observation-sequence";
const SEQUENCE_STAGING: &str = ".observation-sequence-staging";
const TIME_PREPARED: &str = ".observation-time-prepared";
const TIME_PREFIX: &str = ".observation-time-";

/// Original publication chronology, independent
/// of consumer acquisition or ingestion time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObservationChronology {
    pub sequence: u64,
    pub unix_seconds: u64,
    pub nanoseconds: u32,
}

fn time_entry(id: PayloadId) -> String {
    format!("{TIME_PREFIX}{id}")
}

/// Read a bounded private metadata record.
fn read_record(store: &StoreDirectory, name: &str) -> io::Result<Option<String>> {
    use std::io::Read;

    let file = match store.open_payload_file(name, true) {
        Ok(file) => file,

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }

        Err(error) => return Err(error),
    };

    let mut content = String::new();

    file.take(257).read_to_string(&mut content)?;

    if content.len() > 256 {
        return Err(io::Error::other(
            "Observation metadata record exceeds format length",
        ));
    }

    Ok(Some(content))
}

/// Publish a complete small record without exposing
/// partially written metadata.
fn create_record(store: &StoreDirectory, name: &str, content: &str) -> io::Result<()> {
    use rustix::fs::{CWD, fchmod, linkat};
    use std::io::Write;
    use std::os::fd::AsRawFd;

    let descriptor = openat(
        store,
        ".",
        OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
        Mode::from_bits_truncate(0o600),
    )?;

    fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

    let mut file = File::from(descriptor);

    file.write_all(content.as_bytes())?;
    file.sync_all()?;

    let path = format!("/proc/self/fd/{}", file.as_raw_fd(),);

    linkat(CWD, path.as_str(), store, name, AtFlags::SYMLINK_FOLLOW)?;

    Ok(())
}

/// Reserve a sequence before publication.
/// Uncommitted reservations may leave gaps.
fn reserve_sequence(store: &StoreDirectory) -> io::Result<u64> {
    let previous = match read_record(store, SEQUENCE)? {
        Some(content) => content
            .trim()
            .parse::<u64>()
            .map_err(|_| io::Error::other("Invalid observation sequence"))?,

        None => 0,
    };

    let sequence = previous
        .checked_add(1)
        .ok_or_else(|| io::Error::other("Observation sequence exhausted"))?;

    unlink_optional(store, SEQUENCE_STAGING)?;

    create_record(store, SEQUENCE_STAGING, &format!("{sequence}\n"))?;

    renameat(store, SEQUENCE_STAGING, store, SEQUENCE)?;

    Ok(sequence)
}

fn prepare_chronology(store: &StoreDirectory, id: PayloadId) -> io::Result<()> {
    let sequence = reserve_sequence(store)?;

    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?;

    create_record(
        store,
        TIME_PREPARED,
        &format!(
            "CCOT1 {id} {sequence} {} {}\n",
            timestamp.as_secs(),
            timestamp.subsec_nanos(),
        ),
    )
}

fn read_chronology(
    store: &StoreDirectory,
    name: &str,
    id: PayloadId,
) -> io::Result<Option<ObservationChronology>> {
    let Some(content) = read_record(store, name)? else {
        return Ok(None);
    };

    let fields: Vec<_> = content.split_whitespace().collect();

    let [version, identity, sequence, seconds, nanos] = fields.as_slice() else {
        return Err(io::Error::other("Invalid observation chronology record"));
    };

    if *version != "CCOT1" || identity.parse::<PayloadId>().ok() != Some(id) {
        return Err(io::Error::other("Observation chronology identity mismatch"));
    }

    let sequence = sequence.parse::<u64>().map_err(io::Error::other)?;

    let unix_seconds = seconds.parse::<u64>().map_err(io::Error::other)?;

    let nanoseconds = nanos.parse::<u32>().map_err(io::Error::other)?;

    if sequence == 0 || nanoseconds >= 1_000_000_000 {
        return Err(io::Error::other("Invalid observation chronology values"));
    }

    Ok(Some(ObservationChronology {
        sequence,
        unix_seconds,
        nanoseconds,
    }))
}

/// Promote metadata before the retained payload.
/// Recovery can resume between the two renames.
fn promote_chronology(store: &StoreDirectory, id: PayloadId) -> io::Result<()> {
    let destination = time_entry(id);

    if read_chronology(store, TIME_PREPARED, id)?.is_some() {
        if optional_stat(store, &destination)?.is_some() {
            return Err(io::Error::other("Observation chronology already exists"));
        }

        renameat(store, TIME_PREPARED, store, destination.as_str())?;
    } else {
        // Either promotion already completed before an
        // interruption, or this is a legacy preparation.
        read_chronology(store, &destination, id)?;
    }

    Ok(())
}

const POLICY: &str = ".observation-policy";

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

/// Pending delivery budgets count complete stored
/// payload files, including their native headers.
struct RetentionPolicy {
    maximum_bytes: u64,
    maximum_publications: u64,
}

fn retention_policy(store: &StoreDirectory) -> io::Result<Option<RetentionPolicy>> {
    use std::io::Read;

    let file = match store.open_payload_file(POLICY, true) {
        Ok(file) => file,

        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(None);
        }

        Err(error) => return Err(error),
    };

    let mut text = String::new();

    file.take(129).read_to_string(&mut text)?;

    if text.len() > 128 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Observation policy exceeds format length",
        ));
    }

    let mut fields = text.split_whitespace();

    if fields.next() != Some("CCOR1") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid observation policy version",
        ));
    }

    let mut number = || -> io::Result<u64> {
        fields
            .next()
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid observation retention budget",
                )
            })
    };

    let maximum_bytes = number()?;
    let maximum_publications = number()?;

    if fields.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected observation policy fields",
        ));
    }

    Ok(Some(RetentionPolicy {
        maximum_bytes,
        maximum_publications,
    }))
}

/// Inspect pending namespace occupancy under the
/// existing selection mutation lock.
///
/// Uses the retained store descriptor, not the
/// original potentially replaced directory path.
fn pending_usage(store: &StoreDirectory) -> io::Result<(u64, u64)> {
    use std::os::fd::{AsFd, AsRawFd};

    let directory = format!("/proc/self/fd/{}", store.as_fd().as_raw_fd(),);

    let mut bytes = 0_u64;
    let mut publications = 0_u64;

    for item in std::fs::read_dir(directory)? {
        let item = item?;
        let name = item.file_name();

        let Some(name) = name.to_str() else {
            continue;
        };

        let Some(identity) = name.strip_prefix(PENDING) else {
            continue;
        };

        identity.parse::<PayloadId>().map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid pending publication name",
            )
        })?;

        let stat = optional_stat(store, name)?
            .ok_or_else(|| io::Error::other("Pending publication disappeared"))?;

        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || stat.st_uid != geteuid().as_raw()
            || stat.st_mode & 0o7777 != 0o600
            || !(1..=2).contains(&stat.st_nlink)
        {
            return Err(denied("Invalid pending observation entry"));
        }

        let size = u64::try_from(stat.st_size)
            .map_err(|_| io::Error::other("Invalid pending publication length"))?;

        bytes = bytes
            .checked_add(size)
            .ok_or_else(|| io::Error::other("Pending observation size overflow"))?;

        publications = publications
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Pending observation count overflow"))?;
    }

    Ok((bytes, publications))
}

/// Best-effort diagnostic: failure to write stderr
/// must not invalidate an otherwise valid publication.
fn retention_diagnostic(message: impl std::fmt::Display) {
    use std::io::Write;

    let _ = writeln!(
        std::io::stderr().lock(),
        "catcopy: observation retention: {message}",
    );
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
    /// Prepare one history reference for an eligible
    /// clipboard publication. Caller holds the lock.
    ///
    /// An unavailable retention budget is not a
    /// clipboard publication failure.
    pub(crate) fn prepare_observation_locked(&self, entry: &str, file: &File) {
        if entry != CLIPBOARD {
            return;
        }

        if let Err(error) = self.try_prepare_observation_locked(file) {
            retention_diagnostic(error);
        }
    }

    fn try_prepare_observation_locked(&self, file: &File) -> io::Result<()> {
        let Some(policy) = retention_policy(self)? else {
            return Ok(());
        };

        let (bytes, publications) = pending_usage(self)?;

        let size = file.metadata()?.len();

        let fits_bytes = bytes
            .checked_add(size)
            .is_some_and(|total| total <= policy.maximum_bytes);

        if !fits_bytes || publications >= policy.maximum_publications {
            return Err(io::Error::other(
                "Pending budget exhausted; new publication not retained",
            ));
        }

        // Reopen the completed staging inode read-only.
        // The original staging descriptor may be write-only.
        let descriptor = openat(
            self,
            STAGING,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let snapshot = Self::decode_selection_snapshot(File::from(descriptor))?;

        prepare_chronology(self, snapshot.id())?;

        if let Err(error) = rustix::fs::linkat(self, STAGING, self, PREPARED, AtFlags::empty()) {
            let _ = unlink_optional(self, TIME_PREPARED);

            return Err(error.into());
        }

        Ok(())
    }

    /// Abort a failed selection replacement.
    pub(crate) fn abort_observation_locked(&self) -> io::Result<()> {
        unlink_optional(self, PREPARED)?;
        unlink_optional(self, TIME_PREPARED)
    }

    /// Selection replacement has already committed.
    ///
    /// If promotion fails, preserve the preparation
    /// for recovery before the next mutation.
    pub(crate) fn finish_observation_locked(&self) {
        if let Err(error) = self.recover_observations_locked() {
            retention_diagnostic(format_args!(
                "Publication committed; recovery required: {error}",
            ));
        }
    }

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

                promote_chronology(self, snapshot.id())?;

                renameat(self, PREPARED, self, destination.as_str())?;
            } else {
                // An uncommitted preparation is
                // never eligible historical evidence.
                unlink_optional(self, PREPARED)?;
            }
        }

        unlink_optional(self, TIME_PREPARED)?;
        unlink_optional(self, SEQUENCE_STAGING)?;
        unlink_optional(self, STAGING)?;

        Ok(())
    }
}

/// Open pending evidence while holding the selection
/// mutation lock.
///
/// A second link is permitted only when the current
/// clipboard references this exact retained inode.
fn open_pending_locked(
    store: &StoreDirectory,
    id: PayloadId,
) -> io::Result<crate::SelectionSnapshot> {
    let entry = pending_entry(id);

    let descriptor = openat(
        store,
        entry.as_str(),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?;

    let stat = fstat(&descriptor)?;

    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_uid != geteuid().as_raw()
        || stat.st_mode & 0o7777 != 0o600
        || !(1..=2).contains(&stat.st_nlink)
    {
        return Err(denied("Invalid pending observation inode"));
    }

    let current_matches =
        optional_stat(store, CLIPBOARD)?.is_some_and(|other| same_inode(&stat, &other));

    let explained_links = 1 + if current_matches { 1 } else { 0 };

    if stat.st_nlink != explained_links {
        return Err(denied("Unexplained pending observation links"));
    }

    StoreDirectory::decode_selection_snapshot(File::from(descriptor))?.require_id(id)
}

impl StoreDirectory {
    /// Enumerate retained publication identities.
    ///
    /// The returned identities form a namespace
    /// snapshot, not an exclusive delivery claim.
    ///
    /// Sequenced observations are returned in original
    /// publication order. Legacy identities are unordered.
    pub fn pending_observations(&self) -> io::Result<Vec<PayloadId>> {
        use std::os::fd::{AsFd, AsRawFd};

        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        let directory = format!("/proc/self/fd/{}", self.as_fd().as_raw_fd(),);

        let mut identities = Vec::new();

        for item in std::fs::read_dir(directory)? {
            let item = item?;
            let name = item.file_name();

            let Some(name) = name.to_str() else {
                continue;
            };

            let Some(identity) = name.strip_prefix(PENDING) else {
                continue;
            };

            let id = identity.parse::<PayloadId>().map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid pending publication name",
                )
            })?;

            // Do not advertise malformed evidence
            // as an available publication.
            open_pending_locked(self, id)?;

            let chronology = read_chronology(self, &time_entry(id), id)?;

            identities.push((id, chronology));
        }

        // Legacy observations have no known sequence.
        // Order them deterministically before sequenced
        // observations, without inventing timestamps.
        identities.sort_unstable_by_key(|(id, chronology)| {
            (chronology.map(|value| value.sequence), id.to_string())
        });

        Ok(identities.into_iter().map(|(id, _)| id).collect())
    }

    /// Acquire a retained publication independently
    /// of the current selection.
    ///
    /// The returned descriptor remains valid after
    /// replacement, clearing or acknowledgement.
    pub fn open_pending_observation(&self, id: PayloadId) -> io::Result<crate::SelectionSnapshot> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        open_pending_locked(self, id)
    }

    /// Obtain the original chronology and retained
    /// snapshot within one namespace validation boundary.
    pub fn inspect_pending_observation(
        &self,
        id: PayloadId,
    ) -> io::Result<(crate::SelectionSnapshot, Option<ObservationChronology>)> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        let snapshot = open_pending_locked(self, id)?;

        let chronology = read_chronology(self, &time_entry(id), id)?;

        Ok((snapshot, chronology))
    }

    /// Release pending delivery evidence.
    ///
    /// The caller must establish successful canonical
    /// ingestion before acknowledging an observation.
    ///
    /// Returns true if evidence was removed, false
    /// if it had already been acknowledged or was absent.
    pub fn acknowledge_observation(&self, id: PayloadId) -> io::Result<bool> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        let entry = pending_entry(id);

        if optional_stat(self, &entry)?.is_none() {
            // Recover an interrupted metadata cleanup
            // after successful evidence removal.
            unlink_optional(self, &time_entry(id))?;

            return Ok(false);
        }

        // Refuse to acknowledge corrupt, substituted
        // or incorrectly identified evidence.
        open_pending_locked(self, id)?;

        read_chronology(self, &time_entry(id), id)?;

        unlinkat(self, entry.as_str(), AtFlags::empty())?;

        // Evidence removal is the acknowledgement
        // boundary. A metadata cleanup failure does
        // not restore the pending payload.
        unlink_optional(self, &time_entry(id))?;

        Ok(true)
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

    fn enable_policy(root: &std::path::Path, bytes: u64, publications: u64) {
        let path = root.join(POLICY);

        fs::write(&path, format!("CCOR1 {bytes} {publications}\n")).unwrap();

        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn enabled_publication_retains_exact_inode() {
        let (directory, store, old) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        assert!(!root.join(pending_entry(old)).exists());

        let publication = store
            .copy_selection(
                "clipboard",
                &b"retained native copy"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        assert_pending(root, publication.id);

        let current = fs::metadata(root.join(CLIPBOARD)).unwrap();

        let retained = fs::metadata(root.join(pending_entry(publication.id))).unwrap();

        assert_eq!(current.ino(), retained.ino());
        assert_eq!(current.dev(), retained.dev());
        assert_eq!(current.nlink(), 2);

        let mut output = Vec::new();

        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .paste(None, &mut output)
            .unwrap();

        assert_eq!(output, b"retained native copy");
    }

    #[test]
    fn rapid_actual_publications_are_retained() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        let mut expected = Vec::new();

        for number in 0..128 {
            let bytes = format!("publication {number}").into_bytes();

            let publication = store
                .copy_selection("clipboard", bytes.as_slice(), PayloadKind::Bytes)
                .unwrap();

            expected.push((publication.id, bytes));
        }

        store.clear_selection("clipboard").unwrap();

        let (_, count) = pending_usage(&store).unwrap();

        assert_eq!(count, 128);

        for (id, bytes) in expected {
            let file = store.open_payload_file(&pending_entry(id), true).unwrap();

            let snapshot = StoreDirectory::decode_selection_snapshot(file).unwrap();

            assert_eq!(snapshot.id(), id);

            let mut output = Vec::new();

            snapshot.paste(None, &mut output).unwrap();

            assert_eq!(output, bytes);
        }
    }

    #[test]
    fn publication_count_budget_preserves_clipboard() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 1);

        let first = store
            .copy_selection("clipboard", &b"first"[..], PayloadKind::Bytes)
            .unwrap();

        let second = store
            .copy_selection("clipboard", &b"second"[..], PayloadKind::Bytes)
            .unwrap();

        assert_pending(root, first.id);

        assert!(!root.join(pending_entry(second.id)).exists());

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            second.id,
        );

        assert_eq!(pending_usage(&store).unwrap().1, 1,);
    }

    #[test]
    fn byte_budget_does_not_limit_clipboard_payload() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1, 128);

        let bytes = vec![42_u8; 65536];

        let publication = store
            .copy_selection("clipboard", bytes.as_slice(), PayloadKind::Bytes)
            .unwrap();

        assert!(!root.join(pending_entry(publication.id)).exists());

        let mut output = Vec::new();

        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .paste(None, &mut output)
            .unwrap();

        assert_eq!(output, bytes);
    }

    #[test]
    fn disabled_policy_does_not_retain_publication() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        let publication = store
            .copy_selection("clipboard", &b"ordinary copy"[..], PayloadKind::Bytes)
            .unwrap();

        assert!(!root.join(pending_entry(publication.id)).exists());
    }

    #[test]
    fn internal_selection_excluded_with_retention_enabled() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        let publication = store
            .copy_selection(
                "internal",
                &b"independent internal content"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        assert!(!root.join(pending_entry(publication.id)).exists());

        assert_eq!(pending_usage(&store).unwrap().1, 0,);
    }

    #[test]
    fn accepted_bundle_retained_declined_bundle_excluded() {
        let (directory, store, previous) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        let accepted = store
            .copy_bundle_if(
                "clipboard",
                Some(previous),
                vec![
                    ("text/plain".parse().unwrap(), &b"plain"[..]),
                    ("text/html".parse().unwrap(), &b"<b>plain</b>"[..]),
                ],
            )
            .unwrap()
            .unwrap();

        assert_pending(root, accepted.id);

        let declined = store
            .copy_bundle_if(
                "clipboard",
                Some(previous),
                vec![("text/plain".parse().unwrap(), &b"stale publication"[..])],
            )
            .unwrap();

        assert!(declined.is_none());

        assert_eq!(pending_usage(&store).unwrap().1, 1,);

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(snapshot.id(), accepted.id);
        assert_eq!(snapshot.media_types().len(), 2);
    }

    #[test]
    fn removing_policy_preserves_existing_pending_evidence() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        let first = store
            .copy_selection("clipboard", &b"retained"[..], PayloadKind::Bytes)
            .unwrap();

        fs::remove_file(root.join(POLICY)).unwrap();

        let second = store
            .copy_selection("clipboard", &b"not retained"[..], PayloadKind::Bytes)
            .unwrap();

        assert_pending(root, first.id);

        assert!(!root.join(pending_entry(second.id)).exists());

        assert_eq!(pending_usage(&store).unwrap().1, 1,);
    }

    #[test]
    fn malformed_policy_does_not_disable_clipboard() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        enable_policy(root, 1_048_576, 128);

        fs::write(root.join(POLICY), b"invalid policy").unwrap();

        let publication = store
            .copy_selection("clipboard", &b"still operational"[..], PayloadKind::Bytes)
            .unwrap();

        assert!(!root.join(pending_entry(publication.id)).exists());

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            publication.id,
        );
    }

    #[test]
    fn pending_retrieval_independent_of_current_clipboard() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 128);

        let first = store
            .copy_selection(
                "clipboard",
                &b"first retained publication"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        let second = store
            .copy_selection(
                "clipboard",
                &b"second retained publication"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        let pending = store.pending_observations().unwrap();

        assert_eq!(pending.len(), 2);
        assert!(pending.contains(&first.id));
        assert!(pending.contains(&second.id));

        let mut output = Vec::new();

        store
            .open_pending_observation(first.id)
            .unwrap()
            .paste(None, &mut output)
            .unwrap();

        assert_eq!(output, b"first retained publication",);

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            second.id,
        );
    }

    #[test]
    fn acknowledgement_preserves_current_selection() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 128);

        let publication = store
            .copy_selection(
                "clipboard",
                &b"current retained publication"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        assert!(store.acknowledge_observation(publication.id,).unwrap());

        assert!(!store.acknowledge_observation(publication.id,).unwrap());

        assert!(store.pending_observations().unwrap().is_empty());

        assert_eq!(
            store.open_selection_snapshot("clipboard").unwrap().id(),
            publication.id,
        );

        assert_eq!(
            fs::metadata(directory.path().join(CLIPBOARD))
                .unwrap()
                .nlink(),
            1,
        );
    }

    #[test]
    fn opened_pending_reader_survives_acknowledgement() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 128);

        let publication = store
            .copy_selection(
                "clipboard",
                &b"retained reader fixture"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        let snapshot = store.open_pending_observation(publication.id).unwrap();

        store.clear_selection("clipboard").unwrap();

        assert!(store.acknowledge_observation(publication.id,).unwrap());

        assert!(store.open_pending_observation(publication.id,).is_err());

        let mut output = Vec::new();

        snapshot.paste(None, &mut output).unwrap();

        assert_eq!(output, b"retained reader fixture",);
    }

    #[test]
    fn enumeration_recovers_committed_preparation() {
        let (directory, store, id) = fixture();

        prepare_committed(directory.path());

        assert_eq!(store.pending_observations().unwrap(), vec![id],);

        assert_pending(directory.path(), id);
    }

    #[test]
    fn pending_bundle_preserves_representations() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 128);

        let bundle = store
            .copy_bundle(
                "clipboard",
                vec![
                    ("text/plain".parse().unwrap(), &b"plain fixture"[..]),
                    ("text/html".parse().unwrap(), &b"<b>fixture</b>"[..]),
                ],
            )
            .unwrap();

        store.clear_selection("clipboard").unwrap();

        let snapshot = store.open_pending_observation(bundle.id).unwrap();

        assert_eq!(snapshot.media_types().len(), 2,);

        let requested = "text/html".parse().unwrap();

        let mut output = Vec::new();

        snapshot.paste(Some(&requested), &mut output).unwrap();

        assert_eq!(output, b"<b>fixture</b>",);
    }

    #[test]
    fn acknowledgement_releases_retention_budget() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 1);

        let first = store
            .copy_selection("clipboard", &b"first"[..], PayloadKind::Bytes)
            .unwrap();

        store.acknowledge_observation(first.id).unwrap();

        let second = store
            .copy_selection("clipboard", &b"second"[..], PayloadKind::Bytes)
            .unwrap();

        assert_eq!(store.pending_observations().unwrap(), vec![second.id],);
    }

    #[test]
    fn pending_identity_substitution_is_rejected() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        let other = PayloadId::generate().unwrap();

        assert_ne!(other, id);

        fs::copy(root.join(CLIPBOARD), root.join(pending_entry(other))).unwrap();

        assert!(store.open_pending_observation(other).is_err());

        assert!(store.acknowledge_observation(other).is_err());

        assert!(store.pending_observations().is_err());

        assert!(root.join(pending_entry(other)).exists());
    }

    #[test]
    fn pending_symlink_is_rejected_and_preserved() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        symlink(root.join(CLIPBOARD), root.join(pending_entry(id))).unwrap();

        assert!(store.open_pending_observation(id).is_err());

        assert!(store.acknowledge_observation(id).is_err());

        assert!(
            fs::symlink_metadata(root.join(pending_entry(id)),)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    #[test]
    fn unexplained_pending_hard_link_is_rejected() {
        let (directory, store, id) = fixture();
        let root = directory.path();

        fs::copy(root.join(CLIPBOARD), root.join(pending_entry(id))).unwrap();

        fs::hard_link(root.join(pending_entry(id)), root.join("unexpected-link")).unwrap();

        assert!(store.open_pending_observation(id).is_err());

        assert!(store.acknowledge_observation(id).is_err());
    }

    #[test]
    fn concurrent_acknowledgements_have_one_removal() {
        let (directory, store, _) = fixture();

        enable_policy(directory.path(), 1_048_576, 128);

        let publication = store
            .copy_selection(
                "clipboard",
                &b"concurrent acknowledgement"[..],
                PayloadKind::Bytes,
            )
            .unwrap();

        let id = publication.id;

        let removed = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| store.acknowledge_observation(id).unwrap()))
                .collect();

            handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .filter(|removed| *removed)
                .count()
        });

        assert_eq!(removed, 1);

        assert!(store.pending_observations().unwrap().is_empty());

        assert_eq!(store.open_selection_snapshot("clipboard").unwrap().id(), id,);
    }

    #[test]
    fn ordinary_single_link_validation_preserved() {
        let (directory, store, _) = fixture();
        let root = directory.path();

        fs::hard_link(root.join(CLIPBOARD), root.join("unrelated")).unwrap();

        assert!(store.open_selection_snapshot("clipboard").is_err());
    }
}
