use catcopy_core::{ContentDigest, ContentIntegrity, MediaType, PayloadId, inspect_stream};

use catcopy_store::bundle_format::{BundleIndex, Representation};

use std::io::{Cursor, Read, Seek, SeekFrom};

fn representation(mime: &str, bytes: &[u8]) -> Representation {
    Representation {
        media_type: mime.parse().unwrap(),
        integrity: inspect_stream(bytes).unwrap(),
    }
}

fn identity() -> PayloadId {
    PayloadId::from_bytes([0xA5; 16])
}

fn fixture() -> (BundleIndex, Vec<u8>) {
    let inputs = [
        ("text/plain", &b"Jarri Research"[..]),
        ("text/html", &b"<strong>Jarri Research</strong>"[..]),
        (
            "application/vnd.jarri.document+json",
            &br#"{"text":"Jarri Research"}"#[..],
        ),
    ];

    let index = BundleIndex::new(
        identity(),
        inputs
            .iter()
            .map(|(mime, bytes)| representation(mime, bytes))
            .collect(),
    )
    .unwrap();

    let mut bundle = Vec::new();

    index.write(&mut bundle).unwrap();

    assert_eq!(bundle.len() as u64, index.directory_size());

    for (_, bytes) in inputs {
        bundle.extend_from_slice(bytes);
    }

    (index, bundle)
}

#[test]
fn bundle_directory_roundtrip() {
    let (expected, bytes) = fixture();

    let mut source = Cursor::new(bytes);

    let observed = BundleIndex::read(&mut source, expected.total_size()).unwrap();

    assert_eq!(observed, expected);
    assert_eq!(observed.id, identity());

    assert_eq!(source.position(), expected.directory_size());

    assert_eq!(observed.entries().len(), 3);
}

#[test]
fn direct_representation_retrieval() {
    let (index, bytes) = fixture();

    let mut source = Cursor::new(bytes);

    for entry in index.entries() {
        source.seek(SeekFrom::Start(entry.offset)).unwrap();

        let mut recovered = Vec::new();

        (&mut source)
            .take(entry.representation.integrity.size)
            .read_to_end(&mut recovered)
            .unwrap();

        assert_eq!(
            inspect_stream(&recovered[..]).unwrap(),
            entry.representation.integrity
        );
    }
}

#[test]
fn default_representation_preserves_order() {
    let (index, _) = fixture();

    assert_eq!(
        index
            .default_representation()
            .representation
            .media_type
            .as_str(),
        "text/plain"
    );
}

#[test]
fn requested_representation_is_addressable() {
    let (index, _) = fixture();

    let requested: MediaType = "TEXT/HTML".parse().unwrap();

    let observed = index.find(&requested).unwrap();

    assert_eq!(observed.representation.media_type.as_str(), "text/html");

    let missing: MediaType = "image/png".parse().unwrap();

    assert!(index.find(&missing).is_none());
}

#[test]
fn duplicate_media_types_are_rejected() {
    assert!(
        BundleIndex::new(
            identity(),
            vec![
                representation("text/plain", b"a"),
                representation("TEXT/PLAIN", b"b"),
            ],
        )
        .is_err()
    );
}

#[test]
fn empty_bundle_is_rejected() {
    assert!(BundleIndex::new(identity(), Vec::new(),).is_err());
}

#[test]
fn empty_representation_is_valid() {
    let index = BundleIndex::new(
        identity(),
        vec![
            representation("text/plain", b""),
            representation("text/html", b"<p></p>"),
        ],
    )
    .unwrap();

    assert_eq!(index.entries()[0].offset, index.entries()[1].offset);

    assert_eq!(index.entries()[0].representation.integrity.size, 0);
}

#[test]
fn full_payload_size_arithmetic_is_checked() {
    let entry = Representation {
        media_type: "application/octet-stream".parse().unwrap(),

        integrity: ContentIntegrity {
            size: u64::MAX,
            sha256: ContentDigest::from_bytes([0; 32]),
        },
    };

    assert!(BundleIndex::new(identity(), vec![entry],).is_err());
}

#[test]
fn large_payload_requires_only_directory_metadata() {
    let size = 1_u64 << 40;

    let entry = Representation {
        media_type: "application/octet-stream".parse().unwrap(),

        integrity: ContentIntegrity {
            size,
            sha256: ContentDigest::from_bytes([0; 32]),
        },
    };

    let index = BundleIndex::new(identity(), vec![entry]).unwrap();

    let mut directory = Vec::new();

    index.write(&mut directory).unwrap();

    assert_eq!(directory.len() as u64, index.directory_size());

    assert_eq!(index.total_size(), index.directory_size() + size);
}

#[test]
fn truncated_directory_is_rejected() {
    let (index, bytes) = fixture();

    for length in 0..index.directory_size() as usize {
        assert!(BundleIndex::read(&bytes[..length], index.total_size(),).is_err());
    }
}

#[test]
fn incorrect_file_length_is_rejected() {
    let (index, bytes) = fixture();

    for length in [0, index.total_size() - 1, index.total_size() + 1] {
        assert!(BundleIndex::read(&bytes[..], length,).is_err());
    }
}

#[test]
fn malformed_header_is_rejected() {
    let (index, original) = fixture();

    for (offset, replacement) in [(0, 0xff), (4, 99), (6, 0), (7, 0xff)] {
        let mut bytes = original.clone();

        bytes[offset] = replacement;

        assert!(BundleIndex::read(&bytes[..], index.total_size(),).is_err());
    }
}

#[test]
fn malformed_media_type_is_rejected() {
    let (index, mut bytes) = fixture();

    bytes[66] = 0xff;

    assert!(BundleIndex::read(&bytes[..], index.total_size(),).is_err());
}

#[test]
fn invalid_media_type_length_is_rejected() {
    let (index, original) = fixture();

    for length in [0_u16, 4097, u16::MAX] {
        let mut bytes = original.clone();

        bytes[24..26].copy_from_slice(&length.to_le_bytes());

        assert!(BundleIndex::read(&bytes[..], index.total_size(),).is_err());
    }
}

#[test]
fn directory_read_does_not_claim_payload_verification() {
    let (index, mut bytes) = fixture();

    let offset = index.entries()[0].offset as usize;

    bytes[offset] ^= 0xff;

    let observed = BundleIndex::read(&bytes[..], index.total_size()).unwrap();

    assert_eq!(observed, index);

    let entry = &observed.entries()[0];

    let actual =
        inspect_stream(&bytes[offset..offset + entry.representation.integrity.size as usize])
            .unwrap();

    assert_ne!(actual, entry.representation.integrity);
}
