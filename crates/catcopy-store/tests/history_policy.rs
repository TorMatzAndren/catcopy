use catcopy_core::PayloadKind;
use catcopy_store::{HistoryPolicy, StoreDirectory};

use std::fs;
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let policy = directory.path().join(".observation-policy");

    fs::write(&policy, "CCOR1 1048576 128\n").unwrap();

    fs::set_permissions(policy, fs::Permissions::from_mode(0o600)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

#[test]
fn excluded_copy_remains_available_without_history() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_selection_with_history(
            "clipboard",
            &b"synthetic excluded content"[..],
            PayloadKind::Bytes,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    assert!(store.pending_observations().unwrap().is_empty());

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), publication.id,);

    let mut output = Vec::new();

    snapshot.paste(None, &mut output).unwrap();

    assert_eq!(output, b"synthetic excluded content",);
}

#[test]
fn exclusion_is_not_a_global_policy_change() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"ordinary first"[..], PayloadKind::Bytes)
        .unwrap();

    let excluded = store
        .copy_selection_with_history(
            "clipboard",
            &b"excluded fixture"[..],
            PayloadKind::Bytes,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let last = store
        .copy_selection("clipboard", &b"ordinary last"[..], PayloadKind::Bytes)
        .unwrap();

    let pending = store.pending_observations().unwrap();

    assert_eq!(pending.len(), 2);
    assert!(pending.contains(&first.id));
    assert!(pending.contains(&last.id));
    assert!(!pending.contains(&excluded.id));
}

#[test]
fn excluded_typed_publication_preserves_media_type() {
    let (_directory, store) = fixture();

    let media = "text/plain;charset=utf-8".parse().unwrap();

    let publication = store
        .copy_typed_selection_with_history(
            "clipboard",
            &b"typed excluded fixture"[..],
            PayloadKind::Text,
            &media,
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), publication.id,);

    assert_eq!(snapshot.media_types(), vec!["text/plain;charset=utf-8"],);

    assert!(store.pending_observations().unwrap().is_empty());
}

#[test]
fn excluded_bundle_preserves_all_representations() {
    let (_directory, store) = fixture();

    let publication = store
        .copy_bundle_with_history(
            "clipboard",
            vec![
                ("text/plain".parse().unwrap(), &b"plain fixture"[..]),
                ("text/html".parse().unwrap(), &b"<b>fixture</b>"[..]),
            ],
            HistoryPolicy::Exclude,
        )
        .unwrap();

    let snapshot = store.open_selection_snapshot("clipboard").unwrap();

    assert_eq!(snapshot.id(), publication.id);

    assert_eq!(snapshot.media_types().len(), 2,);

    assert!(store.pending_observations().unwrap().is_empty());
}

#[test]
fn excluded_conditional_publication_remains_conditional() {
    let (_directory, store) = fixture();

    let first = store
        .copy_selection("clipboard", &b"initial fixture"[..], PayloadKind::Bytes)
        .unwrap();

    let accepted = store
        .copy_bundle_if_with_history(
            "clipboard",
            Some(first.id),
            vec![("text/plain".parse().unwrap(), &b"excluded replacement"[..])],
            HistoryPolicy::Exclude,
        )
        .unwrap()
        .unwrap();

    let declined = store
        .copy_bundle_if_with_history(
            "clipboard",
            Some(first.id),
            vec![("text/plain".parse().unwrap(), &b"stale replacement"[..])],
            HistoryPolicy::Exclude,
        )
        .unwrap();

    assert!(declined.is_none());

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        accepted.id,
    );

    assert_eq!(store.pending_observations().unwrap(), vec![first.id],);
}

#[test]
fn concurrent_exclusion_does_not_affect_other_publishers() {
    let (_directory, store) = fixture();

    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..32)
            .map(|number| {
                let store = &store;

                scope.spawn(move || {
                    let policy = if number % 2 == 0 {
                        HistoryPolicy::Configured
                    } else {
                        HistoryPolicy::Exclude
                    };

                    let bytes = format!("concurrent fixture {number}");

                    let publication = store
                        .copy_selection_with_history(
                            "clipboard",
                            bytes.as_bytes(),
                            PayloadKind::Bytes,
                            policy,
                        )
                        .unwrap();

                    (publication.id, policy)
                })
            })
            .collect();

        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });

    let pending = store.pending_observations().unwrap();

    assert_eq!(pending.len(), 16);

    for (id, policy) in results {
        assert_eq!(pending.contains(&id), policy == HistoryPolicy::Configured,);
    }
}

#[test]
fn excluded_content_does_not_consume_history_budget() {
    let (directory, store) = fixture();

    fs::write(
        directory.path().join(".observation-policy"),
        "CCOR1 1048576 1\n",
    )
    .unwrap();

    for _ in 0..8 {
        store
            .copy_selection_with_history(
                "clipboard",
                &b"excluded fixture"[..],
                PayloadKind::Bytes,
                HistoryPolicy::Exclude,
            )
            .unwrap();
    }

    let publication = store
        .copy_selection(
            "clipboard",
            &b"ordinary retained fixture"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    assert_eq!(store.pending_observations().unwrap(), vec![publication.id],);
}
