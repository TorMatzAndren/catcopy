use catcopy_core::{MediaType, PayloadKind};
use catcopy_store::{RepresentationReader, StoreDirectory};

use catcopy_wayland::outgoing::{Progress, SCRATCH_SIZE, Transfer};

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::{OFlags, fcntl_getfl};
use rustix::pipe::{PipeFlags, pipe_with};

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

fn publish(store: &StoreDirectory, payload: &[u8]) -> RepresentationReader {
    store
        .copy_selection("clipboard", payload, PayloadKind::Bytes)
        .unwrap();

    store
        .open_selection_snapshot("clipboard")
        .unwrap()
        .into_representation_reader(None)
        .unwrap()
}

fn transfer(reader: RepresentationReader) -> (Transfer, File) {
    let (receive, send) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK).unwrap();

    (Transfer::new(reader, send).unwrap(), File::from(receive))
}

fn drain(source: &mut File, output: &mut Vec<u8>) -> bool {
    let mut buffer = [0_u8; SCRATCH_SIZE];

    loop {
        match source.read(&mut buffer) {
            Ok(0) => return true,

            Ok(count) => {
                output.extend_from_slice(&buffer[..count]);
            }

            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }

            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                return false;
            }

            Err(error) => panic!("{error}"),
        }
    }
}

fn complete(mut transfer: Transfer, mut receive: File) -> Vec<u8> {
    let mut scratch = [0_u8; SCRATCH_SIZE];
    let mut output = Vec::new();

    for _ in 0..65536 {
        let _ = drain(&mut receive, &mut output);

        match transfer.step(&mut scratch).unwrap() {
            Progress::Complete => {
                assert_eq!(transfer.remaining(), 0);

                drop(transfer);

                assert!(drain(&mut receive, &mut output,));

                return output;
            }

            Progress::Advanced(_) => {}

            Progress::Blocked => {
                let mut descriptors = [PollFd::new(&transfer, PollFlags::OUT)];

                let timeout = rustix::event::Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };

                assert_eq!(poll(&mut descriptors, Some(&timeout),).unwrap(), 1,);
            }

            Progress::Disconnected => {
                panic!("Unexpected disconnection");
            }
        }
    }

    panic!("Transfer failed to complete");
}

#[test]
fn descriptor_becomes_nonblocking() {
    let (_directory, store) = fixture();

    let reader = publish(&store, b"fixture");

    let (_receive, send) = pipe_with(PipeFlags::CLOEXEC).unwrap();

    let transfer = Transfer::new(reader, send).unwrap();

    assert!(fcntl_getfl(&transfer).unwrap().contains(OFlags::NONBLOCK));
}

#[test]
fn exact_binary_transfer() {
    let (_directory, store) = fixture();

    let payload = b"\0\xff\xfeexact bytes\n";

    let (sender, receiver) = transfer(publish(&store, payload));

    assert_eq!(complete(sender, receiver), payload,);
}

#[test]
fn empty_representation_closes_cleanly() {
    let (_directory, store) = fixture();

    let (sender, receiver) = transfer(publish(&store, b""));

    assert!(complete(sender, receiver).is_empty());
}

#[test]
fn large_payload_and_partial_writes() {
    let (_directory, store) = fixture();

    let payload = (0..256_u32)
        .map(|value| value as u8)
        .collect::<Vec<_>>()
        .repeat(65536);

    let (sender, receiver) = transfer(publish(&store, &payload));

    assert_eq!(complete(sender, receiver), payload,);
}

#[test]
fn backpressure_preserves_exact_offset() {
    let (_directory, store) = fixture();

    let payload = vec![47_u8; 1048576];

    let (mut sender, mut receiver) = transfer(publish(&store, &payload));

    let mut scratch = [0_u8; SCRATCH_SIZE];
    let mut output = Vec::new();

    let mut blocked = false;

    for _ in 0..1024 {
        match sender.step(&mut scratch).unwrap() {
            Progress::Advanced(count) => {
                assert!(count <= SCRATCH_SIZE);
            }

            Progress::Blocked => {
                blocked = true;
                break;
            }

            other => panic!("{other:?}"),
        }
    }

    assert!(blocked);
    assert!(sender.sent() > 0);
    assert!(sender.remaining() > 0);

    let offset = sender.sent();

    assert_eq!(sender.step(&mut scratch).unwrap(), Progress::Blocked,);

    assert_eq!(sender.sent(), offset);

    assert!(!drain(&mut receiver, &mut output,));

    assert_eq!(output.len() as u64, offset,);

    output.extend(complete(sender, receiver));

    assert_eq!(output, payload);
}

#[test]
fn blocked_recipient_does_not_block_another() {
    let (_directory, store) = fixture();

    let large = vec![13_u8; 1048576];

    let (mut first, first_receiver) = transfer(publish(&store, &large));

    let mut scratch = [0_u8; SCRATCH_SIZE];
    let mut blocked = false;

    for _ in 0..1024 {
        if first.step(&mut scratch).unwrap() == Progress::Blocked {
            blocked = true;
            break;
        }
    }

    assert!(blocked);

    let payload = b"independent recipient";

    let (second, second_receiver) = transfer(publish(&store, payload));

    assert_eq!(complete(second, second_receiver), payload,);

    assert_eq!(first.step(&mut scratch).unwrap(), Progress::Blocked,);

    drop(first_receiver);

    assert_eq!(first.step(&mut scratch).unwrap(), Progress::Disconnected,);
}

#[test]
fn recipient_disconnect_is_local() {
    let (_directory, store) = fixture();

    let payload = b"retained publication";

    let reader = publish(&store, payload);

    let (mut first, first_receiver) = transfer(reader.try_clone().unwrap());

    let (second, second_receiver) = transfer(reader);

    drop(first_receiver);

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert_eq!(first.step(&mut scratch).unwrap(), Progress::Disconnected,);

    assert_eq!(first.sent(), 0);

    assert_eq!(complete(second, second_receiver), payload,);
}

#[test]
fn replacement_and_clear_preserve_active_transfer() {
    let (_directory, store) = fixture();

    let payload = vec![127_u8; 1048576];

    let (mut sender, mut receiver) = transfer(publish(&store, &payload));

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert!(matches!(
        sender.step(&mut scratch).unwrap(),
        Progress::Advanced(_),
    ));

    publish(&store, b"replacement");

    store.clear_selection("clipboard").unwrap();

    let mut output = Vec::new();

    drain(&mut receiver, &mut output);

    output.extend(complete(sender, receiver));

    assert_eq!(output, payload);
}

#[test]
fn independent_bundle_representations() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                ("text/plain".parse().unwrap(), &b"plain text"[..]),
                ("text/html".parse().unwrap(), &b"<b>HTML</b>"[..]),
            ],
        )
        .unwrap();

    let mut transfers = Vec::new();

    for media in ["text/plain", "text/html"] {
        let media: MediaType = media.parse().unwrap();

        let reader = store
            .open_selection_snapshot("clipboard")
            .unwrap()
            .into_representation_reader(Some(&media))
            .unwrap();

        transfers.push(transfer(reader));
    }

    store.clear_selection("clipboard").unwrap();

    let (plain, plain_receiver) = transfers.remove(0);

    let (html, html_receiver) = transfers.remove(0);

    assert_eq!(complete(plain, plain_receiver), b"plain text",);

    assert_eq!(complete(html, html_receiver), b"<b>HTML</b>",);
}

#[test]
fn terminal_transfer_cannot_be_reused() {
    let (_directory, store) = fixture();

    let (mut sender, _receiver) = transfer(publish(&store, b"fixture"));

    let mut scratch = [0_u8; SCRATCH_SIZE];

    assert_eq!(sender.step(&mut scratch).unwrap(), Progress::Complete,);

    assert!(sender.step(&mut scratch).is_err());
}

#[test]
fn partially_consumed_reader_rejected() {
    let (_directory, store) = fixture();

    let mut reader = publish(&store, b"fixture");

    reader.read_exact(&mut [0_u8; 1]).unwrap();

    let (_receive, send) = pipe_with(PipeFlags::CLOEXEC).unwrap();

    assert!(Transfer::new(reader, send).is_err());
}
