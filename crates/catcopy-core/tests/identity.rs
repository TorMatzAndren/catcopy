use catcopy_core::{PayloadId, PayloadKind, PayloadMetadata, inspect_stream};

use std::collections::HashSet;

#[test]
fn canonical_identity_roundtrip() {
    let bytes = [
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ];

    let id = PayloadId::from_bytes(bytes);

    assert_eq!(id.to_string(), "00112233445566778899aabbccddeeff");

    assert_eq!(id.to_string().parse::<PayloadId>().unwrap(), id);

    assert_eq!(id.as_bytes(), &bytes);
}

#[test]
fn malformed_identifiers_are_rejected() {
    for invalid in [
        "",
        ".",
        "..",
        "../payload",
        "/tmp/payload",
        "00112233445566778899aabbccddeef",
        "00112233445566778899aabbccddeeff0",
        "00112233445566778899AABBCCDDEEFF",
        "00112233445566778899aabbccddeefg",
        "00112233445566778899aabbccddeef/",
        "00112233445566778899aabbccddeef\n",
        "åååååååååååååååå",
    ] {
        assert!(
            invalid.parse::<PayloadId>().is_err(),
            "Accepted malformed identifier: {invalid:?}"
        );
    }
}

#[test]
fn generated_identifiers_roundtrip() {
    for _ in 0..256 {
        let id = PayloadId::generate().unwrap();

        assert_eq!(id.to_string().parse::<PayloadId>().unwrap(), id);
    }
}

#[test]
fn generated_identifiers_are_distinct_in_sample() {
    let mut ids = HashSet::new();

    for _ in 0..4096 {
        assert!(ids.insert(PayloadId::generate().unwrap()));
    }

    assert_eq!(ids.len(), 4096);
}

#[test]
fn identical_content_has_independent_publications() {
    let integrity = inspect_stream(&b"same payload"[..]).unwrap();

    let first = PayloadMetadata {
        id: PayloadId::generate().unwrap(),
        kind: PayloadKind::Bytes,
        integrity,
    };

    let second = PayloadMetadata {
        id: PayloadId::generate().unwrap(),
        kind: PayloadKind::Bytes,
        integrity,
    };

    assert_ne!(first.id, second.id);
    assert_eq!(first.integrity, second.integrity);
}

#[test]
fn publication_kind_is_independent_of_identity() {
    let id = PayloadId::generate().unwrap();

    let integrity = inspect_stream(&b"payload"[..]).unwrap();

    let text = PayloadMetadata {
        id,
        kind: PayloadKind::Text,
        integrity,
    };

    let artifact = PayloadMetadata {
        id,
        kind: PayloadKind::Artifact,
        integrity,
    };

    assert_eq!(text.id, artifact.id);
    assert_eq!(text.integrity, artifact.integrity);
    assert_ne!(text.kind, artifact.kind);
}
