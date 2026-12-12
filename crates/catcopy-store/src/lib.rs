#![forbid(unsafe_code)]

//! Native CatCopy storage.
//!
//! The storage representation is independent of
//! application messaging and network transport.

pub mod format;

mod directory;

pub use directory::StoreDirectory;

mod publication;

mod retrieval;

pub use retrieval::PayloadReader;

mod selection;

pub mod media_format;

pub mod bundle_format;

mod bundle_selection;

pub use bundle_selection::representation_overhead;

pub use bundle_selection::BundleReader;

mod selection_snapshot;

pub use selection_snapshot::{RepresentationMetadata, SelectionMetadata, SelectionSnapshot};

mod selection_events;

pub use selection_events::{SelectionEvent, SelectionSubscription};

mod batch;
pub use batch::{BatchReader, BatchStore};

mod observation_retention;
mod publication_privacy;

pub use observation_retention::{HistoryPolicy, ObservationChronology};

mod representation_reader;

pub use representation_reader::RepresentationReader;
