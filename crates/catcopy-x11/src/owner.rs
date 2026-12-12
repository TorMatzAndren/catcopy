//! X11 clipboard ownership and direct selection replies.
//!
//! Timestamp acquisition is part of the ordinary
//! event loop, not a nested event-consuming loop.

use crate::{Result, incremental::Transfers, provider::Publication};

use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::io;

use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        Event,
        xproto::{
            self, Atom, AtomEnum, ConnectionExt as _, EventMask, PropMode, SELECTION_NOTIFY_EVENT,
            SelectionNotifyEvent, SelectionRequestEvent, Window,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub struct Owner {
    window: Window,
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    native_privacy: Atom,
    kde_privacy: Atom,
    clock: Atom,

    acquired_at: u32,
    publication: Option<Publication>,
    pending: Option<Publication>,
    clock_pending: bool,
    explicit_clear: bool,
    transfers: Transfers,
}

impl Owner {
    pub fn new(connection: &RustConnection, window: Window, clipboard: Atom) -> Result<Self> {
        let intern = |name: &[u8]| -> Result<Atom> {
            Ok(connection.intern_atom(false, name)?.reply()?.atom)
        };

        connection
            .change_window_attributes(
                window,
                &xproto::ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?
            .check()?;

        Ok(Self {
            window,
            clipboard,
            targets: intern(b"TARGETS")?,
            timestamp: intern(b"TIMESTAMP")?,
            native_privacy: intern(crate::privacy::NATIVE_HINT)?,
            kde_privacy: intern(crate::privacy::KDE_HINT)?,
            clock: intern(b"_CATCOPY_SERVER_TIME")?,

            acquired_at: 0,
            publication: None,
            pending: None,
            clock_pending: false,
            explicit_clear: false,
            transfers: Transfers::new(connection, window)?,
        })
    }

    fn request_clock(&mut self, connection: &RustConnection) -> Result<()> {
        if self.clock_pending {
            return Ok(());
        }

        connection
            .change_property8(
                PropMode::REPLACE,
                self.window,
                self.clock,
                AtomEnum::INTEGER,
                &[0],
            )?
            .check()?;

        self.clock_pending = true;

        connection.flush()?;

        Ok(())
    }

    /// Propagate an observed explicit native clear.
    ///
    /// Merely encountering an absent native selection
    /// at startup must not clear an external clipboard.
    pub fn clear_graphical(&mut self, connection: &RustConnection) -> Result<()> {
        self.pending = None;
        self.explicit_clear = true;

        self.request_clock(connection)
    }

    pub fn refresh(&mut self, connection: &RustConnection, store: &StoreDirectory) -> Result<()> {
        let current = match store.open_selection_snapshot("clipboard") {
            Ok(snapshot) => Some(snapshot.id()),

            Err(error) if error.kind() == io::ErrorKind::NotFound => None,

            Err(error) => return Err(error.into()),
        };

        if current.is_none() {
            self.pending = None;

            if self.publication.is_some() {
                // Use a fresh server timestamp
                // to process ownership release.
                self.request_clock(connection)?;
            }

            return Ok(());
        }

        // A subsequent native publication supersedes
        // a pending explicit clear.
        self.explicit_clear = false;

        if current == self.publication.as_ref().map(|publication| publication.id) {
            self.pending = None;

            return Ok(());
        }

        if current == self.pending.as_ref().map(|publication| publication.id) {
            return Ok(());
        }

        // A replaced selection is ordinary concurrent
        // activity, not a fatal protocol condition.
        self.pending = match Publication::prepare(connection, store) {
            Ok(publication) => publication,

            Err(error)
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|error| error.kind() == io::ErrorKind::NotFound) =>
            {
                return Ok(());
            }

            Err(error) => return Err(error),
        };

        if self.pending.is_some() {
            self.request_clock(connection)?;
        }

        Ok(())
    }

    fn clock_ready(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        timestamp: u32,
    ) -> Result<()> {
        self.clock_pending = false;

        let explicit_clear = std::mem::take(&mut self.explicit_clear);

        if let Some(publication) = self.pending.take() {
            let current = store.open_selection_snapshot("clipboard");

            match current {
                Ok(snapshot) if snapshot.id() == publication.id => {
                    connection
                        .set_selection_owner(self.window, self.clipboard, timestamp)?
                        .check()?;

                    let owner = connection
                        .get_selection_owner(self.clipboard)?
                        .reply()?
                        .owner;

                    if owner == self.window {
                        self.acquired_at = timestamp;
                        self.publication = Some(publication);
                    } else {
                        // A newer external ownership
                        // change wins this attempt.
                        self.publication = None;
                    }
                }

                Ok(_) => {
                    self.refresh(connection, store)?;
                }

                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.refresh(connection, store)?;
                }

                Err(error) => return Err(error.into()),
            }
        } else {
            // A clear may have arrived while waiting
            // for the server timestamp.
            match store.open_selection_snapshot("clipboard") {
                Ok(_) => {
                    self.refresh(connection, store)?;
                }

                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    let owner = connection
                        .get_selection_owner(self.clipboard)?
                        .reply()?
                        .owner;

                    if owner == self.window || (explicit_clear && owner != x11rb::NONE) {
                        connection
                            .set_selection_owner(x11rb::NONE, self.clipboard, timestamp)?
                            .check()?;
                    }

                    self.publication = None;
                }

                Err(error) => return Err(error.into()),
            }
        }

        connection.flush()?;

        Ok(())
    }

    pub fn expire_transfers(&mut self, connection: &RustConnection) {
        self.transfers.expire(connection);
    }

    pub fn deadline(&self) -> Option<std::time::Instant> {
        self.transfers.deadline()
    }

    /// An external graphical publication supersedes
    /// pending native ownership acquisition.
    ///
    /// Active outgoing transfers retain their original
    /// representations independently.
    pub fn external_owner(&mut self) {
        self.pending = None;
        self.publication = None;
        self.clock_pending = false;
        self.explicit_clear = false;
    }

    pub fn handle(
        &mut self,
        connection: &RustConnection,
        store: &StoreDirectory,
        event: &Event,
    ) -> Result<()> {
        match event {
            Event::PropertyNotify(event)
                if event.window == self.window
                    && event.atom == self.clock
                    && self.clock_pending =>
            {
                self.clock_ready(connection, store, event.time)?;
            }

            Event::PropertyNotify(event) if event.state == xproto::Property::DELETE => {
                if let Err(error) =
                    self.transfers
                        .property_deleted(connection, event.window, event.atom)
                {
                    eprintln!("catcopy-x11: incremental transfer failed: {error}");
                }
            }

            Event::DestroyNotify(event) => {
                self.transfers.destroyed(event.window);
            }

            Event::SelectionClear(event) if event.selection == self.clipboard => {
                let owner = connection
                    .get_selection_owner(self.clipboard)?
                    .reply()?
                    .owner;

                if owner != self.window {
                    self.publication = None;
                }
            }

            Event::SelectionRequest(request) => {
                // A requestor may disappear before
                // the reply is delivered.
                if let Err(error) = self.request(connection, *request) {
                    eprintln!("catcopy-x11: selection reply failed: {error}");
                }
            }

            _ => {}
        }

        Ok(())
    }

    fn request(
        &mut self,
        connection: &RustConnection,
        request: SelectionRequestEvent,
    ) -> Result<()> {
        let property = if request.property == x11rb::NONE {
            request.target
        } else {
            request.property
        };

        let mut delivered = x11rb::NONE;

        let mut failure = None;

        if request.owner == self.window
            && request.selection == self.clipboard
            && !self.transfers.contains(request.requestor, property)
            && let Some(publication) = self.publication.as_mut()
        {
            let result: Result<bool> = (|| {
                if request.target == self.targets {
                    let mut targets: Vec<_> = [self.targets, self.timestamp]
                        .into_iter()
                        .chain(publication.targets().filter(|target| {
                            *target != self.native_privacy && *target != self.kde_privacy
                        }))
                        .collect();

                    if publication.history == HistoryPolicy::Exclude {
                        targets.extend([self.native_privacy, self.kde_privacy]);
                    }

                    connection
                        .change_property32(
                            PropMode::REPLACE,
                            request.requestor,
                            property,
                            AtomEnum::ATOM,
                            &targets,
                        )?
                        .check()?;

                    return Ok(true);
                }

                if request.target == self.native_privacy || request.target == self.kde_privacy {
                    if publication.history != HistoryPolicy::Exclude {
                        return Ok(false);
                    }

                    let value: &[u8] = if request.target == self.kde_privacy {
                        b"secret"
                    } else {
                        b"exclude"
                    };

                    connection
                        .change_property8(
                            PropMode::REPLACE,
                            request.requestor,
                            property,
                            request.target,
                            value,
                        )?
                        .check()?;

                    return Ok(true);
                }

                if request.target == self.timestamp {
                    connection
                        .change_property32(
                            PropMode::REPLACE,
                            request.requestor,
                            property,
                            AtomEnum::INTEGER,
                            &[self.acquired_at],
                        )?
                        .check()?;

                    return Ok(true);
                }

                let maximum = connection
                    .maximum_request_bytes()
                    .saturating_sub(128)
                    .min(256 * 1024);

                if let Some((kind, bytes)) = publication.direct(request.target, maximum)? {
                    connection
                        .change_property8(
                            PropMode::REPLACE,
                            request.requestor,
                            property,
                            kind,
                            &bytes,
                        )?
                        .check()?;

                    return Ok(true);
                }

                if let Some(representation) = publication.retain(request.target)? {
                    return self.transfers.begin(
                        connection,
                        request.requestor,
                        property,
                        request.target,
                        representation,
                    );
                }

                Ok(false)
            })();

            match result {
                Ok(true) => delivered = property,
                Ok(false) => {}

                Err(error) => {
                    failure = Some(error);
                }
            }
        }

        let response = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: delivered,
        };

        let notification = connection
            .send_event(false, request.requestor, EventMask::NO_EVENT, response)?
            .check();

        if let Err(error) = notification {
            self.transfers
                .cancel(connection, request.requestor, property);

            return Err(error.into());
        }

        connection.flush()?;

        if let Some(error) = failure {
            return Err(error);
        }

        Ok(())
    }
}
