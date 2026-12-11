use catcopy_core::{PayloadId, PayloadKind, PayloadMetadata, inspect_stream};

use catcopy_store::format::{HEADER_SIZE, decode, encode};

fn fixture(kind: PayloadKind) -> PayloadMetadata {
    PayloadMetadata {
        id: PayloadId::from_bytes([0xA5; 16]),
        kind,
        integrity: inspect_stream(&b"abc"[..]).unwrap(),
    }
}

#[test]
fn fixed_header_size() {
    assert_eq!(encode(&fixture(PayloadKind::Bytes)).len(), 64);

    assert_eq!(HEADER_SIZE, 64);
}

#[test]
fn all_payload_kinds_roundtrip() {
    for kind in [
        PayloadKind::Bytes,
        PayloadKind::Text,
        PayloadKind::FileReference,
        PayloadKind::Artifact,
    ] {
        let metadata = fixture(kind);

        assert_eq!(decode(&encode(&metadata)).unwrap(), metadata);
    }
}

#[test]
fn canonical_layout() {
    let metadata = fixture(PayloadKind::Artifact);
    let header = encode(&metadata);

    assert_eq!(&header[..4], b"CCPY");
    assert_eq!(&header[4..6], &[1, 0]);
    assert_eq!(header[6], 4);
    assert_eq!(header[7], 0);
    assert_eq!(&header[8..24], &[0xA5; 16]);

    assert_eq!(&header[24..32], &[3, 0, 0, 0, 0, 0, 0, 0]);

    assert_eq!(&header[32..64], metadata.integrity.sha256.as_bytes());
}

#[test]
fn incorrect_lengths_are_rejected() {
    let header = encode(&fixture(PayloadKind::Bytes));

    for length in 0..HEADER_SIZE {
        assert!(decode(&header[..length]).is_err());
    }

    let mut oversized = header.to_vec();
    oversized.push(0);

    assert!(decode(&oversized).is_err());
}

#[test]
fn incorrect_signature_is_rejected() {
    let mut header = encode(&fixture(PayloadKind::Bytes));

    header[0] ^= 0xFF;

    assert!(decode(&header).is_err());
}

#[test]
fn unsupported_version_is_rejected() {
    let mut header = encode(&fixture(PayloadKind::Bytes));

    header[4] = 2;

    assert!(decode(&header).is_err());
}

#[test]
fn unknown_kinds_are_rejected() {
    let mut header = encode(&fixture(PayloadKind::Bytes));

    for kind in [0, 5, 127, 255] {
        header[6] = kind;

        assert!(decode(&header).is_err());
    }
}

#[test]
fn reserved_field_is_validated() {
    let mut header = encode(&fixture(PayloadKind::Bytes));

    header[7] = 1;

    assert!(decode(&header).is_err());
}

#[test]
fn full_size_representation_roundtrip() {
    let mut metadata = fixture(PayloadKind::Artifact);

    for size in [0, 1, u64::from(u32::MAX), u64::from(u32::MAX) + 1, u64::MAX] {
        metadata.integrity.size = size;

        assert_eq!(decode(&encode(&metadata)).unwrap(), metadata);
    }
}

#[test]
fn decoding_does_not_claim_content_verification() {
    let mut header = encode(&fixture(PayloadKind::Bytes));

    header[32] ^= 0xFF;

    let metadata = decode(&header).unwrap();

    let actual = inspect_stream(&b"abc"[..]).unwrap();

    assert_ne!(metadata.integrity, actual);
}
