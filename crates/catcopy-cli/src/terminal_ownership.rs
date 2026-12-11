//! Controlling-terminal ownership for captured commands.
//!
//! Terminal ownership is distinct from stdout transport.

use crate::cancellation::with_terminal_signal_blocked;

use rustix::fd::OwnedFd;
use rustix::fs::{Mode, OFlags, open};
use rustix::process::{Pid, Signal, getpgrp, kill_process_group};
use rustix::termios::{tcgetpgrp, tcsetpgrp};

use std::io;

pub struct TerminalOwnership {
    terminal: OwnedFd,
    original: Pid,
    transferred: Option<Pid>,
}

impl TerminalOwnership {
    /// Acquire terminal authority only when the caller
    /// already owns the foreground process group.
    pub fn discover() -> io::Result<Option<Self>> {
        let terminal = match open(
            "/dev/tty",
            OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(terminal) => terminal,

            Err(rustix::io::Errno::NXIO)
            | Err(rustix::io::Errno::NODEV)
            | Err(rustix::io::Errno::NOENT) => {
                return Ok(None);
            }

            Err(error) => return Err(error.into()),
        };

        let original = tcgetpgrp(&terminal)?;

        if original != getpgrp() {
            return Ok(None);
        }

        Ok(Some(Self {
            terminal,
            original,
            transferred: None,
        }))
    }

    /// Hand foreground ownership to the captured group.
    pub fn transfer(&mut self, child: &std::process::Child) -> io::Result<()> {
        let raw = i32::try_from(child.id()).map_err(io::Error::other)?;

        let group = Pid::from_raw(raw)
            .filter(|_| raw > 1)
            .ok_or_else(|| io::Error::other("Invalid terminal process group"))?;

        // Never knowingly take the foreground away
        // from an unrelated job.
        if tcgetpgrp(&self.terminal)? != self.original {
            return Err(io::Error::other("Terminal foreground ownership changed"));
        }

        with_terminal_signal_blocked(|| tcsetpgrp(&self.terminal, group).map_err(io::Error::from))?;

        self.transferred = Some(group);

        // A newly started command may already have
        // attempted a terminal read and received SIGTTIN.
        // Resume it after completing the foreground handoff.
        match kill_process_group(group, Signal::CONT) {
            Ok(()) | Err(rustix::io::Errno::SRCH) => {}
            Err(error) => return Err(error.into()),
        }

        Ok(())
    }

    pub fn restore(&mut self) -> io::Result<()> {
        let Some(group) = self.transferred else {
            return Ok(());
        };

        let current = tcgetpgrp(&self.terminal)?;

        if current == group {
            with_terminal_signal_blocked(|| {
                tcsetpgrp(&self.terminal, self.original).map_err(io::Error::from)
            })?;
        }

        // If another job acquired the terminal, do not
        // overwrite that job's foreground ownership.
        self.transferred = None;

        Ok(())
    }
}

impl Drop for TerminalOwnership {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("catcopy-native: terminal restoration failed: {error}");
        }
    }
}
