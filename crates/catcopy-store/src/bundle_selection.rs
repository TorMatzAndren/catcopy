//! Atomic multi-representation selection publication.

use crate::{
    HistoryPolicy, StoreDirectory,
    bundle_format::{BundleIndex, ENTRY_PREFIX_SIZE, HEADER_SIZE, Representation},
    selection::selection_entry,
};

use catcopy_core::{ContentDigest, ContentIntegrity, MediaType, PayloadId, transfer_stream};

use rustix::fs::{Mode, OFlags, fchmod, openat};

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

impl StoreDirectory {
    /// Stream a complete representation set into a
    /// single anonymous inode before atomic publication.
    ///
    /// The first representation is the default.
    ///
    /// No payload data is buffered in its entirety.
    /// A failed input leaves the previous selection intact.
    pub fn copy_bundle<R: Read>(
        &self,
        name: &str,
        inputs: Vec<(MediaType, R)>,
    ) -> io::Result<BundleIndex> {
        self.copy_bundle_with_history(name, inputs, HistoryPolicy::Configured)
    }

    /// Publish a representation bundle with explicit
    /// history eligibility.
    pub fn copy_bundle_with_history<R: Read>(
        &self,
        name: &str,
        inputs: Vec<(MediaType, R)>,
        history: HistoryPolicy,
    ) -> io::Result<BundleIndex> {
        self.copy_bundle_inner(name, inputs, None, history)?
            .ok_or_else(|| io::Error::other("Unconditional publication unexpectedly declined"))
    }

    /// Publish only if the expected selection state
    /// remains current at the atomic commit boundary.
    ///
    /// expected=None requires an absent selection.
    ///
    /// Ok(None) indicates a concurrent state change.
    /// The prepared publication is discarded.
    /// No replacement or selection event is generated.
    pub fn copy_bundle_if<R: Read>(
        &self,
        name: &str,
        expected: Option<PayloadId>,
        inputs: Vec<(MediaType, R)>,
    ) -> io::Result<Option<BundleIndex>> {
        self.copy_bundle_if_with_history(name, expected, inputs, HistoryPolicy::Configured)
    }

    /// Conditional publication with explicit
    /// history eligibility.
    pub fn copy_bundle_if_with_history<R: Read>(
        &self,
        name: &str,
        expected: Option<PayloadId>,
        inputs: Vec<(MediaType, R)>,
        history: HistoryPolicy,
    ) -> io::Result<Option<BundleIndex>> {
        self.copy_bundle_inner(name, inputs, Some(expected), history)
    }

    fn copy_bundle_inner<R: Read>(
        &self,
        name: &str,
        inputs: Vec<(MediaType, R)>,
        condition: Option<Option<PayloadId>>,
        history: HistoryPolicy,
    ) -> io::Result<Option<BundleIndex>> {
        let entry = selection_entry(name)?;

        let id = PayloadId::generate().map_err(|error| io::Error::other(error.to_string()))?;

        // Validate names, duplicate declarations and
        // directory length before consuming any payload.
        let preliminary = BundleIndex::new(
            id,
            inputs
                .iter()
                .map(|(media_type, _)| Representation {
                    media_type: media_type.clone(),
                    integrity: ContentIntegrity {
                        size: 0,
                        sha256: ContentDigest::from_bytes([0; 32]),
                    },
                })
                .collect(),
        )?;

        let descriptor = openat(
            self,
            ".",
            OFlags::WRONLY | OFlags::TMPFILE | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o600),
        )?;

        fchmod(&descriptor, Mode::from_bits_truncate(0o600))?;

        let mut file = File::from(descriptor);

        // Reserve the directory prefix. Actual directory
        // bytes are written after all hashes are known.
        file.seek(SeekFrom::Start(preliminary.directory_size()))?;

        let mut representations = Vec::new();

        for (media_type, source) in inputs {
            let integrity = transfer_stream(source, &mut file)?;

            representations.push(Representation {
                media_type,
                integrity,
            });
        }

        let index = BundleIndex::new(id, representations)?;

        if index.directory_size() != preliminary.directory_size() {
            return Err(io::Error::other("Representation directory size changed"));
        }

        // Check the completed logical payload layout.
        if file.stream_position()? != index.total_size() {
            return Err(io::Error::other("Representation bundle length mismatch"));
        }

        file.seek(SeekFrom::Start(0))?;

        index.write(&mut file)?;

        if file.stream_position()? != index.directory_size() {
            return Err(io::Error::other(
                "Representation directory encoding mismatch",
            ));
        }

        // Necessary when every representation is empty.
        file.set_len(index.total_size())?;

        file.sync_all()?;

        match condition {
            Some(expected) => {
                if !self.replace_selection_entry_if(name, &entry, &file, expected, history)? {
                    return Ok(None);
                }
            }

            None => {
                self.replace_selection_entry(&entry, &file, history)?;
            }
        }

        Ok(Some(index))
    }
}

/// Calculate the structural overhead of a representation set.
pub fn representation_overhead(declarations: &[MediaType]) -> io::Result<u64> {
    let mut total = HEADER_SIZE;

    for declaration in declarations {
        total = total
            .checked_add(ENTRY_PREFIX_SIZE)
            .and_then(|value| value.checked_add(declaration.as_str().len() as u64))
            .ok_or_else(|| io::Error::other("Representation directory length overflow"))?;
    }

    Ok(total)
}

/// A validated, opened bundle snapshot.
///
/// The descriptor remains associated with the same
/// original inode even if the selection is replaced.
pub struct BundleReader {
    file: File,
    index: BundleIndex,
}

impl BundleReader {
    /// History eligibility of this retained inode.
    pub fn history_policy(&self) -> io::Result<HistoryPolicy> {
        crate::publication_privacy::read(&self.file)
    }

    pub fn index(&self) -> &BundleIndex {
        &self.index
    }

    /// Seek directly to a representation and expose
    /// only its original payload bytes.
    pub fn representation(
        &mut self,
        requested: Option<&MediaType>,
    ) -> io::Result<io::Take<&mut File>> {
        let location = match requested {
            Some(media_type) => self.index.find(media_type).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Requested MIME representation is unavailable",
                )
            })?,

            None => self.index.default_representation(),
        };

        self.file.seek(SeekFrom::Start(location.offset))?;

        Ok((&mut self.file).take(location.representation.integrity.size))
    }

    /// Independently verify the selected representation.
    pub fn verify(&mut self, requested: Option<&MediaType>) -> io::Result<ContentIntegrity> {
        let expected = match requested {
            Some(media_type) => {
                self.index
                    .find(media_type)
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            "Requested MIME representation is unavailable",
                        )
                    })?
                    .representation
                    .integrity
            }

            None => self.index.default_representation().representation.integrity,
        };

        let actual = catcopy_core::inspect_stream(self.representation(requested)?)?;

        if actual != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Representation integrity mismatch",
            ));
        }

        Ok(actual)
    }
}

impl StoreDirectory {
    pub fn open_bundle(&self, name: &str) -> io::Result<BundleReader> {
        if name == "clipboard" {
            return match self.open_selection_snapshot(name)? {
                crate::SelectionSnapshot::Bundle(reader) => Ok(reader),

                crate::SelectionSnapshot::Single(_) => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Selection does not contain a representation bundle",
                )),
            };
        }

        let entry = selection_entry(name)?;

        let file = self.open_payload_file(&entry, false)?;

        BundleReader::from_file(file)
    }
}

impl BundleReader {
    pub(crate) fn from_file(mut file: File) -> io::Result<Self> {
        let length = file.metadata()?.len();

        let index = BundleIndex::read(&mut file, length)?;

        Ok(Self { file, index })
    }
}

impl BundleReader {
    pub(crate) fn into_representation_reader(
        self,
        requested: Option<&catcopy_core::MediaType>,
    ) -> io::Result<crate::RepresentationReader> {
        self.representation_reader(requested)
    }

    pub(crate) fn representation_reader(
        &self,
        requested: Option<&catcopy_core::MediaType>,
    ) -> io::Result<crate::RepresentationReader> {
        let location = match requested {
            Some(media_type) => self.index.find(media_type).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "Requested MIME representation is unavailable",
                )
            })?,

            None => self.index.default_representation(),
        };

        crate::RepresentationReader::new(
            self.file.try_clone()?,
            location.offset,
            location.representation.integrity.size,
        )
    }
}
