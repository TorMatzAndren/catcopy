//! Native clipboard selection notifications.
//!
//! Notifications are state invalidations, not a durable
//! history journal. Consumers must reload current state.
//!
//! No background thread, polling or mandatory service.

use crate::{StoreDirectory, selection::selection_entry};

use rustix::fd::OwnedFd;
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};

use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionEvent {
    Changed,
    Cleared,
    Resync,
    Invalidated,
}

impl SelectionEvent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::Cleared => "cleared",
            Self::Resync => "resync",
            Self::Invalidated => "invalidated",
        }
    }
}

/// An independently owned, nonblocking subscription.
///
/// Applications can integrate its descriptor into
/// their existing event loop without another thread.
pub struct SelectionSubscription {
    descriptor: OwnedFd,
    entry: String,
    invalidated: bool,
}

impl AsFd for SelectionSubscription {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}

fn classify(entry: &str, name: Option<&[u8]>, flags: ReadFlags) -> Option<SelectionEvent> {
    if flags.intersects(
        ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT | ReadFlags::IGNORED,
    ) {
        return Some(SelectionEvent::Invalidated);
    }

    if flags.contains(ReadFlags::QUEUE_OVERFLOW) {
        return Some(SelectionEvent::Resync);
    }

    if name != Some(entry.as_bytes()) {
        return None;
    }

    if flags.intersects(ReadFlags::DELETE | ReadFlags::MOVED_FROM) {
        return Some(SelectionEvent::Cleared);
    }

    if flags.intersects(ReadFlags::CREATE | ReadFlags::MOVED_TO) {
        return Some(SelectionEvent::Changed);
    }

    None
}

impl StoreDirectory {
    /// Subscribe to exactly one native clipboard selection.
    ///
    /// Subscribe before obtaining the initial snapshot.
    /// Later events invalidate that snapshot.
    pub fn subscribe_selection(&self, name: &str) -> io::Result<SelectionSubscription> {
        let entry = selection_entry(name)?;

        let descriptor = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;

        // Watch the retained directory inode rather than
        // resolving the original filesystem pathname.
        let path = format!("/proc/self/fd/{}", self.as_fd().as_raw_fd());

        inotify::add_watch(
            &descriptor,
            path.as_str(),
            WatchFlags::CREATE
                | WatchFlags::DELETE
                | WatchFlags::MOVED_FROM
                | WatchFlags::MOVED_TO
                | WatchFlags::DELETE_SELF
                | WatchFlags::MOVE_SELF,
        )?;

        Ok(SelectionSubscription {
            descriptor,
            entry,
            invalidated: false,
        })
    }
}

impl SelectionSubscription {
    /// Drain currently queued notifications.
    ///
    /// This operation never waits for a new event.
    /// Use the subscription descriptor with the caller's
    /// existing readiness-based event loop.
    ///
    /// Queue overflow requires state resynchronization.
    /// Directory invalidation requires a new subscription.
    pub fn drain(&mut self) -> io::Result<Vec<SelectionEvent>> {
        if self.invalidated {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Selection subscription invalidated",
            ));
        }

        let mut buffer = [MaybeUninit::<u8>::uninit(); 16384];

        let mut reader = inotify::Reader::new(&self.descriptor, &mut buffer);

        let mut events = Vec::new();

        loop {
            let event = match reader.next() {
                Ok(event) => event,

                Err(rustix::io::Errno::AGAIN) => {
                    break;
                }

                Err(rustix::io::Errno::INTR) => {
                    continue;
                }

                Err(error) => {
                    return Err(error.into());
                }
            };

            let name = event.file_name().map(|name| name.to_bytes());

            if let Some(event) = classify(&self.entry, name, event.events()) {
                events.push(event);

                if event == SelectionEvent::Invalidated {
                    self.invalidated = true;
                    break;
                }
            }
        }

        Ok(events)
    }
}

impl SelectionSubscription {
    /// Wait for selection notifications using kernel
    /// descriptor readiness, without periodic polling.
    ///
    /// The caller owns the subscription and determines
    /// its lifetime. No worker thread is created.
    pub fn wait(&mut self) -> io::Result<Vec<SelectionEvent>> {
        use rustix::event::{PollFd, PollFlags, poll};

        if self.invalidated {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Selection subscription invalidated",
            ));
        }

        loop {
            let readiness = {
                let mut descriptors = [PollFd::new(&self.descriptor, PollFlags::IN)];

                match poll(&mut descriptors, None) {
                    Ok(_) => {}

                    Err(rustix::io::Errno::INTR) => {
                        continue;
                    }

                    Err(error) => {
                        return Err(error.into());
                    }
                }

                descriptors[0].revents()
            };

            if readiness.intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "Selection event descriptor unavailable",
                ));
            }

            let events = self.drain()?;

            if !events.is_empty() {
                return Ok(events);
            }

            // Only unrelated filesystem operations
            // were observed. Sleep in the kernel again.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrelated_names_are_ignored() {
        let entry = ".selection-name-clipboard";

        for name in [
            ".selection-staging",
            ".selection-name-research",
            "0123456789abcdef0123456789abcdef",
        ] {
            assert_eq!(
                classify(entry, Some(name.as_bytes()), ReadFlags::MOVED_TO,),
                None
            );
        }
    }

    #[test]
    fn overflow_requires_resynchronization() {
        assert_eq!(
            classify(".selection-name-clipboard", None, ReadFlags::QUEUE_OVERFLOW,),
            Some(SelectionEvent::Resync)
        );
    }

    #[test]
    fn directory_invalidation_is_explicit() {
        for flag in [
            ReadFlags::DELETE_SELF,
            ReadFlags::MOVE_SELF,
            ReadFlags::UNMOUNT,
            ReadFlags::IGNORED,
        ] {
            assert_eq!(
                classify(".selection-name-clipboard", None, flag,),
                Some(SelectionEvent::Invalidated,)
            );
        }
    }
}
