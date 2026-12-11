//! Explicit, user-owned clipboard event subscription.

use catcopy_store::{SelectionEvent, StoreDirectory};

use std::io::{self, Write};

pub fn run(store: &StoreDirectory, selection: &str) -> io::Result<()> {
    let mut subscription = store.subscribe_selection(selection)?;

    let mut output = io::stdout().lock();

    writeln!(output, "ready")?;
    output.flush()?;

    loop {
        for event in subscription.wait()? {
            writeln!(output, "{}", event.as_str(),)?;

            output.flush()?;

            if event == SelectionEvent::Invalidated {
                return Ok(());
            }
        }
    }
}
