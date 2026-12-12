//! Outgoing X11 incremental clipboard transfers.
//!
//! Each transfer retains its original representation.
//! Positional reads avoid shared descriptor offsets.
//! Deadlines exist only while transfers are active.

use crate::Result;

use rustix::event::Timespec;

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::time::{Duration, Instant};

use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::xproto::{self, Atom, ConnectionExt as _, EventMask, PropMode, Window},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const INACTIVITY: Duration = Duration::from_secs(30);

const CHUNK_BYTES: usize = 64 * 1024;

type Key = (Window, Atom);

struct Transfer {
    file: File,
    size: u64,
    offset: u64,
    target: Atom,
    deadline: Instant,
}

pub struct Transfers {
    incr: Atom,
    own_window: Window,
    active: BTreeMap<Key, Transfer>,
}

impl Transfers {
    pub fn new(connection: &RustConnection, own_window: Window) -> Result<Self> {
        let incr = connection.intern_atom(false, b"INCR")?.reply()?.atom;

        Ok(Self {
            incr,
            own_window,
            active: BTreeMap::new(),
        })
    }

    pub fn contains(&self, requestor: Window, property: Atom) -> bool {
        self.active.contains_key(&(requestor, property))
    }

    pub fn begin(
        &mut self,
        connection: &RustConnection,
        requestor: Window,
        property: Atom,
        target: Atom,
        representation: (File, u64),
    ) -> Result<bool> {
        let key = (requestor, property);

        if requestor == self.own_window || self.active.contains_key(&key) {
            return Ok(false);
        }

        let (file, size) = representation;

        // Subscribe before announcing INCR, so a fast
        // recipient cannot delete the property before
        // we begin observing its readiness notifications.
        connection
            .change_window_attributes(
                requestor,
                &xproto::ChangeWindowAttributesAux::new()
                    .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
            )?
            .check()?;

        // INCR carries a 32-bit lower bound on size.
        // Saturation is intentional for larger payloads;
        // the actual transfer length remains u64.
        let lower_bound = u32::try_from(size).unwrap_or(u32::MAX);

        let announcement = connection
            .change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                self.incr,
                &[lower_bound],
            )?
            .check();

        if let Err(error) = announcement {
            self.release_watch(connection, requestor);

            return Err(error.into());
        }

        self.active.insert(
            key,
            Transfer {
                file,
                size,
                offset: 0,
                target,
                deadline: Instant::now() + INACTIVITY,
            },
        );

        connection.flush()?;

        Ok(true)
    }

    fn release_watch(&self, connection: &RustConnection, window: Window) {
        if self
            .active
            .keys()
            .any(|(requestor, _)| *requestor == window)
        {
            return;
        }

        // Event masks are connection-specific. This
        // only removes this adapter's subscriptions.
        // A terminated requestor may no longer exist.
        if let Ok(cookie) = connection.change_window_attributes(
            window,
            &xproto::ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
        ) {
            let _ = cookie.check();
        }
    }

    pub fn cancel(&mut self, connection: &RustConnection, requestor: Window, property: Atom) {
        if self.active.remove(&(requestor, property)).is_some() {
            self.release_watch(connection, requestor);
        }
    }

    pub fn destroyed(&mut self, window: Window) {
        self.active.retain(|(requestor, _), _| *requestor != window);
    }

    pub fn property_deleted(
        &mut self,
        connection: &RustConnection,
        window: Window,
        property: Atom,
    ) -> Result<()> {
        let key = (window, property);

        let Some(mut transfer) = self.active.remove(&key) else {
            return Ok(());
        };

        let result = Self::advance(connection, key, &mut transfer);

        match result {
            Ok(true) => {
                transfer.deadline = Instant::now() + INACTIVITY;

                self.active.insert(key, transfer);
            }

            Ok(false) => {
                self.release_watch(connection, window);
            }

            Err(error) => {
                self.release_watch(connection, window);

                return Err(error);
            }
        }

        connection.flush()?;

        Ok(())
    }

    /// Returns true while further chunks remain.
    fn advance(
        connection: &RustConnection,
        (window, property): Key,
        transfer: &mut Transfer,
    ) -> Result<bool> {
        let remaining = transfer.size - transfer.offset;

        if remaining == 0 {
            // ICCCM termination: a zero-length property
            // of the actual representation type.
            connection
                .change_property8(PropMode::REPLACE, window, property, transfer.target, &[])?
                .check()?;

            return Ok(false);
        }

        let maximum = connection
            .maximum_request_bytes()
            .saturating_sub(128)
            .min(CHUNK_BYTES);

        if maximum == 0 {
            return Err("X11 request capacity unavailable".into());
        }

        let count = remaining.min(maximum as u64) as usize;

        let mut buffer = [0_u8; CHUNK_BYTES];

        transfer
            .file
            .read_exact_at(&mut buffer[..count], transfer.offset)?;

        connection
            .change_property8(
                PropMode::REPLACE,
                window,
                property,
                transfer.target,
                &buffer[..count],
            )?
            .check()?;

        transfer.offset = transfer
            .offset
            .checked_add(count as u64)
            .ok_or_else(|| io::Error::other("Incremental transfer offset overflow"))?;

        // Even after the final data chunk, wait for
        // deletion before sending the empty terminator.
        Ok(true)
    }

    pub fn expire(&mut self, connection: &RustConnection) {
        let now = Instant::now();

        let expired: Vec<_> = self
            .active
            .iter()
            .filter_map(|(key, transfer)| (transfer.deadline <= now).then_some(*key))
            .collect();

        for (window, property) in expired {
            self.cancel(connection, window, property);
        }
    }

    pub fn timeout(&self) -> Option<Timespec> {
        let deadline = self
            .active
            .values()
            .map(|transfer| transfer.deadline)
            .min()?;

        let duration = deadline.saturating_duration_since(Instant::now());

        Some(Timespec {
            tv_sec: duration.as_secs() as i64,
            tv_nsec: duration.subsec_nanos() as _,
        })
    }
}
