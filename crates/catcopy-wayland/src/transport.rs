//! Recoverable nonblocking Wayland transport operations.
//!
//! Writability is monitored only while requests remain
//! blocked. An idle connection does not request POLLOUT.

use std::io;

use rustix::event::PollFlags;

use wayland_client::{Connection, backend::WaylandError};

/// True indicates that pending requests need a
/// subsequent writable socket notification.
pub fn flush_pending(connection: &Connection) -> Result<bool, WaylandError> {
    match connection.flush() {
        Ok(()) => Ok(false),

        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(true),

        Err(error) => Err(error),
    }
}

pub fn socket_interest(write_pending: bool) -> PollFlags {
    if write_pending {
        PollFlags::IN | PollFlags::OUT
    } else {
        PollFlags::IN
    }
}

/// Readiness is advisory. A recoverable empty read
/// does not invalidate the protocol connection.
pub fn read_result(result: Result<usize, WaylandError>) -> Result<(), WaylandError> {
    match result {
        Ok(_) => Ok(()),

        Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),

        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::os::unix::net::UnixStream;

    #[test]
    fn idle_interest_excludes_writability() {
        assert_eq!(socket_interest(false), PollFlags::IN,);
    }

    #[test]
    fn blocked_flush_enables_writability() {
        assert_eq!(socket_interest(true), PollFlags::IN | PollFlags::OUT,);
    }

    #[test]
    fn empty_read_is_recoverable() {
        assert!(read_result(Err(WaylandError::Io(io::ErrorKind::WouldBlock.into(),))).is_ok());
    }

    #[test]
    fn successful_read_is_accepted() {
        assert!(read_result(Ok(3)).is_ok());
    }

    #[test]
    fn broken_connection_remains_terminal() {
        assert!(read_result(Err(WaylandError::Io(io::ErrorKind::BrokenPipe.into(),))).is_err());
    }

    #[test]
    fn actual_empty_socket_read_is_recoverable() {
        let (client, _server) = UnixStream::pair().unwrap();

        let connection = Connection::from_socket(client).unwrap();

        let guard = connection.prepare_read().unwrap();

        let result = guard.read();

        assert!(matches!(
            &result,
            Err(WaylandError::Io(error))
                if error.kind()
                    == io::ErrorKind::WouldBlock
        ));

        read_result(result).unwrap();

        assert!(!flush_pending(&connection).unwrap());
    }

    #[test]
    fn actual_socket_backpressure_recovers() {
        use std::io::Read;

        use rustix::event::{PollFd, Timespec, poll};

        use wayland_client::{Dispatch, QueueHandle, protocol::wl_callback};

        struct State;

        impl Dispatch<wl_callback::WlCallback, ()> for State {
            fn event(
                _: &mut Self,
                _: &wl_callback::WlCallback,
                _: wl_callback::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }

        let (client, mut server) = UnixStream::pair().unwrap();

        server.set_nonblocking(true).unwrap();

        let connection = Connection::from_socket(client).unwrap();

        let queue = connection.new_event_queue::<State>();

        let handle = queue.handle();

        let mut submitted = 0_usize;

        // Stop as soon as the real backend reports
        // EAGAIN. Do not accumulate unbounded requests.
        let mut blocked = false;

        for _ in 0..65536 {
            connection.display().sync(&handle, ());

            submitted += 1;

            if flush_pending(&connection).unwrap() {
                blocked = true;
                break;
            }
        }

        assert!(blocked, "Actual socket backpressure not established",);

        println!("Actual backend reached WouldBlock after ");
        println!("{submitted} submitted sync requests");

        let mut descriptors = [PollFd::new(&connection, socket_interest(true))];

        assert_eq!(
            poll(&mut descriptors, Some(&Timespec::default()),).unwrap(),
            0,
        );

        assert!(!descriptors[0].revents().contains(PollFlags::OUT));

        // Every wl_display.sync request occupies
        // twelve wire bytes: object, header, new ID.
        let expected = submitted * 12;

        let mut received = Vec::new();
        let mut scratch = [0_u8; 8192];

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);

        let mut pending = true;

        while pending || received.len() < expected {
            assert!(
                std::time::Instant::now() < deadline,
                "Transport recovery timed out",
            );

            loop {
                match server.read(&mut scratch) {
                    Ok(0) => {
                        panic!("Unexpected socket EOF");
                    }

                    Ok(count) => {
                        received.extend_from_slice(&scratch[..count]);
                    }

                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        break;
                    }

                    Err(error) => panic!("{error}"),
                }
            }

            pending = flush_pending(&connection).unwrap();
        }

        assert_eq!(received.len(), expected,);

        let mut identities = std::collections::BTreeSet::new();

        let (requests, remainder) = received.as_chunks::<12>();

        assert!(remainder.is_empty());

        for request in requests {
            let object = u32::from_ne_bytes(request[0..4].try_into().unwrap());

            let header = u32::from_ne_bytes(request[4..8].try_into().unwrap());

            let identity = u32::from_ne_bytes(request[8..12].try_into().unwrap());

            assert_eq!(object, 1);
            assert_eq!(header >> 16, 12);
            assert_eq!(header & 0xffff, 0);

            assert!(identities.insert(identity));
        }

        assert_eq!(identities.len(), submitted,);

        assert!(!flush_pending(&connection).unwrap());

        assert_eq!(socket_interest(false), PollFlags::IN,);

        println!("PASS: All {submitted} queued requests ");
        println!("recovered exactly ({expected} bytes)");
    }
}
