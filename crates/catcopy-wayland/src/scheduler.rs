//! Outgoing descriptor scheduling.
//!
//! Active transfers share one scratch buffer.
//! Idle scheduling has no periodic timeout.

use catcopy_wayland::outgoing::{Progress, SCRATCH_SIZE, Transfer};

use rustix::event::{PollFd, PollFlags, Timespec};

use std::time::{Duration, Instant};

// Provisional concurrent resource admission policy.
// These are not payload-size limits.
const MAX_TRANSFERS: usize = 64;
const STALL_TIMEOUT: Duration = Duration::from_secs(30);

struct Active {
    transfer: Transfer,
    deadline: Instant,
}

#[derive(Default)]
pub struct Scheduler {
    active: Vec<Active>,
}

impl Scheduler {
    pub fn admit(&mut self, transfer: Transfer) {
        if self.active.len() >= MAX_TRANSFERS {
            eprintln!("catcopy-wayland: outgoing transfer admission exhausted");

            return;
        }

        self.active.push(Active {
            transfer,
            deadline: Instant::now() + STALL_TIMEOUT,
        });
    }

    pub fn expire(&mut self) {
        let now = Instant::now();

        self.active.retain(|active| active.deadline > now);
    }

    pub fn timeout(&self) -> Option<Timespec> {
        self.active
            .iter()
            .map(|active| active.deadline)
            .min()
            .map(|deadline| {
                let duration = deadline.saturating_duration_since(Instant::now());

                Timespec {
                    tv_sec: duration.as_secs() as i64,
                    tv_nsec: duration.subsec_nanos() as _,
                }
            })
    }

    pub fn descriptors(&self) -> impl Iterator<Item = PollFd<'_>> {
        self.active
            .iter()
            .map(|active| PollFd::new(&active.transfer, PollFlags::OUT))
    }

    pub fn advance(&mut self, readiness: &[PollFlags]) {
        assert_eq!(readiness.len(), self.active.len(),);

        let mut scratch = [0_u8; SCRATCH_SIZE];

        // Reverse traversal allows completed entries
        // to be removed without invalidating indices.
        for (index, flags) in readiness.iter().copied().enumerate().rev() {
            if flags.intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) {
                self.active.remove(index);
                continue;
            }

            if !flags.contains(PollFlags::OUT) {
                continue;
            }

            let active = &mut self.active[index];

            match active.transfer.step(&mut scratch) {
                Ok(Progress::Advanced(_)) => {
                    active.deadline = Instant::now() + STALL_TIMEOUT;
                }

                Ok(Progress::Blocked) => {}

                Ok(Progress::Complete | Progress::Disconnected) => {
                    self.active.remove(index);
                }

                Err(error) => {
                    eprintln!("catcopy-wayland: outgoing transfer: {error}",);

                    self.active.remove(index);
                }
            }
        }
    }
}
