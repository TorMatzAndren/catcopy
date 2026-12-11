use catcopy_core::{MediaType, PayloadKind, inspect_stream};

use catcopy_store::StoreDirectory;

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;

fn fixture() -> (tempfile::TempDir, StoreDirectory) {
    let directory = tempfile::tempdir().unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    (directory, store)
}

fn mime(value: &str) -> MediaType {
    value.parse().unwrap()
}

fn inputs() -> Vec<(MediaType, &'static [u8])> {
    vec![
        (mime("text/plain"), b"Jarri Research"),
        (mime("text/html"), b"<strong>Jarri Research</strong>"),
        (mime("application/json"), br#"{"text":"Jarri Research"}"#),
    ]
}

#[test]
fn bundle_publication_roundtrip() {
    let (directory, store) = fixture();

    let expected = store.copy_bundle("clipboard", inputs()).unwrap();

    let mut reader = store.open_bundle("clipboard").unwrap();

    assert_eq!(reader.index(), &expected);

    for (media_type, original) in inputs() {
        let mut observed = Vec::new();

        reader
            .representation(Some(&media_type))
            .unwrap()
            .read_to_end(&mut observed)
            .unwrap();

        assert_eq!(observed, original,);

        assert_eq!(
            reader.verify(Some(&media_type),).unwrap(),
            inspect_stream(original).unwrap()
        );
    }

    let mut default = Vec::new();

    reader
        .representation(None)
        .unwrap()
        .read_to_end(&mut default)
        .unwrap();

    assert_eq!(default, b"Jarri Research");

    let files: Vec<_> = fs::read_dir(directory.path()).unwrap().collect();

    assert_eq!(files.len(), 1);

    assert_eq!(
        fs::metadata(directory.path().join(".selection-name-clipboard"),)
            .unwrap()
            .len(),
        expected.total_size()
    );
}

#[test]
fn missing_representation_is_rejected() {
    let (_directory, store) = fixture();

    store.copy_bundle("clipboard", inputs()).unwrap();

    let mut reader = store.open_bundle("clipboard").unwrap();

    assert!(reader.representation(Some(&mime("image/png")),).is_err());
}

#[test]
fn replacement_preserves_complete_previous_bundle() {
    let (directory, store) = fixture();

    store.copy_bundle("clipboard", inputs()).unwrap();

    let mut old = store.open_bundle("clipboard").unwrap();

    store
        .copy_bundle("clipboard", vec![(mime("text/plain"), &b"replacement"[..])])
        .unwrap();

    let mut current = store.open_bundle("clipboard").unwrap();

    let mut original = Vec::new();
    let mut replacement = Vec::new();

    old.representation(Some(&mime("text/html")))
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();

    current
        .representation(None)
        .unwrap()
        .read_to_end(&mut replacement)
        .unwrap();

    assert_eq!(original, b"<strong>Jarri Research</strong>");

    assert_eq!(replacement, b"replacement");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn single_and_bundle_replacement_interoperate() {
    let (directory, store) = fixture();

    store
        .copy_selection("clipboard", &b"single payload"[..], PayloadKind::Bytes)
        .unwrap();

    store.copy_bundle("clipboard", inputs()).unwrap();

    assert!(store.open_bundle("clipboard").is_ok());

    store
        .copy_selection("clipboard", &b"new single payload"[..], PayloadKind::Bytes)
        .unwrap();

    let mut reader = store.open_selection("clipboard").unwrap();

    let mut observed = Vec::new();

    reader.read_to_end(&mut observed).unwrap();

    assert_eq!(observed, b"new single payload");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn duplicate_declarations_preserve_previous_selection() {
    let (directory, store) = fixture();

    store.copy_bundle("clipboard", inputs()).unwrap();

    assert!(
        store
            .copy_bundle(
                "clipboard",
                vec![
                    (mime("text/plain"), &b"a"[..],),
                    (mime("TEXT/PLAIN"), &b"b"[..],),
                ],
            )
            .is_err()
    );

    let reader = store.open_bundle("clipboard").unwrap();

    assert_eq!(reader.index().entries().len(), 3);

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn failed_representation_preserves_previous_selection() {
    struct Source {
        fail: bool,
        consumed: bool,
    }

    impl Read for Source {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            if self.fail {
                return Err(io::Error::other("Injected representation failure"));
            }

            if self.consumed || output.is_empty() {
                return Ok(0);
            }

            output[0] = b'A';

            self.consumed = true;

            Ok(1)
        }
    }

    let (directory, store) = fixture();

    store.copy_bundle("clipboard", inputs()).unwrap();

    let candidate = vec![
        (
            mime("text/plain"),
            Source {
                fail: false,
                consumed: false,
            },
        ),
        (
            mime("text/html"),
            Source {
                fail: true,
                consumed: false,
            },
        ),
    ];

    assert!(store.copy_bundle("clipboard", candidate,).is_err());

    let mut reader = store.open_bundle("clipboard").unwrap();

    let mut original = Vec::new();

    reader
        .representation(None)
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();

    assert_eq!(original, b"Jarri Research");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[test]
fn empty_representations_are_supported() {
    let (_directory, store) = fixture();

    store
        .copy_bundle(
            "clipboard",
            vec![
                (mime("text/plain"), &b""[..]),
                (mime("text/html"), &b""[..]),
            ],
        )
        .unwrap();

    let mut reader = store.open_bundle("clipboard").unwrap();

    assert_eq!(reader.verify(None).unwrap().size, 0);

    assert_eq!(reader.verify(Some(&mime("text/html")),).unwrap().size, 0);
}

#[test]
fn clearing_bundle_preserves_open_reader() {
    let (directory, store) = fixture();

    store.copy_bundle("clipboard", inputs()).unwrap();

    let mut reader = store.open_bundle("clipboard").unwrap();

    store.clear_selection("clipboard").unwrap();

    assert!(store.open_bundle("clipboard").is_err());

    let mut original = Vec::new();

    reader
        .representation(None)
        .unwrap()
        .read_to_end(&mut original)
        .unwrap();

    assert_eq!(original, b"Jarri Research");

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn corruption_is_detected_by_verification() {
    let (directory, store) = fixture();

    let index = store.copy_bundle("clipboard", inputs()).unwrap();

    let path = directory.path().join(".selection-name-clipboard");

    let mut bytes = fs::read(&path).unwrap();

    bytes[index.default_representation().offset as usize] ^= 0xff;

    fs::write(&path, bytes).unwrap();

    let mut reader = store.open_bundle("clipboard").unwrap();

    assert!(reader.verify(None).is_err());

    assert!(reader.verify(Some(&mime("text/html")),).is_ok());
}

#[test]
fn repeated_bundle_replacement_does_not_accumulate_files() {
    let (directory, store) = fixture();

    for _ in 0..64 {
        store.copy_bundle("clipboard", inputs()).unwrap();
    }

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);

    store.clear_selection("clipboard").unwrap();

    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}
