#![forbid(unsafe_code)]

//! Optional X11 interoperability boundary.
//!
//! The initial observer qualifies descriptor-driven
//! event delivery without acquiring clipboard content
//! or changing selection ownership.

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

        [argument] if argument == "--observe" => observe(),

        _ => {
            println!("Usage: catcopy-x11 --observe | --version");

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

fn observe() -> Result<()> {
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

    connection.flush()?;

    emit("ready")?;

    loop {
        // Drain events already buffered by x11rb
        // before waiting for socket readiness.
        while let Some(event) = connection.poll_for_event()? {
            match event {
                Event::XfixesSelectionNotify(event) if event.selection == clipboard => {
                    emit(format_args!(
                        "x11 owner={} timestamp={}",
                        event.owner, event.selection_timestamp,
                    ))?;
                }

                _ => {}
            }
        }

        for event in subscription.drain()? {
            emit(format_args!("native {}", event.as_str(),))?;

            if event == SelectionEvent::Invalidated {
                return Err("Native selection subscription invalidated".into());
            }
        }

        // Wait indefinitely for either source.
        // No idle timer, sleep loop or worker thread.
        let mut descriptors = [
            PollFd::new(connection.stream(), PollFlags::IN),
            PollFd::new(&subscription, PollFlags::IN),
        ];

        match poll(&mut descriptors, None) {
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
