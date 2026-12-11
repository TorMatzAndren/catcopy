use catcopy_core::{MediaType, PayloadKind};

use catcopy_store::{SelectionEvent, StoreDirectory};

use std::fs;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn idle_subscription_has_no_events() {
    let (_directory, store) = fixture();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    assert!(subscription.drain().unwrap().is_empty());
}

#[test]
fn native_copy_generates_change_event() {
    let (_directory, store) = fixture();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    store
        .copy_selection("clipboard", &b"first"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(subscription.drain().unwrap(), vec![SelectionEvent::Changed]);

    store
        .copy_selection("clipboard", &b"second"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(subscription.drain().unwrap(), vec![SelectionEvent::Changed]);
}

#[test]
fn clearing_generates_removal_event() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"content"[..], PayloadKind::Bytes)
        .unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    store.clear_selection("clipboard").unwrap();

    assert_eq!(subscription.drain().unwrap(), vec![SelectionEvent::Cleared]);

    store.clear_selection("clipboard").unwrap();

    assert!(subscription.drain().unwrap().is_empty());
}

#[test]
fn unrelated_selections_are_isolated() {
    let (_directory, store) = fixture();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    store
        .copy_selection("research", &b"research data"[..], PayloadKind::Bytes)
        .unwrap();

    store.clear_selection("research").unwrap();

    assert!(subscription.drain().unwrap().is_empty());
}

#[test]
fn artifact_publication_does_not_notify_clipboard() {
    let (_directory, store) = fixture();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    let metadata = store
        .publish(&b"independent artifact"[..], PayloadKind::Artifact)
        .unwrap();

    store.remove(metadata.id).unwrap();

    assert!(subscription.drain().unwrap().is_empty());
}

#[test]
fn bundle_publication_generates_one_change() {
    let (_directory, store) = fixture();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    let plain: MediaType = "text/plain".parse().unwrap();

    let html: MediaType = "text/html".parse().unwrap();

    store
        .copy_bundle(
            "clipboard",
            vec![(plain, &b"Jarri"[..]), (html, &b"<b>Jarri</b>"[..])],
        )
        .unwrap();

    assert_eq!(subscription.drain().unwrap(), vec![SelectionEvent::Changed]);
}

#[test]
fn paste_does_not_generate_change_event() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"content"[..], PayloadKind::Bytes)
        .unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    let mut output = Vec::new();

    store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .paste(None, &mut output)
        .unwrap();

    assert_eq!(output, b"content");

    assert!(subscription.drain().unwrap().is_empty());
}

#[test]
fn independent_subscribers_receive_notifications() {
    let (_directory, store) = fixture();

    let mut first = store.subscribe_selection("clipboard").unwrap();

    let mut second = store.subscribe_selection("clipboard").unwrap();

    store
        .copy_selection("clipboard", &b"shared notification"[..], PayloadKind::Bytes)
        .unwrap();

    assert_eq!(first.drain().unwrap(), vec![SelectionEvent::Changed]);

    assert_eq!(second.drain().unwrap(), vec![SelectionEvent::Changed]);

    drop(first);

    store.clear_selection("clipboard").unwrap();

    assert_eq!(second.drain().unwrap(), vec![SelectionEvent::Cleared]);
}

#[test]
fn invalid_selection_cannot_be_subscribed() {
    let (_directory, store) = fixture();

    assert!(store.subscribe_selection("../outside").is_err());
}

#[test]
fn moved_store_invalidates_subscription() {
    let (directory, _store) = fixture();

    let original = directory.path().join("original");
    let renamed = directory.path().join("renamed");

    fs::create_dir(&original).unwrap();

    fs::set_permissions(&original, fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(&original).unwrap();

    let mut subscription = store.subscribe_selection("clipboard").unwrap();

    fs::rename(&original, &renamed).unwrap();

    assert!(
        subscription
            .drain()
            .unwrap()
            .contains(&SelectionEvent::Invalidated)
    );

    assert!(subscription.drain().is_err());
}
