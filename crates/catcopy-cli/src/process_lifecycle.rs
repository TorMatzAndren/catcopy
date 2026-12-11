//! Native process ownership for command capture.
//!
//! Captured commands receive independent process groups
//! while retaining their original Unix session.

use rustix::process::{Pid, Signal, kill_process_group};

use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessOwnership {
    IndependentGroup,
}

impl ProcessOwnership {
    /// Configure an independently owned process group.
    pub fn configure(command: &mut Command) -> Self {
        command.process_group(0);

        Self::IndependentGroup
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

impl ProcessOwnership {
    /// Allow graceful termination before forcing the
    /// remaining owned process group to terminate.
    ///
    /// The caller must retain an unreaped direct child.
    /// Do not reap the leader during the grace period:
    /// its identity anchors the original group.
    ///
    /// Even if the leader exits, ordinary descendants
    /// receive the final group termination signal.
    pub fn terminate_unreaped(self, child: &mut Child) -> io::Result<()> {
        const GRACE: std::time::Duration = std::time::Duration::from_secs(3);

        let raw = i32::try_from(child.id()).map_err(io::Error::other)?;

        let group = Pid::from_raw(raw)
            .filter(|_| raw > 1)
            .ok_or_else(|| io::Error::other("Invalid owned process group"))?;

        match kill_process_group(group, Signal::TERM) {
            Ok(()) => {}

            Err(rustix::io::Errno::SRCH) => {
                return self.abort_unreaped(child);
            }

            Err(error) => {
                self.abort_unreaped(child)?;

                return Err(error.into());
            }
        }

        // Sleep once for the complete grace period.
        // No process-state polling or supervisor thread.
        //
        // Deliberately retain the leader until the final
        // signal, including when it has already exited.
        std::thread::sleep(GRACE);

        self.abort_unreaped(child)
    }
}
