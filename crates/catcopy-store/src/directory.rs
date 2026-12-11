//! Native directory authority.
//!
//! Directory traversal rejects symbolic links and
//! untrusted or replaceable parent directories.
//!
//! Subsequent storage operations must use the retained
//! descriptor rather than re-resolve the original path.

use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{Mode, OFlags, fstat, open, openat};
use rustix::process::geteuid;

use std::io;
use std::path::{Component, Path};

#[derive(Debug)]
pub struct StoreDirectory {
    descriptor: OwnedFd,
}

fn denied(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

fn validate_ancestor(descriptor: &OwnedFd, uid: u32) -> io::Result<()> {
    let stat = fstat(descriptor)?;

    if stat.st_uid != 0 && stat.st_uid != uid {
        return Err(denied("Untrusted directory ownership"));
    }

    let mode = stat.st_mode & 0o7777;

    if mode & 0o022 != 0 && mode & 0o1000 == 0 {
        return Err(denied("Replaceable ancestor directory"));
    }

    Ok(())
}

fn validate_store(descriptor: &OwnedFd, uid: u32) -> io::Result<()> {
    let stat = fstat(descriptor)?;

    if stat.st_uid != uid {
        return Err(denied("Store must belong to effective user"));
    }

    if stat.st_mode & 0o7777 != 0o700 {
        return Err(denied("Store permissions must be 0700"));
    }

    Ok(())
}

impl StoreDirectory {
    /// Open an existing private store directory.
    ///
    /// The path must be absolute. No symbolic links,
    /// parent traversal or untrusted ancestors are accepted.
    ///
    /// This operation creates no directories or files.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();

        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Store path must be absolute",
            ));
        }

        let uid = geteuid().as_raw();

        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;

        let mut descriptor = open("/", flags, Mode::empty())?;

        validate_ancestor(&descriptor, uid)?;

        let mut traversed = false;

        for component in path.components() {
            match component {
                Component::RootDir => {}

                Component::Normal(name) => {
                    let next = openat(&descriptor, name, flags, Mode::empty())?;

                    validate_ancestor(&next, uid)?;

                    descriptor = next;
                    traversed = true;
                }

                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Invalid store path component",
                    ));
                }
            }
        }

        if !traversed {
            return Err(denied("Root directory cannot be a payload store"));
        }

        validate_store(&descriptor, uid)?;

        Ok(Self { descriptor })
    }
}

impl AsFd for StoreDirectory {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.descriptor.as_fd()
    }
}
