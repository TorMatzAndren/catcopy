use catcopy_core::{MediaType, PayloadId, PayloadKind, PayloadMetadata, inspect_stream};

use catcopy_store::{
    format::HEADER_SIZE,
    media_format::{encode_header, read_header, write_extension},
};

use std::io::{Cursor, Read};

fn metadata(bytes: &[u8]) -> PayloadMetadata {
    PayloadMetadata {
        id: PayloadId::from_bytes([0xA5; 16]),
        kind: PayloadKind::Bytes,
        integrity: inspect_stream(bytes).unwrap(),
    }
}

fn typed(bytes: &[u8], mime: &MediaType) -> Vec<u8> {
    let metadata = metadata(bytes);

    let mut output = encode_header(&metadata, Some(mime)).to_vec();

    write_extension(&mut output, mime).unwrap();

    output.extend_from_slice(bytes);

    output
}

#[test]
fn original_storage_version_remains_supported() {
    let payload = b"original payload";
    let original = metadata(payload);

    let mut bytes = encode_header(&original, None).to_vec();

    bytes.extend_from_slice(payload);

    let mut source = Cursor::new(bytes);

    let (observed, mime, prefix) = read_header(&mut source).unwrap();

    assert_eq!(observed, original);
    assert!(mime.is_none());
    assert_eq!(prefix, HEADER_SIZE as u64);

    let mut recovered = Vec::new();

    source.read_to_end(&mut recovered).unwrap();

    assert_eq!(recovered, payload);
}

#[test]
fn typed_storage_preserves_original_bytes() {
    let payload: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let mime: MediaType = "application/vnd.jarri.artifact".parse().unwrap();

    let mut source = Cursor::new(typed(&payload, &mime));

    let (observed, observed_mime, prefix) = read_header(&mut source).unwrap();

    assert_eq!(observed, metadata(&payload));
    assert_eq!(observed_mime, Some(mime.clone()));

    assert_eq!(prefix, HEADER_SIZE as u64 + 2 + mime.as_str().len() as u64);

    assert_eq!(source.position(), prefix);

    let mut recovered = Vec::new();

    source.read_to_end(&mut recovered).unwrap();

    assert_eq!(recovered, payload);
}

#[test]
fn typed_empty_payload_is_supported() {
    let mime: MediaType = "text/plain; charset=utf-8".parse().unwrap();

    let mut source = Cursor::new(typed(b"", &mime));

    let (observed, declared, prefix) = read_header(&mut source).unwrap();

    assert_eq!(observed.integrity.size, 0);
    assert_eq!(declared, Some(mime));

    assert_eq!(prefix, source.get_ref().len() as u64);
}

#[test]
fn truncated_extension_is_rejected() {
    let mime: MediaType = "application/json".parse().unwrap();

    let bytes = typed(b"", &mime);

    for length in HEADER_SIZE..bytes.len() {
        assert!(read_header(&bytes[..length]).is_err());
    }
}

#[test]
fn invalid_extension_length_is_rejected() {
    let mime: MediaType = "application/json".parse().unwrap();

    let mut bytes = typed(b"", &mime);

    for length in [0_u16, 4097, u16::MAX] {
        bytes[64..66].copy_from_slice(&length.to_le_bytes());

        assert!(read_header(&bytes[..]).is_err());
    }
}

#[test]
fn malformed_stored_declaration_is_rejected() {
    let mime: MediaType = "application/json".parse().unwrap();

    let mut bytes = typed(b"", &mime);

    bytes[66] = 0;

    assert!(read_header(&bytes[..]).is_err());

    bytes[66] = 0xff;

    assert!(read_header(&bytes[..]).is_err());
}

#[test]
fn existing_header_validation_remains_active() {
    let mime: MediaType = "application/json".parse().unwrap();

    let original = typed(b"", &mime);

    for (offset, replacement) in [(0, 0xff), (4, 99), (6, 99), (7, 1)] {
        let mut bytes = original.clone();

        bytes[offset] = replacement;

        assert!(read_header(&bytes[..]).is_err());
    }
}

#[test]
fn media_type_does_not_change_payload_integrity() {
    let payload = b"same original data";

    let first: MediaType = "text/plain".parse().unwrap();

    let second: MediaType = "application/octet-stream".parse().unwrap();

    let (a, a_type, _) = read_header(&typed(payload, &first)[..]).unwrap();

    let (b, b_type, _) = read_header(&typed(payload, &second)[..]).unwrap();

    assert_eq!(a.integrity, b.integrity);
    assert_ne!(a_type, b_type);
}
