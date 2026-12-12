#![forbid(unsafe_code)]

//! Optional native CatCopy X11 interoperability.
//!
//! Incoming and outgoing transport share one
//! descriptor-driven event loop.

mod acquisition;
mod incremental;
mod owner;
mod privacy;
mod provider;

use catcopy_store::{SelectionEvent, SelectionSubscription, StoreDirectory};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

use x11rb::{
    connection::{Connection, RequestConnection},
    protocol::{
        Event, xfixes,
        xproto::{self, ConnectionExt as _},
    },
    rust_connection::RustConnection,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() {
    if let Err(error) = run() {
        eprintln!("catcopy-x11: {error}");

        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();

    match arguments.as_slice() {
        [argument] if argument == "--version" => {
            println!("catcopy-x11 {}", env!("CARGO_PKG_VERSION"));

            Ok(())
        }

        [argument] if argument == "--observe" => observe(false, false),

        [argument] if argument == "--provide" => observe(true, false),

        [argument] if argument == "--acquire" => observe(false, true),

        [argument] if argument == "--sync" => observe(true, true),

        _ => {
            println!(
                "Usage: catcopy-x11 \
                 --observe | --provide | \
                 --acquire | --sync | --version"
            );

            Ok(())
        }
    }
}

fn open_store() -> io::Result<StoreDirectory> {
    match std::env::var_os("CATCOPY_STORE") {
        Some(path) => StoreDirectory::open(PathBuf::from(path)),

        None => StoreDirectory::open_default(),
    }
}

fn emit(message: impl std::fmt::Display) -> io::Result<()> {
    let mut output = io::stdout().lock();

    writeln!(output, "{message}")?;

    output.flush()
}

fn drain_native(
    connection: &RustConnection,
    store: &StoreDirectory,
    subscription: &mut SelectionSubscription,
    owner: &mut Option<owner::Owner>,
    acquisition: &mut Option<acquisition::Acquisition>,
) -> Result<bool> {
    let events = subscription.drain()?;

    if events.is_empty() {
        return Ok(false);
    }

    let cleared = events.contains(&SelectionEvent::Cleared);

    for event in events {
        if event == SelectionEvent::Invalidated {
            return Err("Native selection subscription invalidated".into());
        }

        emit(format_args!("native {}", event.as_str(),))?;
    }

    let imported = if let Some(acquisition) = acquisition.as_mut() {
        acquisition.native_changed(connection, store)?
    } else {
        false
    };

    if !imported && let Some(owner) = owner.as_mut() {
        // Only unified mode propagates an explicit
        // native clear to an externally owned selection.
        let explicit_clear = if cleared && acquisition.is_some() {
            match store.open_selection_snapshot("clipboard") {
                Ok(_) => false,

                Err(error) if error.kind() == io::ErrorKind::NotFound => true,

                Err(error) => return Err(error.into()),
            }
        } else {
            false
        };

        if explicit_clear {
            owner.clear_graphical(connection)?;
        } else {
            owner.refresh(connection, store)?;
        }
    }

    Ok(true)
}

fn observe(provide: bool, acquire: bool) -> Result<()> {
    let store = open_store()?;

    let mut subscription = store.subscribe_selection("clipboard")?;

    let (connection, screen_number) = RustConnection::connect(None)?;

    if connection
        .extension_information(xfixes::X11_EXTENSION_NAME)?
        .is_none()
    {
        return Err("XFixes extension unavailable".into());
    }

    let version = xfixes::query_version(&connection, 5, 0)?.reply()?;

    if version.major_version < 2 {
        return Err("XFixes version 2 or newer required".into());
    }

    let screen = &connection.setup().roots[screen_number];

    let window = connection.generate_id()?;

    connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            screen.root,
            0,
            0,
            1,
            1,
            0,
            xproto::WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &xproto::CreateWindowAux::new(),
        )?
        .check()?;

    let clipboard = connection.intern_atom(false, b"CLIPBOARD")?.reply()?.atom;

    let mask = xfixes::SelectionEventMask::SET_SELECTION_OWNER
        | xfixes::SelectionEventMask::SELECTION_WINDOW_DESTROY
        | xfixes::SelectionEventMask::SELECTION_CLIENT_CLOSE;

    xfixes::select_selection_input(&connection, window, clipboard, mask)?.check()?;

    let mut owner = if provide {
        Some(owner::Owner::new(&connection, window, clipboard)?)
    } else {
        None
    };

    let mut acquisition = if acquire {
        Some(acquisition::Acquisition::new(
            &connection,
            screen.root,
            screen.root_visual,
            clipboard,
        )?)
    } else {
        None
    };

    // Unified startup prefers an existing graphical
    // owner. Otherwise, expose existing native content.
    //
    // This is a startup reconciliation policy,
    // not a cross-domain timestamp comparison.
    let existing_owner = connection.get_selection_owner(clipboard)?.reply()?.owner;

    if acquire && provide && existing_owner != x11rb::NONE {
        if let Some(acquisition) = acquisition.as_mut() {
            acquisition.start(&connection, &store, existing_owner, x11rb::CURRENT_TIME)?;
        }
    } else if let Some(owner) = owner.as_mut() {
        owner.refresh(&connection, &store)?;
    }

    connection.flush()?;

    emit("ready")?;

    let mut queued_event = None;

    loop {
        drain_native(
            &connection,
            &store,
            &mut subscription,
            &mut owner,
            &mut acquisition,
        )?;

        loop {
            let event = match queued_event.take() {
                Some(event) => Some(event),
                None => connection.poll_for_event()?,
            };

            let Some(event) = event else {
                break;
            };
            // Observe native changes before processing
            // an external acquisition completion.
            if acquire {
                drain_native(
                    &connection,
                    &store,
                    &mut subscription,
                    &mut owner,
                    &mut acquisition,
                )?;
            }

            let mut self_notification = false;

            if let Event::XfixesSelectionNotify(event) = &event
                && event.selection == clipboard
            {
                self_notification = event.owner == window;

                if provide && acquire && event.owner != window && event.owner != x11rb::NONE {
                    let actual = connection.get_selection_owner(clipboard)?.reply()?.owner;

                    if actual == event.owner
                        && let Some(owner) = owner.as_mut()
                    {
                        owner.external_owner();
                    }
                }

                if self_notification && let Some(acquisition) = acquisition.as_mut() {
                    acquisition.cancel(&connection);
                }
            }

            if !self_notification
                && let Some(acquisition) = acquisition.as_mut()
                && let Err(error) = acquisition.handle(&connection, &store, &event)
            {
                acquisition.cancel(&connection);

                eprintln!("catcopy-x11: acquisition failed: {error}");
            }

            if let Some(owner) = owner.as_mut() {
                owner.handle(&connection, &store, &event)?;
            }

            if let Event::XfixesSelectionNotify(event) = event
                && event.selection == clipboard
            {
                emit(format_args!(
                    "x11 owner={} timestamp={}",
                    event.owner, event.selection_timestamp,
                ))?;
            }
        }

        if drain_native(
            &connection,
            &store,
            &mut subscription,
            &mut owner,
            &mut acquisition,
        )? {
            continue;
        }

        if let Some(owner) = owner.as_mut() {
            owner.expire_transfers(&connection);
        }

        if let Some(acquisition) = acquisition.as_mut() {
            acquisition.expire(&connection);
        }

        // The earliest active transfer deadline
        // controls the wait. No active transfer
        // means indefinite kernel sleep.
        let deadline = [
            owner.as_ref().and_then(owner::Owner::deadline),
            acquisition
                .as_ref()
                .and_then(acquisition::Acquisition::deadline),
        ]
        .into_iter()
        .flatten()
        .min();

        let timeout = deadline.map(|deadline| {
            let duration = deadline.saturating_duration_since(Instant::now());

            Timespec {
                tv_sec: duration.as_secs() as i64,
                tv_nsec: duration.subsec_nanos() as _,
            }
        });

        connection.flush()?;

        // Checked requests during expiry can queue
        // X11 events. Preserve the existing queue
        // draining discipline before blocking.
        queued_event = connection.poll_for_event()?;

        if queued_event.is_some() {
            continue;
        }

        let mut descriptors = [
            PollFd::new(connection.stream(), PollFlags::IN),
            PollFd::new(&subscription, PollFlags::IN),
        ];

        match poll(&mut descriptors, timeout.as_ref()) {
            Ok(_) => {}

            Err(rustix::io::Errno::INTR) => {
                continue;
            }

            Err(error) => {
                return Err(error.into());
            }
        }

        for descriptor in &descriptors {
            if descriptor
                .revents()
                .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
            {
                return Err("Interoperability event source disconnected".into());
            }
        }
    }
}
