//! Explicit, user-owned clipboard event subscription.

use catcopy_store::{SelectionEvent, StoreDirectory};

use std::io::{self, Write};

use rustix::event::{PollFd, PollFlags, poll};

pub fn run(store: &StoreDirectory, selection: &str) -> io::Result<()> {
    run_subscription(store, selection, false)
}

/// Watch while the owning client's output pipe remains
/// connected. Pipe closure is detected even when there
/// are no clipboard events.
pub fn run_owned(store: &StoreDirectory, selection: &str) -> io::Result<()> {
    run_subscription(store, selection, true)
}

fn run_subscription(store: &StoreDirectory, selection: &str, owned: bool) -> io::Result<()> {
    let mut subscription = store.subscribe_selection(selection)?;

    let mut output = io::stdout().lock();

    if owned {
        use rustix::fs::{FileType, fstat};

        let stat = fstat(&output)?;

        if FileType::from_raw_mode(stat.st_mode) != FileType::Fifo {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Owned watch requires a client output pipe",
            ));
        }
    }

    writeln!(output, "ready")?;
    output.flush()?;

    loop {
        let events = if owned {
            let (selection_ready, client_closed) = {
                let mut descriptors = [
                    PollFd::new(&subscription, PollFlags::IN),
                    // ERR and HUP are reported even without
                    // requesting normal writable readiness.
                    PollFd::new(&output, PollFlags::empty()),
                ];

                match poll(&mut descriptors, None) {
                    Ok(_) => {}

                    Err(rustix::io::Errno::INTR) => continue,

                    Err(error) => return Err(error.into()),
                }

                let terminal = PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL;

                (
                    descriptors[0].revents(),
                    descriptors[1].revents().intersects(terminal),
                )
            };

            if client_closed {
                return Ok(());
            }

            if selection_ready.intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "Selection event descriptor unavailable",
                ));
            }

            subscription.drain()?
        } else {
            subscription.wait()?
        };

        for event in events {
            writeln!(output, "{}", event.as_str(),)?;

            output.flush()?;

            if event == SelectionEvent::Invalidated {
                return Ok(());
            }
        }
    }
}
