//! Native clipboard selections.
//!
//! Selections own their payloads directly. Replacement
//! uses atomic namespace operations, not a reference database.

use crate::{HistoryPolicy, PayloadReader, StoreDirectory};

use catcopy_core::MediaType;
use catcopy_core::{PayloadId, PayloadKind, PayloadMetadata};

use rustix::fd::OwnedFd;
use rustix::fs::{
    AtFlags, CWD, FlockOperation, Mode, OFlags, flock, linkat, openat, renameat, unlinkat,
};

use std::io::{self, Read};
use std::os::fd::AsRawFd;

const PREFIX: &str = ".selection-";
const STAGING: &str = ".selection-staging";

pub(crate) fn selection_entry(name: &str) -> io::Result<String> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        || matches!(name, "." | "..")
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid selection name",
        ));
    }

    // Separate actual selection names from the internal
    // fixed staging entry and ordinary publication IDs.
    Ok(format!("{PREFIX}name-{name}"))
}

fn unlink_optional(directory: &StoreDirectory, name: &str) -> io::Result<()> {
    match unlinkat(directory, name, AtFlags::empty()) {
        Ok(()) => Ok(()),
        Err(rustix::io::Errno::NOENT) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

impl StoreDirectory {
    /// Open an independent directory descriptor and lock it.
    ///
    /// Independent open descriptions provide serialization
    /// between threads as well as separate processes.
    pub(crate) fn selection_lock(&self) -> io::Result<OwnedFd> {
        let descriptor = openat(
            self,
            ".",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        flock(&descriptor, FlockOperation::LockExclusive)?;

        Ok(descriptor)
    }

    /// Replace a named selection atomically.
    ///
    /// Transfer and integrity calculation occur before
    /// acquiring the short-lived replacement lock.
    ///
    /// Existing readers retain their original inode.
    pub fn copy_selection(
        &self,
        name: &str,
        source: impl Read,
        kind: PayloadKind,
    ) -> io::Result<PayloadMetadata> {
        self.copy_selection_with_history(name, source, kind, HistoryPolicy::Configured)
    }

    /// Replace a selection with explicitly typed content.
    ///
    /// The media declaration and payload become visible
    /// together through the same atomic replacement.
    pub fn copy_typed_selection(
        &self,
        name: &str,
        source: impl Read,
        kind: PayloadKind,
        media_type: &MediaType,
    ) -> io::Result<PayloadMetadata> {
        self.copy_typed_selection_with_history(
            name,
            source,
            kind,
            media_type,
            HistoryPolicy::Configured,
        )
    }

    /// Publish content with explicit history eligibility.
    pub fn copy_selection_with_history(
        &self,
        name: &str,
        source: impl Read,
        kind: PayloadKind,
        history: HistoryPolicy,
    ) -> io::Result<PayloadMetadata> {
        self.copy_selection_inner(name, source, kind, None, history)
    }

    /// Publish typed content with explicit history eligibility.
    pub fn copy_typed_selection_with_history(
        &self,
        name: &str,
        source: impl Read,
        kind: PayloadKind,
        media_type: &MediaType,
        history: HistoryPolicy,
    ) -> io::Result<PayloadMetadata> {
        self.copy_selection_inner(name, source, kind, Some(media_type), history)
    }

    fn copy_selection_inner(
        &self,
        name: &str,
        source: impl Read,
        kind: PayloadKind,
        media_type: Option<&MediaType>,
        history: HistoryPolicy,
    ) -> io::Result<PayloadMetadata> {
        let entry = selection_entry(name)?;

        let id = PayloadId::generate().map_err(|error| io::Error::other(error.to_string()))?;

        let (file, metadata) = self.stage_typed_payload(source, kind, id, None, media_type)?;

        self.replace_selection_entry(&entry, &file, history)?;

        Ok(metadata)
    }

    /// Publish a completed anonymous selection inode.
    pub(crate) fn replace_selection_entry(
        &self,
        entry: &str,
        file: &std::fs::File,
        history: HistoryPolicy,
    ) -> io::Result<()> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        self.replace_selection_entry_locked(entry, file, history)
    }

    /// Replace only the explicitly expected selection state.
    ///
    /// None means that the selection must be absent.
    /// The identity check and replacement share the same lock.
    pub(crate) fn replace_selection_entry_if(
        &self,
        name: &str,
        entry: &str,
        file: &std::fs::File,
        expected: Option<PayloadId>,
        history: HistoryPolicy,
    ) -> io::Result<bool> {
        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        let actual = match self.open_selection_snapshot_locked(name) {
            Ok(snapshot) => Some(snapshot.id()),

            Err(error) if error.kind() == io::ErrorKind::NotFound => None,

            Err(error) => return Err(error),
        };

        if actual != expected {
            return Ok(false);
        }

        self.replace_selection_entry_locked(entry, file, history)?;

        Ok(true)
    }

    /// Caller must hold the selection replacement lock.
    fn replace_selection_entry_locked(
        &self,
        entry: &str,
        file: &std::fs::File,
        history: HistoryPolicy,
    ) -> io::Result<()> {
        // Establish privacy on the anonymous inode.
        // Failure must precede all namespace publication.
        crate::publication_privacy::prepare(file, history)?;

        // Recover the single bounded namespace entry
        // if a previous publisher died during replacement.
        unlink_optional(self, STAGING)?;

        let descriptor_path = format!("/proc/self/fd/{}", file.as_raw_fd());

        linkat(
            CWD,
            descriptor_path.as_str(),
            self,
            STAGING,
            AtFlags::SYMLINK_FOLLOW,
        )?;

        // Preparation must precede the selection commit.
        if history == HistoryPolicy::Configured {
            self.prepare_observation_locked(entry, file);
        }

        if let Err(error) = renameat(self, STAGING, self, entry) {
            let _ = self.abort_observation_locked();
            let _ = unlink_optional(self, STAGING);

            return Err(error.into());
        }

        // Publication has committed. Promotion must not
        // turn a successful copy into a reported failure.
        self.finish_observation_locked();

        Ok(())
    }

    /// Open the current selection without locking readers.
    ///
    /// Atomic replacement ensures readers obtain either
    /// the complete previous or complete new payload.
    pub fn open_selection(&self, name: &str) -> io::Result<PayloadReader> {
        if name == "clipboard" {
            return match self.open_selection_snapshot(name)? {
                crate::SelectionSnapshot::Single(reader) => Ok(reader),

                crate::SelectionSnapshot::Bundle(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Selection contains a representation bundle",
                )),
            };
        }

        let entry = selection_entry(name)?;

        self.open_entry(&entry, None)
    }

    /// Release a named selection.
    ///
    /// Clearing an absent selection is successful.
    /// Existing readers remain usable.
    pub fn clear_selection(&self, name: &str) -> io::Result<()> {
        let entry = selection_entry(name)?;

        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        unlink_optional(self, entry.as_str())
    }
}

impl StoreDirectory {
    /// Atomically claim and remove a current selection.
    ///
    /// Identity and representation constraints are checked
    /// before removing the selection namespace entry.
    ///
    /// Only one competing consuming reader can claim a
    /// particular publication through this interface.
    ///
    /// The returned snapshot retains its original inode.
    /// No selection lock is held during subsequent streaming.
    ///
    /// Consumption occurs before output delivery. A later
    /// destination failure does not restore the selection.
    pub fn take_selection(
        &self,
        name: &str,
        expected_id: Option<PayloadId>,
        requested: Option<&MediaType>,
    ) -> io::Result<crate::SelectionSnapshot> {
        let entry = selection_entry(name)?;

        let _lock = self.selection_lock()?;

        self.recover_observations_locked()?;

        let snapshot = self.open_selection_snapshot_locked(name)?;

        let snapshot = match expected_id {
            Some(id) => snapshot.require_id(id)?,
            None => snapshot,
        };

        if let Some(requested) = requested
            && !snapshot.media_types().contains(&requested.as_str())
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Requested MIME representation is unavailable",
            ));
        }

        // This is the consumption linearization point.
        // Unlike idempotent clear, a missing entry is
        // not reported as successful consumption.
        unlinkat(self, entry.as_str(), AtFlags::empty())?;

        Ok(snapshot)
    }
}
