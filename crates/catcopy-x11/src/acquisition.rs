//! Asynchronous acquisition of external X11 clipboard
//! representations into native CatCopy storage.
//!
//! Acquisition never claims conventional ownership.
//! Prepared content remains private until conditional
//! native publication succeeds.

use crate::Result;

use catcopy_core::{MediaType, PayloadId};
use catcopy_store::StoreDirectory;

use rustix::event::Timespec;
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

struct Capture {
    owner: Window,
    window: Window,
    expected: Option<PayloadId>,
    timestamp: u32,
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

    pub fn native_changed(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
    ) -> Result<()> {
        let actual = current_id(store)?;

        if actual.is_some() && actual == self.imported {
            self.imported = None;

            return Ok(());
        }

        self.imported = None;

        // An intervening observed native mutation
        // invalidates asynchronous acquisition,
        // including an absent-present-absent sequence.
        self.cancel(connection);

        Ok(())
    }

    fn discover(&self, connection: &RustConnection, atoms: Vec<Atom>) -> Result<VecDeque<Target>> {
        let mut candidates = Vec::new();

        for atom in atoms {
            let reply = connection.get_atom_name(atom)?.reply()?;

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

        if let Some(index) =
            store.copy_bundle_if("clipboard", capture.expected, capture.completed)?
        {
            self.imported = Some(index.id);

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

                    capture.remaining = self.discover(connection, atoms)?;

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

    pub fn expire(&mut self, connection: &RustConnection) {
        if self
            .active
            .as_ref()
            .is_some_and(|capture| capture.deadline <= Instant::now())
        {
            self.cancel(connection);
        }
    }

    pub fn timeout(&self) -> Option<Timespec> {
        let duration = self
            .active
            .as_ref()?
            .deadline
            .saturating_duration_since(Instant::now());

        Some(Timespec {
            tv_sec: duration.as_secs() as i64,
            tv_nsec: duration.subsec_nanos() as _,
        })
    }
}
