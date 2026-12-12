//! Acquisition of one graphical clipboard generation.
//!
//! Representations are received sequentially and
//! committed together through the native store.

use catcopy_core::{MediaType, PayloadId};

use catcopy_store::{HistoryPolicy, StoreDirectory};

use catcopy_wayland::{
    incoming::{Incoming, Progress},
    outgoing::SCRATCH_SIZE,
};

use std::collections::{BTreeSet, VecDeque};
use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

const STALL_TIMEOUT: Duration = Duration::from_secs(30);

pub struct Capture {
    pub generation: u64,
    pub expected: Option<PayloadId>,
    remaining: VecDeque<(String, MediaType)>,
    completed: Vec<(MediaType, File)>,
    active: Option<(MediaType, Incoming)>,
    deadline: Instant,
}

pub enum Status {
    Pending,
    Next,
    Complete,
}

pub fn current_id(store: &StoreDirectory) -> io::Result<Option<PayloadId>> {
    match store.open_selection_snapshot("clipboard") {
        Ok(snapshot) => Ok(Some(snapshot.id())),

        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),

        Err(error) => Err(error),
    }
}

impl Capture {
    pub fn new(store: &StoreDirectory, generation: u64, offered: &[String]) -> io::Result<Self> {
        let mut remaining = VecDeque::new();
        let mut seen = BTreeSet::new();

        for declaration in offered {
            // Metadata and compatibility targets
            // are not ordinary payload representations.
            if matches!(
                declaration.as_str(),
                "application/x-kde-passwordManagerHint"
                    | "application/x-jarri-catcopy-private"
                    | "_JARRI_CATCOPY_PRIVATE"
            ) {
                continue;
            }

            let Ok(media) = declaration.parse::<MediaType>() else {
                continue;
            };

            if seen.insert(media.as_str().to_owned()) {
                remaining.push_back((declaration.clone(), media));
            }
        }

        Ok(Self {
            generation,
            expected: current_id(store)?,
            remaining,
            completed: Vec::new(),
            active: None,
            deadline: Instant::now() + STALL_TIMEOUT,
        })
    }

    pub fn start_next(&mut self, store: &StoreDirectory) -> io::Result<Option<(String, OwnedFd)>> {
        if self.active.is_some() {
            return Err(io::Error::other("Incoming representation already active"));
        }

        let Some((declaration, media)) = self.remaining.pop_front() else {
            return Ok(None);
        };

        let (incoming, writer) = Incoming::new(store)?;

        self.active = Some((media, incoming));

        self.deadline = Instant::now() + STALL_TIMEOUT;

        Ok(Some((declaration, writer)))
    }

    pub fn incoming(&self) -> Option<&Incoming> {
        self.active.as_ref().map(|(_, incoming)| incoming)
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn advance(&mut self, scratch: &mut [u8; SCRATCH_SIZE]) -> io::Result<Status> {
        let (_, incoming) = self
            .active
            .as_mut()
            .ok_or_else(|| io::Error::other("No active incoming representation"))?;

        match incoming.step(scratch)? {
            Progress::Advanced(_) => {
                self.deadline = Instant::now() + STALL_TIMEOUT;

                Ok(Status::Pending)
            }

            Progress::Blocked => Ok(Status::Pending),

            Progress::Complete => {
                let (media, incoming) = self.active.take().unwrap();

                self.completed.push((media, incoming.finish()?));

                if self.remaining.is_empty() {
                    Ok(Status::Complete)
                } else {
                    Ok(Status::Next)
                }
            }
        }
    }

    pub fn commit(self, store: &StoreDirectory) -> io::Result<Option<PayloadId>> {
        if self.active.is_some() || !self.remaining.is_empty() {
            return Err(io::Error::other("Graphical acquisition incomplete"));
        }

        if self.completed.is_empty() {
            return Ok(None);
        }

        // All graphical acquisitions are deliberately
        // excluded from history at this checkpoint.
        let result = store.copy_bundle_if_with_history(
            "clipboard",
            self.expected,
            self.completed,
            HistoryPolicy::Exclude,
        )?;

        Ok(result.map(|index| index.id))
    }
}
