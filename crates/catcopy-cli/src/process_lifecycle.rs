//! Native process ownership for command capture.
//!
//! Headless commands receive independent process groups.
//! Interactive terminal ownership remains unchanged until
//! the dedicated terminal lifecycle implementation.

use rustix::fs::{Mode, OFlags, open};
use rustix::process::{Pid, Signal, kill_process_group};

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessOwnership {
    IndependentGroup,
    InheritedGroup,
}

impl ProcessOwnership {
    /// Preserve current interactive behavior.
    ///
    /// A controlling terminal requires a separate
    /// foreground-transfer and restoration contract.
    pub fn configure(command: &mut Command) -> Self {
        match open(
            "/dev/tty",
            OFlags::RDONLY | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Err(rustix::io::Errno::NXIO)
            | Err(rustix::io::Errno::NODEV)
            | Err(rustix::io::Errno::NOENT) => {
                command.process_group(0);

                Self::IndependentGroup
            }

            // An existing terminal or uncertain terminal
            // availability must not trigger isolation yet.
            _ => Self::InheritedGroup,
        }
    }

    /// Abort a failed capture.
    ///
    /// Never signal the caller's inherited process group.
    ///
    /// A dedicated group is signaled only while the direct
    /// child has not been reaped. This avoids targeting a
    /// potentially recycled process-group identity.
    pub fn abort(self, child: &mut Child) -> io::Result<()> {
        if child.try_wait()?.is_some() {
            return Ok(());
        }

        self.abort_unreaped(child)
    }

    /// Terminate an owned group before reaping its leader.
    ///
    /// The caller must establish that the direct child has
    /// not previously been reaped.
    pub fn abort_unreaped(self, child: &mut Child) -> io::Result<()> {
        if self == Self::IndependentGroup {
            let raw = i32::try_from(child.id()).map_err(io::Error::other)?;

            let group = Pid::from_raw(raw)
                .filter(|_| raw > 1)
                .ok_or_else(|| io::Error::other("Invalid owned process group"))?;

            match kill_process_group(group, Signal::KILL) {
                Ok(()) | Err(rustix::io::Errno::SRCH) => {}

                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();

                    return Err(error.into());
                }
            }
        }

        // Also address the direct child in case it moved
        // out of its original process group.
        let _ = child.kill();

        child.wait()?;

        Ok(())
    }
}
