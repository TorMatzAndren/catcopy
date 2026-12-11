use catcopy_store::StoreDirectory;

use rustix::fs::fstat;

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

fn private_directory(path: &std::path::Path) {
    fs::create_dir(path).unwrap();

    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn private_directory_is_accepted() {
    let fixture = tempfile::tempdir().unwrap();

    let path = fixture.path().join("store");

    private_directory(&path);

    let store = StoreDirectory::open(&path).unwrap();

    let stat = fstat(&store).unwrap();

    assert_eq!(stat.st_mode & 0o7777, 0o700);
}

#[test]
fn relative_path_is_refused() {
    let error = StoreDirectory::open("store").unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn root_directory_is_refused() {
    assert!(StoreDirectory::open("/").is_err());
}

#[test]
fn missing_directory_is_not_created() {
    let fixture = tempfile::tempdir().unwrap();

    let path = fixture.path().join("missing");

    assert!(StoreDirectory::open(&path).is_err());
    assert!(!path.exists());
}

#[test]
fn regular_file_is_refused() {
    let fixture = tempfile::tempdir().unwrap();

    let path = fixture.path().join("file");

    fs::write(&path, b"not a directory").unwrap();

    assert!(StoreDirectory::open(path).is_err());
}

#[test]
fn insecure_store_permissions_are_refused() {
    let fixture = tempfile::tempdir().unwrap();

    let path = fixture.path().join("store");

    private_directory(&path);

    for mode in [0o755, 0o770, 0o777, 0o750] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();

        assert!(StoreDirectory::open(&path).is_err());
    }
}

#[test]
fn final_symlink_is_refused() {
    let fixture = tempfile::tempdir().unwrap();

    let actual = fixture.path().join("actual");
    let alias = fixture.path().join("alias");

    private_directory(&actual);

    symlink(&actual, &alias).unwrap();

    assert!(StoreDirectory::open(alias).is_err());
}

#[test]
fn ancestor_symlink_is_refused() {
    let fixture = tempfile::tempdir().unwrap();

    let actual = fixture.path().join("actual");
    let alias = fixture.path().join("alias");

    private_directory(&actual);
    private_directory(&actual.join("store"));

    symlink(&actual, &alias).unwrap();

    assert!(StoreDirectory::open(alias.join("store")).is_err());
}

#[test]
fn replaceable_ancestor_is_refused() {
    let fixture = tempfile::tempdir().unwrap();

    let parent = fixture.path().join("unsafe");

    private_directory(&parent);
    private_directory(&parent.join("store"));

    fs::set_permissions(&parent, fs::Permissions::from_mode(0o777)).unwrap();

    assert!(StoreDirectory::open(parent.join("store")).is_err());
}

#[test]
fn parent_traversal_is_refused() {
    let fixture = tempfile::tempdir().unwrap();

    private_directory(&fixture.path().join("store"));

    let path = fixture.path().join("store/../store");

    assert!(StoreDirectory::open(path).is_err());
}

#[test]
fn descriptor_survives_path_replacement() {
    let fixture = tempfile::tempdir().unwrap();

    let original = fixture.path().join("store");
    let renamed = fixture.path().join("renamed");

    private_directory(&original);

    let store = StoreDirectory::open(&original).unwrap();

    let before = fstat(&store).unwrap();

    fs::rename(&original, &renamed).unwrap();

    private_directory(&original);

    let after = fstat(&store).unwrap();

    assert_eq!(before.st_ino, after.st_ino);
    assert_eq!(before.st_dev, after.st_dev);

    assert_eq!(after.st_ino, fs::metadata(&renamed).unwrap().ino());

    assert_ne!(after.st_ino, fs::metadata(&original).unwrap().ino());
}
