use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use rustix::fs::{XattrFlags, setxattr};

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;

const ATTRIBUTE: &str = "user.jarri.catcopy.history";

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn private_single_snapshot_retains_policy_after_replacement() {
    let (_directory, store) = fixture();

    let original = store
        .copy_selection_with_history(
            "clipboard",
            &b"private fixture"[..],
            PayloadKind::Bytes,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let retained = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(retained.id(), original.id);

    assert_eq!(retained.history_policy().unwrap(), HistoryPolicy::Exclude,);

    store
        .copy_selection(
            "clipboard",
            &b"ordinary replacement"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    assert_eq!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .history_policy()
            .unwrap(),
        HistoryPolicy::Configured,
    );

    assert_eq!(retained.history_policy().unwrap(), HistoryPolicy::Exclude,);

    let mut bytes = Vec::new();

    retained.paste(None, &mut bytes).unwrap();

    assert_eq!(bytes, b"private fixture");
}

#[test]
fn private_typed_snapshot_survives_clear() {
    let (_directory, store) = fixture();

    let media: MediaType = "application/json".parse().unwrap();

    store
        .copy_typed_selection_with_history(
            "clipboard",
            &b"{\"private\":true}"[..],
            PayloadKind::Bytes,
            &media,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let retained = store.open_selection_snapshot("clipboard").unwrap();

    store.clear_selection("clipboard").unwrap();

    assert_eq!(retained.history_policy().unwrap(), HistoryPolicy::Exclude,);

    let mut bytes = Vec::new();

    retained.paste(Some(&media), &mut bytes).unwrap();

    assert_eq!(bytes, b"{\"private\":true}");
}

#[test]
fn private_bundle_retains_policy_after_consumption() {
    let (_directory, store) = fixture();

    let plain: MediaType = "text/plain".parse().unwrap();
    let html: MediaType = "text/html".parse().unwrap();

    let index = store
        .copy_bundle_with_history(
            "clipboard",
            vec![
                (plain, &b"private bundle"[..]),
                (html.clone(), &b"<b>private bundle</b>"[..]),
            ],
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let snapshot = store
        .take_selection("clipboard", Some(index.id), Some(&html))
        .unwrap();

    assert_eq!(snapshot.history_policy().unwrap(), HistoryPolicy::Exclude,);

    let mut bytes = Vec::new();

    snapshot.paste(Some(&html), &mut bytes).unwrap();

    assert_eq!(bytes, b"<b>private bundle</b>");

    assert!(store.open_selection_snapshot("clipboard").is_err());
}

#[test]
fn declined_private_conditional_publication_changes_nothing() {
    let (_directory, store) = fixture();

    let original = store
        .copy_selection("clipboard", &b"ordinary baseline"[..], PayloadKind::Bytes)
        .unwrap();

    let media: MediaType = "text/plain".parse().unwrap();

    let result = store
        .copy_bundle_if_with_history(
            "clipboard",
            None,
            vec![(media, &b"declined fixture"[..])],
            HistoryPolicy::Exclude,
        )
        .unwrap();

    assert!(result.is_none());

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), original.id);

    assert_eq!(
        snapshot.history_policy().unwrap(),
        HistoryPolicy::Configured,
    );
}

#[test]
fn accepted_private_conditional_bundle_retains_policy() {
    let (_directory, store) = fixture();

    let original = store
        .copy_selection("clipboard", &b"ordinary baseline"[..], PayloadKind::Bytes)
        .unwrap();

    let media: MediaType = "text/plain".parse().unwrap();

    let result = store
        .copy_bundle_if_with_history(
            "clipboard",
            Some(original.id),
            vec![(media, &b"private replacement"[..])],
            HistoryPolicy::Exclude,
        )
        .unwrap()
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), result.id);

    assert_eq!(snapshot.history_policy().unwrap(), HistoryPolicy::Exclude,);
}

#[test]
fn ordinary_legacy_inode_has_configured_policy() {
    let (directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"legacy fixture"[..], PayloadKind::Bytes)
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let _ = path;

    assert_eq!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .history_policy()
            .unwrap(),
        HistoryPolicy::Configured,
    );
}

#[test]
fn malformed_privacy_is_not_interpreted_as_configured() {
    let (directory, store) = fixture();

    store
        .copy_selection(
            "clipboard",
            &b"malformed attribute fixture"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    for value in [
        &b""[..],
        &b"unknown"[..],
        &b"configured"[..],
        &b"exclude\0"[..],
    ] {
        setxattr(&path, ATTRIBUTE, value, XattrFlags::empty()).unwrap();

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(
            snapshot.history_policy().unwrap_err().kind(),
            io::ErrorKind::InvalidData,
        );
    }

    setxattr(&path, ATTRIBUTE, &[0_u8; 128], XattrFlags::empty()).unwrap();

    assert!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .history_policy()
            .is_err()
    );
}

#[test]
fn named_selection_privacy_is_independent() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"ordinary clipboard"[..], PayloadKind::Bytes)
        .unwrap();

    store
        .copy_selection_with_history(
            "fixture",
            &b"private named selection"[..],
            PayloadKind::Bytes,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    assert_eq!(
        store
            .open_selection_snapshot("fixture")
            .unwrap()
            .history_policy()
            .unwrap(),
        HistoryPolicy::Exclude,
    );

    assert_eq!(
        store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .history_policy()
            .unwrap(),
        HistoryPolicy::Configured,
    );
}
