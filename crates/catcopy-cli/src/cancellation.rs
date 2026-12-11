//! Process-local cancellation for the standalone CLI.
//!
//! The signal handler performs only atomic operations
//! and an async-signal-safe descriptor write.
//!
//! No allocation, logging, locking or process cleanup
//! occurs inside the signal handler.

use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicI32, Ordering};

static SIGNAL: AtomicI32 = AtomicI32::new(0);
static WAKE_FD: AtomicI32 = AtomicI32::new(-1);

extern "C" fn interrupted(signal: libc::c_int) {
    // SAFETY: Linux provides thread-local errno storage.
    // Preserve errno across the asynchronous handler.
    let errno = unsafe { libc::__errno_location() };
    let saved = unsafe { *errno };

    if SIGNAL
        .compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let descriptor = WAKE_FD.load(Ordering::SeqCst);

        if descriptor >= 0 {
            let byte = [1_u8];

            // SAFETY: write is async-signal-safe.
            // The one-byte buffer is valid for this call.
            // The descriptor remains owned until process exit.
            unsafe {
                libc::write(descriptor, byte.as_ptr().cast(), byte.len());
            }
        }
    }

    // SAFETY: restore this thread's errno.
    unsafe {
        *errno = saved;
    }
}

pub struct Cancellation {
    reader: UnixStream,

    // The writer is deliberately retained for the
    // remaining lifetime of this standalone invocation.
    _writer: UnixStream,
}

impl Cancellation {
    pub fn install() -> io::Result<Self> {
        let (reader, writer) = UnixStream::pair()?;

        reader.set_nonblocking(true)?;
        writer.set_nonblocking(true)?;

        SIGNAL.store(0, Ordering::SeqCst);

        WAKE_FD.store(writer.as_raw_fd(), Ordering::SeqCst);

        // SAFETY: sigaction is initialized before use.
        // The handler has the required C ABI and performs
        // only async-signal-safe operations.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };

        action.sa_sigaction = interrupted as *const () as usize;

        action.sa_flags = 0;

        unsafe {
            libc::sigemptyset(&mut action.sa_mask);
        }

        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
            let result = unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) };

            if result != 0 {
                let error = io::Error::last_os_error();

                // Installation failure is fatal to this
                // invocation. Do not execute a child with
                // partially configured cancellation.
                eprintln!("catcopy-native: signal setup failed: {error}");

                std::process::exit(1);
            }
        }

        Ok(Self {
            reader,
            _writer: writer,
        })
    }

    pub fn signal(&self) -> Option<i32> {
        let signal = SIGNAL.load(Ordering::SeqCst);

        (signal != 0).then_some(signal)
    }

    pub fn check(&self) -> io::Result<()> {
        if self.signal().is_some() {
            Err(io::Error::other("Command capture cancelled"))
        } else {
            Ok(())
        }
    }

    /// Wait for data or process completion while
    /// simultaneously observing cancellation.
    pub fn wait_readable(&self, descriptor: RawFd) -> io::Result<()> {
        loop {
            self.check()?;

            let mut descriptors = [
                libc::pollfd {
                    fd: self.reader.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: descriptor,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];

            // SAFETY: both entries are initialized and
            // remain valid throughout the blocking call.
            let result = unsafe {
                libc::poll(
                    descriptors.as_mut_ptr(),
                    descriptors.len() as libc::nfds_t,
                    -1,
                )
            };

            if result < 0 {
                let error = io::Error::last_os_error();

                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }

                return Err(error);
            }

            self.check()?;

            if descriptors[1].revents & libc::POLLNVAL != 0 {
                return Err(io::Error::other("Invalid capture descriptor"));
            }

            if descriptors[1].revents != 0 {
                return Ok(());
            }
        }
    }
}

impl Drop for Cancellation {
    fn drop(&mut self) {
        // Disable asynchronous writes before the owned
        // descriptors are closed. This CLI is single-threaded.
        WAKE_FD.store(-1, Ordering::SeqCst);
    }
}

/// Temporarily block SIGTTOU while manipulating terminal
/// foreground ownership.
///
/// This does not change the process's signal disposition.
/// It must only be used by the standalone CLI thread.
pub fn with_terminal_signal_blocked<T>(operation: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    // SAFETY: Both signal sets are initialized by libc
    // before being used as inputs.
    let mut mask: libc::sigset_t = unsafe { std::mem::zeroed() };

    let mut previous: libc::sigset_t = unsafe { std::mem::zeroed() };

    unsafe {
        if libc::sigemptyset(&mut mask) != 0 || libc::sigaddset(&mut mask, libc::SIGTTOU) != 0 {
            return Err(io::Error::last_os_error());
        }
    }

    // SAFETY: The pointers reference valid signal sets.
    let result = unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &mask, &mut previous) };

    if result != 0 {
        return Err(io::Error::from_raw_os_error(result));
    }

    struct RestoreMask(libc::sigset_t);

    impl Drop for RestoreMask {
        fn drop(&mut self) {
            // SAFETY: The previous mask was obtained
            // from a successful pthread_sigmask call.
            unsafe {
                libc::pthread_sigmask(libc::SIG_SETMASK, &self.0, std::ptr::null_mut());
            }
        }
    }

    let _restore = RestoreMask(previous);

    operation()
}
