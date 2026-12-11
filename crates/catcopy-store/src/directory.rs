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

impl StoreDirectory {
    /// Open the default per-user transient clipboard store.
    ///
    /// The canonical Linux runtime directory is preferred,
    /// independently of graphical or session environment.
    ///
    /// A missing runtime directory permits a /tmp fallback.
    /// An insecure runtime directory does not.
    pub fn open_default() -> io::Result<Self> {
        let uid = geteuid().as_raw();

        let runtime = format!("/run/user/{uid}");

        match Self::open(&runtime) {
            Ok(parent) => Self::open_or_create_child(&parent.descriptor, "catcopy"),

            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Self::open_temporary_default(uid)
            }

            Err(error) => Err(error),
        }
    }

    fn open_temporary_default(uid: u32) -> io::Result<Self> {
        let descriptor = open(
            "/tmp",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        let stat = fstat(&descriptor)?;

        // The shared fallback parent must be root-owned
        // and sticky, preventing other unprivileged users
        // from replacing our directory entry.
        if stat.st_uid != 0 || stat.st_mode & 0o7777 != 0o1777 {
            return Err(denied("Unsafe shared temporary directory"));
        }

        let name = format!("catcopy-native-{uid}");

        Self::open_or_create_child(&descriptor, &name)
    }

    /// Create or open a fixed child of an already
    /// qualified directory descriptor.
    fn open_or_create_child(parent: &OwnedFd, name: &str) -> io::Result<Self> {
        match rustix::fs::mkdirat(parent, name, Mode::from_bits_truncate(0o700)) {
            Ok(()) => {}

            Err(rustix::io::Errno::EXIST) => {}

            Err(error) => return Err(error.into()),
        }

        let descriptor = openat(
            parent,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;

        validate_store(&descriptor, geteuid().as_raw())?;

        Ok(Self { descriptor })
    }
}

#[cfg(test)]
mod default_store_tests {
    use super::*;

    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    fn fixture() -> (tempfile::TempDir, StoreDirectory) {
        let directory = tempfile::tempdir().unwrap();

        fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

        let parent = StoreDirectory::open(directory.path()).unwrap();

        (directory, parent)
    }

    #[test]
    fn default_child_is_created_privately() {
        let (directory, parent) = fixture();

        let child = StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy").unwrap();

        let stat = fstat(&child).unwrap();

        assert_eq!(stat.st_mode & 0o7777, 0o700);
        assert_eq!(stat.st_uid, geteuid().as_raw());

        assert!(directory.path().join("catcopy").is_dir());
    }

    #[test]
    fn default_child_is_reused() {
        let (_directory, parent) = fixture();

        let first = StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy").unwrap();

        let second = StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy").unwrap();

        let a = fstat(&first).unwrap();
        let b = fstat(&second).unwrap();

        assert_eq!(a.st_ino, b.st_ino);
        assert_eq!(a.st_dev, b.st_dev);
    }

    #[test]
    fn insecure_existing_child_is_not_repaired() {
        let (directory, parent) = fixture();

        let path = directory.path().join("catcopy");

        fs::create_dir(&path).unwrap();

        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();

        assert!(StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy",).is_err());

        assert_eq!(fs::metadata(path).unwrap().mode() & 0o7777, 0o755);
    }

    #[test]
    fn default_child_symlink_is_refused() {
        let (directory, parent) = fixture();

        let actual = directory.path().join("actual");

        fs::create_dir(&actual).unwrap();

        fs::set_permissions(&actual, fs::Permissions::from_mode(0o700)).unwrap();

        symlink(&actual, directory.path().join("catcopy")).unwrap();

        assert!(StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy",).is_err());
    }

    #[test]
    fn default_child_regular_file_is_preserved() {
        let (directory, parent) = fixture();

        let path = directory.path().join("catcopy");

        fs::write(&path, b"existing data").unwrap();

        assert!(StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy",).is_err());

        assert_eq!(fs::read(path).unwrap(), b"existing data");
    }

    #[test]
    fn child_creation_uses_retained_parent_descriptor() {
        let (directory, _parent) = fixture();

        let original = directory.path().join("original");
        let renamed = directory.path().join("renamed");

        fs::create_dir(&original).unwrap();

        fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();

        let parent = StoreDirectory::open(&original).unwrap();

        fs::rename(&original, &renamed).unwrap();
        fs::create_dir(&original).unwrap();

        StoreDirectory::open_or_create_child(&parent.descriptor, "catcopy").unwrap();

        assert!(renamed.join("catcopy").is_dir());
        assert!(!original.join("catcopy").exists());
    }
}
