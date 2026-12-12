//! Publication-scoped privacy bound to the payload inode.
//!
//! The attribute is established before atomic selection
//! replacement. It is not a mutable global preference.

use crate::HistoryPolicy;

use rustix::fs::{XattrFlags, fgetxattr, fsetxattr};

use std::fs::File;
use std::io;

const ATTRIBUTE: &str = "user.jarri.catcopy.history";
const EXCLUDED: &[u8] = b"exclude";

/// Establish explicit exclusion on a completed anonymous
/// inode before it becomes visible through the store.
pub(crate) fn prepare(file: &File, history: HistoryPolicy) -> io::Result<()> {
    if history == HistoryPolicy::Exclude {
        fsetxattr(file, ATTRIBUTE, EXCLUDED, XattrFlags::CREATE)?;

        // Preserve the established file synchronization
        // contract after changing inode metadata.
        file.sync_all()?;
    }

    Ok(())
}

/// Read policy from the actual retained payload descriptor.
///
/// Missing attributes are compatible with ordinary legacy
/// publications. Malformed attributes and filesystem
/// errors are never silently interpreted as eligibility.
pub(crate) fn read(file: &File) -> io::Result<HistoryPolicy> {
    let mut buffer = [0_u8; 16];

    match fgetxattr(file, ATTRIBUTE, &mut buffer[..]) {
        Ok(length) if &buffer[..length] == EXCLUDED => Ok(HistoryPolicy::Exclude),

        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid publication privacy attribute",
        )),

        Err(rustix::io::Errno::NODATA) => Ok(HistoryPolicy::Configured),

        Err(error) => Err(error.into()),
    }
}
