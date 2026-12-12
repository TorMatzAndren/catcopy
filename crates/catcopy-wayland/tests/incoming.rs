use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{HistoryPolicy, StoreDirectory};

use catcopy_wayland::{
    incoming::{Incoming, Progress},
    outgoing::SCRATCH_SIZE,
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use rustix::fs::{OFlags, fcntl_getfl};

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::thread;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

fn current(store: &StoreDirectory) -> Vec<u8> {
    let mut output = Vec::new();

    store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .paste(None, &mut output)
        .unwrap();

    output
}

fn receive(store: &StoreDirectory, payload: Vec<u8>) -> File {
    let (mut incoming, send) = Incoming::new(store).unwrap();

    let producer = thread::spawn(move || {
        let mut output = File::from(send);

        output.write_all(&payload).unwrap();
    });

    let mut scratch = [0_u8; SCRATCH_SIZE];

    // Bounded readiness waits belong to the test.
    // The production primitive never waits for data.
    for _ in 0..65536 {
        match incoming.step(&mut scratch).unwrap() {
            Progress::Advanced(count) => {
                assert!(count <= SCRATCH_SIZE);
            }

            Progress::Blocked => {
                let mut descriptors = [PollFd::new(&incoming, PollFlags::IN)];

                let timeout = Timespec {
                    tv_sec: 5,
                    tv_nsec: 0,
                };

                assert_eq!(poll(&mut descriptors, Some(&timeout),).unwrap(), 1,);
            }

            Progress::Complete => {
                producer.join().unwrap();

                return incoming.finish().unwrap();
            }
        }
    }

    panic!("Incoming transfer failed to complete");
}

#[test]
fn only_receiver_is_nonblocking() {
    let (_directory, store) = fixture();

    let (incoming, send) = Incoming::new(&store).unwrap();

    assert!(fcntl_getfl(&incoming).unwrap().contains(OFlags::NONBLOCK));

    assert!(!fcntl_getfl(&send).unwrap().contains(OFlags::NONBLOCK));
}

#[test]
fn empty_pipe_yields_without_waiting() {
    let (_directory, store) = fixture();

    let (mut incoming, _send) = Incoming::new(&store).unwrap();

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert_eq!(incoming.step(&mut scratch).unwrap(), Progress::Blocked,);

    assert_eq!(incoming.received(), 0);
}

#[test]
fn incomplete_transfer_cannot_finish() {
    let (_directory, store) = fixture();

    let (incoming, send) = Incoming::new(&store).unwrap();

    let mut output = File::from(send);

    output.write_all(b"partial").unwrap();

    assert!(incoming.finish().is_err());
}

#[test]
fn exact_binary_bytes() {
    let (_directory, store) = fixture();

    let payload = b"\0\xff\xfeexact bytes\n";

    let mut staged = receive(&store, payload.to_vec());

    let mut actual = Vec::new();

    staged.read_to_end(&mut actual).unwrap();

    assert_eq!(actual, payload);
}

#[test]
fn empty_representation_is_valid() {
    let (_directory, store) = fixture();

    let staged = receive(&store, Vec::new());

    assert_eq!(staged.metadata().unwrap().len(), 0);
}

#[test]
fn staged_inode_is_anonymous_and_private() {
    let (directory, store) = fixture();

    let before = fs::read_dir(directory.path()).unwrap().count();

    let staged = receive(&store, b"anonymous fixture".to_vec());

    let metadata = staged.metadata().unwrap();

    assert_eq!(metadata.nlink(), 0);
    assert_eq!(metadata.mode() & 0o777, 0o600);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), before,);
}

#[test]
fn partial_acquisition_preserves_selection() {
    let (_directory, store) = fixture();

    store
        .copy_selection(
            "clipboard",
            &b"accepted publication"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    let (mut incoming, send) = Incoming::new(&store).unwrap();

    let mut output = File::from(send);
    let mut scratch = [0_u8; SCRATCH_SIZE];

    output.write_all(b"partial data").unwrap();

    assert_eq!(incoming.step(&mut scratch).unwrap(), Progress::Advanced(12),);

    assert_eq!(incoming.received(), 12);

    assert_eq!(incoming.step(&mut scratch).unwrap(), Progress::Blocked,);

    assert_eq!(current(&store), b"accepted publication",);

    drop(incoming);

    assert_eq!(current(&store), b"accepted publication",);
}

#[test]
fn independent_sources_do_not_block_each_other() {
    let (_directory, store) = fixture();

    let (mut stalled, _send) = Incoming::new(&store).unwrap();

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert_eq!(stalled.step(&mut scratch).unwrap(), Progress::Blocked,);

    let mut completed = receive(&store, b"independent source".to_vec());

    let mut output = Vec::new();

    completed.read_to_end(&mut output).unwrap();

    assert_eq!(output, b"independent source");

    assert_eq!(stalled.step(&mut scratch).unwrap(), Progress::Blocked,);
}

#[test]
fn large_payload_streams_exactly() {
    let (_directory, store) = fixture();

    let payload = (0..256_u32)
        .map(|value| value as u8)
        .collect::<Vec<_>>()
        .repeat(65536);

    let mut staged = receive(&store, payload.clone());

    assert_eq!(staged.metadata().unwrap().len(), 16 * 1024 * 1024,);

    let mut buffer = [0_u8; SCRATCH_SIZE];

    let mut offset = 0;

    loop {
        let count = staged.read(&mut buffer).unwrap();

        if count == 0 {
            break;
        }

        assert_eq!(&buffer[..count], &payload[offset..offset + count],);

        offset += count;
    }

    assert_eq!(offset, payload.len());
}

#[test]
fn eof_is_terminal() {
    let (_directory, store) = fixture();

    let (mut incoming, send) = Incoming::new(&store).unwrap();

    drop(send);

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert_eq!(incoming.step(&mut scratch).unwrap(), Progress::Complete,);

    assert!(incoming.step(&mut scratch).is_err());

    incoming.finish().unwrap();
}

#[test]
fn completed_representations_commit_atomically() {
    let (_directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"previous selection"[..], PayloadKind::Bytes)
        .unwrap();

    let previous = store.open_selection_snapshot("clipboard").unwrap().id();

    let plain = receive(&store, b"plain representation".to_vec());

    let html = receive(&store, b"<b>HTML representation</b>".to_vec());

    assert_eq!(current(&store), b"previous selection",);

    let publication = store
        .copy_bundle_if_with_history(
            "clipboard",
            Some(previous),
            vec![
                ("text/plain".parse().unwrap(), plain),
                ("text/html".parse().unwrap(), html),
            ],
            HistoryPolicy::Exclude,
        )
        .unwrap()
        .unwrap();

    for (mime, expected) in [
        ("text/plain", &b"plain representation"[..]),
        ("text/html", &b"<b>HTML representation</b>"[..]),
    ] {
        let media: MediaType = mime.parse().unwrap();

        let snapshot = store.open_selection_snapshot("clipboard").unwrap();

        assert_eq!(snapshot.id(), publication.id);

        assert_eq!(snapshot.history_policy().unwrap(), HistoryPolicy::Exclude,);

        let mut actual = Vec::new();

        snapshot.paste(Some(&media), &mut actual).unwrap();

        assert_eq!(actual, expected);
    }
}

#[test]
fn newer_native_publication_rejects_stale_acquisition() {
    let (_directory, store) = fixture();

    let previous = store
        .copy_selection("clipboard", &b"original"[..], PayloadKind::Bytes)
        .unwrap();

    let staged = receive(&store, b"external acquisition".to_vec());

    let newer = store
        .copy_selection(
            "clipboard",
            &b"newer native publication"[..],
            PayloadKind::Bytes,
        )
        .unwrap();

    let result = store
        .copy_bundle_if_with_history(
            "clipboard",
            Some(previous.id),
            vec![("text/plain".parse().unwrap(), staged)],
            HistoryPolicy::Exclude,
        )
        .unwrap();

    assert!(result.is_none());

    assert_eq!(
        store.open_selection_snapshot("clipboard").unwrap().id(),
        newer.id,
    );

    assert_eq!(current(&store), b"newer native publication",);
}
