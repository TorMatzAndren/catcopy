//! Asynchronous acquisition of external X11 clipboard
//! representations into native CatCopy storage.
//!
//! Acquisition never claims conventional ownership.
//! Prepared content remains private until conditional
//! native publication succeeds.

use crate::Result;

use catcopy_core::{MediaType, PayloadId, inspect_stream};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use rustix::fs::{Mode, OFlags, fchmod, openat};

use std::collections::{BTreeSet, VecDeque};
use std::fs::File;
use std::io::{self, Seek, SeekFrom, Write};
use std::time::{Duration, Instant};

use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{self, Atom, AtomEnum, ConnectionExt as _, EventMask, Window, WindowClass},
    },
    rust_connection::RustConnection,
};

const INACTIVITY: Duration = Duration::from_secs(30);

// X11 GetProperty lengths are measured in
// units of four bytes.
const READ_WORDS: u32 = 16 * 1024;

#[derive(Clone)]
struct Target {
    atom: Atom,
    media: MediaType,
}

enum Phase {
    Targets,
    Direct(Target),
    Incremental {
        target: Target,
        file: File,
        kind: Option<Atom>,
        received: u64,
        lower_bound: u64,
    },
}

/// Provenance of one successfully acquired
/// graphical clipboard publication.
struct Provenance {
    owner: Window,
    manager: Window,
    timestamp: u32,
    id: PayloadId,
}

struct Capture {
    owner: Window,
    window: Window,
    expected: Option<PayloadId>,
    timestamp: u32,
    manager: Window,
    persistence_candidate: bool,
    history: HistoryPolicy,
    phase: Phase,
    remaining: VecDeque<Target>,
    completed: Vec<(MediaType, File)>,
    deadline: Instant,
}

pub struct Acquisition {
    root: Window,
    visual: u32,
    clipboard: Atom,
    targets: Atom,
    incr: Atom,
    property: Atom,
    utf8: Atom,
    manager_selection: Atom,
    provenance: Option<Provenance>,
    active: Option<Capture>,
    imported: Option<PayloadId>,
}

fn current_id(store: &StoreDirectory) -> io::Result<Option<PayloadId>> {
    match store.open_selection_snapshot("clipboard") {
        Ok(snapshot) => Ok(Some(snapshot.id())),

        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),

        Err(error) => Err(error),
    }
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

impl Acquisition {
    pub fn new(
        connection: &RustConnection,
        root: Window,
        visual: u32,
        clipboard: Atom,
    ) -> Result<Self> {
        let atom = |name: &[u8]| -> Result<Atom> {
            Ok(connection.intern_atom(false, name)?.reply()?.atom)
        };

        Ok(Self {
            root,
            visual,
            clipboard,
            targets: atom(b"TARGETS")?,
            incr: atom(b"INCR")?,
            property: atom(b"_CATCOPY_ACQUISITION")?,
            utf8: atom(b"UTF8_STRING")?,
            manager_selection: atom(b"CLIPBOARD_MANAGER")?,
            provenance: None,
            active: None,
            imported: None,
        })
    }

    fn owner(&self, connection: &RustConnection) -> Result<Window> {
        Ok(connection
            .get_selection_owner(self.clipboard)?
            .reply()?
            .owner)
    }

    fn manager(&self, connection: &RustConnection) -> Result<Window> {
        Ok(connection
            .get_selection_owner(self.manager_selection)?
            .reply()?
            .owner)
    }

    fn release(connection: &RustConnection, window: Window) {
        if let Ok(cookie) = connection.destroy_window(window) {
            let _ = cookie.check();
        }
    }

    pub fn cancel(&mut self, connection: &RustConnection) {
        if let Some(capture) = self.active.take() {
            Self::release(connection, capture.window);
        }
    }

    pub fn start(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        owner: Window,
        timestamp: u32,
    ) -> Result<()> {
        self.cancel(connection);

        if owner == x11rb::NONE {
            return Ok(());
        }

        if self.owner(connection)? != owner {
            return Ok(());
        }

        let expected = current_id(store)?;

        let manager = self.manager(connection)?;

        // Consume provenance when beginning a new
        // acquisition. A failed or superseded capture
        // must not authorize later suppression.
        let previous = self.provenance.take();

        let persistence_candidate = previous.is_some_and(|previous| {
            manager != x11rb::NONE
                && owner == manager
                && previous.manager == manager
                && previous.owner != manager
                && timestamp != x11rb::CURRENT_TIME
                && previous.timestamp == timestamp
                && expected == Some(previous.id)
        });

        let window = connection.generate_id()?;

        connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                self.root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                self.visual,
                &xproto::CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?
            .check()?;

        self.active = Some(Capture {
            owner,
            window,
            expected,
            timestamp,
            manager,
            persistence_candidate,
            history: if timestamp == x11rb::CURRENT_TIME {
                HistoryPolicy::Exclude
            } else {
                HistoryPolicy::Configured
            },
            phase: Phase::Targets,
            remaining: VecDeque::new(),
            completed: Vec::new(),
            deadline: Instant::now() + INACTIVITY,
        });

        let result = connection
            .convert_selection(
                window,
                self.clipboard,
                self.targets,
                self.property,
                timestamp,
            )?
            .check();

        if let Err(error) = result {
            self.cancel(connection);

            return Err(error.into());
        }

        connection.flush()?;

        Ok(())
    }

    /// Returns true when the current native selection
    /// originates from our own graphical acquisition.
    ///
    /// Retain the identity across repeated notifications.
    /// Only a different native state invalidates it.
    pub fn native_changed(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
    ) -> Result<bool> {
        let actual = current_id(store)?;

        if actual.is_some() && actual == self.imported {
            return Ok(true);
        }

        self.imported = None;
        self.provenance = None;

        self.cancel(connection);

        Ok(false)
    }

    fn discover(
        &self,
        connection: &RustConnection,
        atoms: Vec<Atom>,
        history: &mut HistoryPolicy,
    ) -> Result<VecDeque<Target>> {
        let mut candidates = Vec::new();

        for atom in atoms {
            let reply = connection.get_atom_name(atom)?.reply()?;

            if crate::privacy::is_hint(&reply.name) {
                *history = HistoryPolicy::Exclude;
                continue;
            }

            let Ok(name) = std::str::from_utf8(&reply.name) else {
                continue;
            };

            let (priority, declaration) = if atom == self.utf8 {
                (0, "text/plain;charset=utf-8")
            } else if name == "text/uri-list" {
                (1, name)
            } else if name == "text/plain" {
                (2, name)
            } else if name.starts_with("text/plain;") {
                (3, name)
            } else {
                (4, name)
            };

            // Non-MIME protocol targets such as
            // TARGETS, TIMESTAMP, MULTIPLE, SAVE_TARGETS
            // and legacy STRING are not payloads.
            let Ok(media) = declaration.parse::<MediaType>() else {
                continue;
            };

            candidates.push((priority, Target { atom, media }));
        }

        candidates.sort_by_key(|(priority, _)| *priority);

        let mut seen = BTreeSet::new();

        Ok(candidates
            .into_iter()
            .filter_map(|(_, target)| {
                seen.insert(target.media.as_str().to_owned())
                    .then_some(target)
            })
            .collect())
    }

    /// Compare complete representations without
    /// retaining payload contents in process memory.
    ///
    /// Preserve representation order because it
    /// also determines the native default.
    fn persistence_matches(store: &StoreDirectory, capture: &mut Capture) -> Result<bool> {
        let Some(expected) = capture.expected else {
            return Ok(false);
        };

        let snapshot = match store.open_selection_snapshot("clipboard") {
            Ok(snapshot) => snapshot,

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(false);
            }

            Err(error) => return Err(error.into()),
        };

        if snapshot.id() != expected {
            return Ok(false);
        }

        if capture.history == HistoryPolicy::Exclude
            && snapshot.history_policy()? != HistoryPolicy::Exclude
        {
            return Ok(false);
        }

        let metadata = snapshot.metadata();

        if metadata.representations.len() != capture.completed.len() {
            return Ok(false);
        }

        for ((media, file), retained) in capture
            .completed
            .iter_mut()
            .zip(metadata.representations.iter())
        {
            if media.as_str() != retained.media_type {
                return Ok(false);
            }

            file.seek(SeekFrom::Start(0))?;

            let integrity = inspect_stream(&mut *file)?;

            // Leave the representation ready for
            // ordinary publication if comparison
            // fails later.
            file.seek(SeekFrom::Start(0))?;

            if integrity != retained.integrity {
                return Ok(false);
            }
        }

        Ok(true)
    }

    fn next(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        mut capture: Capture,
    ) -> Result<()> {
        if self.owner(connection)? != capture.owner {
            Self::release(connection, capture.window);

            return Ok(());
        }

        if let Some(target) = capture.remaining.pop_front() {
            let atom = target.atom;

            capture.phase = Phase::Direct(target);
            capture.deadline = Instant::now() + INACTIVITY;

            let window = capture.window;
            let timestamp = capture.timestamp;

            self.active = Some(capture);

            connection.delete_property(window, self.property)?.check()?;

            connection
                .convert_selection(window, self.clipboard, atom, self.property, timestamp)?
                .check()?;

            connection.flush()?;

            return Ok(());
        }

        Self::release(connection, capture.window);

        if capture.completed.is_empty() {
            return Ok(());
        }

        if capture.persistence_candidate
            && Self::persistence_matches(store, &mut capture)?
            && self.owner(connection)? == capture.owner
            && self.manager(connection)? == capture.manager
            && current_id(store)? == capture.expected
        {
            let id = capture.expected.ok_or("Missing persistence identity")?;

            self.imported = Some(id);

            self.provenance = Some(Provenance {
                owner: capture.owner,
                manager: capture.manager,
                timestamp: capture.timestamp,
                id,
            });

            crate::emit(format_args!("persistence retained {id}"))?;

            return Ok(());
        }

        // Clipboard-manager ownership is not sufficient
        // evidence of a deliberate new user publication.
        // Managers may discard privacy indications.
        //
        // A verified persistence handoff was already
        // handled above without creating a publication.
        let current_manager = self.manager(connection)?;

        if capture.owner == capture.manager || capture.owner == current_manager {
            capture.history = HistoryPolicy::Exclude;
        }

        // Revalidate ownership after comparison.
        // Conditional publication protects the
        // native commit boundary independently.
        if self.owner(connection)? != capture.owner {
            return Ok(());
        }

        if let Some(index) = store.copy_bundle_if_with_history(
            "clipboard",
            capture.expected,
            capture.completed,
            capture.history,
        )? {
            self.imported = Some(index.id);

            self.provenance = Some(Provenance {
                owner: capture.owner,
                manager: capture.manager,
                timestamp: capture.timestamp,
                id: index.id,
            });

            crate::emit(format_args!("imported {}", index.id,))?;
        } else {
            crate::emit("import declined")?;
        }

        Ok(())
    }

    fn read_bytes(
        &self,
        connection: &RustConnection,
        window: Window,
        file: &mut File,
    ) -> Result<(Atom, u64)> {
        let mut offset = 0_u32;
        let mut total = 0_u64;
        let mut kind = None;

        loop {
            let reply = connection
                .get_property(
                    false,
                    window,
                    self.property,
                    AtomEnum::ANY,
                    offset,
                    READ_WORDS,
                )?
                .reply()?;

            if reply.format != 8 || reply.type_ == x11rb::NONE || reply.type_ == self.incr {
                return Err("Invalid X11 representation property".into());
            }

            if kind.is_some_and(|kind| kind != reply.type_) {
                return Err("X11 property type changed".into());
            }

            kind = Some(reply.type_);

            file.write_all(&reply.value)?;

            total = total
                .checked_add(reply.value.len() as u64)
                .ok_or_else(|| io::Error::other("X11 representation size overflow"))?;

            if reply.bytes_after == 0 {
                connection.delete_property(window, self.property)?.check()?;

                connection.flush()?;

                return Ok((reply.type_, total));
            }

            if reply.value.is_empty() || reply.value.len() % 4 != 0 {
                return Err("Invalid X11 property continuation".into());
            }

            offset = offset
                .checked_add((reply.value.len() / 4) as u32)
                .ok_or_else(|| io::Error::other("X11 property offset overflow"))?;
        }
    }

    fn selection_notify(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        event: xproto::SelectionNotifyEvent,
    ) -> Result<()> {
        let Some(active) = self.active.as_ref() else {
            return Ok(());
        };

        if event.requestor != active.window || event.selection != self.clipboard {
            return Ok(());
        }

        let expected_target = match &active.phase {
            Phase::Targets => self.targets,

            Phase::Direct(target) => target.atom,

            Phase::Incremental { .. } => {
                return Ok(());
            }
        };

        if event.target != expected_target {
            return Ok(());
        }

        let mut capture = self.active.take().unwrap();

        let window = capture.window;

        let result = (|| -> Result<()> {
            if self.owner(connection)? != capture.owner {
                Self::release(connection, window);

                return Ok(());
            }

            if event.property == x11rb::NONE {
                if matches!(capture.phase, Phase::Targets,) {
                    capture.history = HistoryPolicy::Exclude;

                    capture.remaining = VecDeque::from([Target {
                        atom: self.utf8,
                        media: "text/plain;charset=utf-8".parse()?,
                    }]);
                }

                return self.next(connection, store, capture);
            }

            if event.property != self.property {
                return Err("Unexpected acquisition property".into());
            }

            match capture.phase {
                Phase::Targets => {
                    let reply = connection
                        .get_property(false, window, self.property, AtomEnum::ATOM, 0, READ_WORDS)?
                        .reply()?;

                    if reply.format != 32 || reply.bytes_after != 0 {
                        return Err("Unsupported TARGETS response".into());
                    }

                    let atoms = reply
                        .value32()
                        .ok_or("Invalid TARGETS representation")?
                        .collect();

                    capture.remaining = self.discover(connection, atoms, &mut capture.history)?;

                    self.next(connection, store, capture)
                }

                Phase::Direct(ref target) => {
                    let target = target.clone();

                    let header = connection
                        .get_property(false, window, self.property, AtomEnum::ANY, 0, 1)?
                        .reply()?;

                    let mut file = anonymous(store)?;

                    if header.type_ == self.incr {
                        if header.format != 32 || header.value_len > 1 || header.bytes_after != 0 {
                            return Err(format!(
        "Invalid INCR announcement: format={} value_len={} bytes_after={} raw_value_bytes={} type={} expected_type={}",
        header.format,
        header.value_len,
        header.bytes_after,
        header.value.len(),
        header.type_,
        self.incr,
    ).into());
                        }

                        // Standard INCR announcements contain a
                        // 32-bit lower bound. xclip 0.13 also
                        // emits an empty announcement.
                        //
                        // Empty means no declared lower bound.
                        // Completion still requires a correctly
                        // typed zero-length terminal property.
                        let lower_bound = if header.value_len == 0 {
                            0
                        } else {
                            header
                                .value32()
                                .and_then(|mut values| values.next())
                                .ok_or("Missing INCR size")? as u64
                        };

                        capture.phase = Phase::Incremental {
                            target,
                            file,
                            kind: None,
                            received: 0,
                            lower_bound,
                        };

                        capture.deadline = Instant::now() + INACTIVITY;

                        self.active = Some(capture);

                        connection.delete_property(window, self.property)?.check()?;

                        connection.flush()?;

                        return Ok(());
                    }

                    let (kind, _) = self.read_bytes(connection, window, &mut file)?;

                    if kind != target.atom {
                        return Err("Unexpected representation type".into());
                    }

                    file.seek(SeekFrom::Start(0))?;

                    capture.completed.push((target.media, file));

                    self.next(connection, store, capture)
                }

                Phase::Incremental { .. } => {
                    unreachable!()
                }
            }
        })();

        if result.is_err() {
            if self
                .active
                .as_ref()
                .is_some_and(|active| active.window == window)
            {
                self.cancel(connection);
            } else {
                Self::release(connection, window);
            }
        }

        result
    }

    fn property_notify(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        event: xproto::PropertyNotifyEvent,
    ) -> Result<()> {
        let Some(active) = self.active.as_ref() else {
            return Ok(());
        };

        if event.window != active.window
            || event.atom != self.property
            || event.state != xproto::Property::NEW_VALUE
            || !matches!(active.phase, Phase::Incremental { .. },)
        {
            return Ok(());
        }

        let mut capture = self.active.take().unwrap();

        let window = capture.window;

        let result = (|| -> Result<()> {
            if self.owner(connection)? != capture.owner {
                Self::release(connection, window);

                return Ok(());
            }

            let Phase::Incremental {
                target,
                file,
                kind,
                received,
                lower_bound,
            } = &mut capture.phase
            else {
                unreachable!()
            };

            let (actual, count) = self.read_bytes(connection, window, file)?;

            if actual != target.atom || kind.is_some_and(|kind| kind != actual) {
                return Err("Unexpected INCR chunk type".into());
            }

            *kind = Some(actual);

            *received = received
                .checked_add(count)
                .ok_or_else(|| io::Error::other("INCR size overflow"))?;

            if count == 0 {
                if *received < *lower_bound {
                    return Err("Incomplete INCR representation".into());
                }

                let Phase::Incremental {
                    target, mut file, ..
                } = capture.phase
                else {
                    unreachable!()
                };

                file.seek(SeekFrom::Start(0))?;

                capture.completed.push((target.media, file));

                capture.phase = Phase::Targets;

                return self.next(connection, store, capture);
            }

            capture.deadline = Instant::now() + INACTIVITY;

            self.active = Some(capture);

            Ok(())
        })();

        if result.is_err() {
            if self
                .active
                .as_ref()
                .is_some_and(|active| active.window == window)
            {
                self.cancel(connection);
            } else {
                Self::release(connection, window);
            }
        }

        result
    }

    pub fn handle(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        event: &Event,
    ) -> Result<()> {
        match event {
            Event::XfixesSelectionNotify(event) if event.selection == self.clipboard => {
                self.start(connection, store, event.owner, event.selection_timestamp)
            }

            Event::SelectionNotify(event) => self.selection_notify(connection, store, *event),

            Event::PropertyNotify(event) => self.property_notify(connection, store, *event),

            _ => Ok(()),
        }
    }

    /// Absolute deadline for unified event arbitration.
    pub fn deadline(&self) -> Option<Instant> {
        self.active.as_ref().map(|capture| capture.deadline)
    }

    pub fn expire(&mut self, connection: &RustConnection) {
        if self
            .active
            .as_ref()
            .is_some_and(|capture| capture.deadline <= Instant::now())
        {
            self.cancel(connection);
        }
    }
}
