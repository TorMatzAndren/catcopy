#![forbid(unsafe_code)]

//! Optional native CatCopy X11 interoperability.
//!
//! The native and X11 event sources share a
//! descriptor-driven event loop.

mod acquisition;
mod incremental;
mod owner;
mod provider;

use catcopy_store::{SelectionEvent, StoreDirectory};
use rustix::event::{PollFd, PollFlags, poll};

use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;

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

        _ => {
            println!("Usage: catcopy-x11 --observe | --provide | --acquire | --version");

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

    if let Some(owner) = owner.as_mut() {
        owner.refresh(&connection, &store)?;
    }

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

    connection.flush()?;

    emit("ready")?;

    loop {
        // Process already observed native mutations
        // before completing external acquisitions.
        if let Some(acquisition) = acquisition.as_mut() {
            for event in subscription.drain()? {
                if event == SelectionEvent::Invalidated {
                    return Err("Native selection subscription invalidated".into());
                }

                acquisition.native_changed(&connection, &store)?;

                emit(format_args!("native {}", event.as_str(),))?;
            }
        }

        while let Some(event) = connection.poll_for_event()? {
            if let Some(acquisition) = acquisition.as_mut()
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

        let mut refresh = false;

        for event in subscription.drain()? {
            emit(format_args!("native {}", event.as_str(),))?;

            if event == SelectionEvent::Invalidated {
                return Err("Native selection subscription invalidated".into());
            }

            if let Some(acquisition) = acquisition.as_mut() {
                acquisition.native_changed(&connection, &store)?;
            }

            refresh = true;
        }

        if refresh && let Some(owner) = owner.as_mut() {
            owner.refresh(&connection, &store)?;

            // Synchronous X11 replies can leave
            // unrelated events in the client queue.
            // Drain them before entering poll().
            continue;
        }

        if let Some(owner) = owner.as_mut() {
            owner.expire_transfers(&connection);
        }

        connection.flush()?;

        if let Some(acquisition) = acquisition.as_mut() {
            acquisition.expire(&connection);
        }

        let timeout = if let Some(acquisition) = acquisition.as_ref() {
            acquisition.timeout()
        } else {
            owner.as_ref().and_then(owner::Owner::timeout)
        };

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
