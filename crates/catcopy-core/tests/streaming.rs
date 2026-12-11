use catcopy_core::{inspect_stream, transfer_stream};
use std::io::{self, Read, Write};

#[test]
fn empty_transfer() {
    let mut destination = Vec::new();

    let result = transfer_stream(&b""[..], &mut destination).unwrap();

    assert!(destination.is_empty());
    assert_eq!(result.size, 0);
}

#[test]
fn binary_transfer_preserves_every_byte() {
    let input: Vec<u8> = (0_u8..=255).cycle().take(1024 * 1024 + 17).collect();

    let mut destination = Vec::new();

    let result = transfer_stream(&input[..], &mut destination).unwrap();

    assert_eq!(destination, input);

    assert_eq!(result, inspect_stream(&input[..]).unwrap());
}

#[test]
fn partial_writes_are_completed() {
    struct PartialWriter(Vec<u8>);

    impl Write for PartialWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let count = bytes.len().min(7);

            self.0.extend_from_slice(&bytes[..count]);

            Ok(count)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let input = vec![0xA5; 65539];
    let mut destination = PartialWriter(Vec::new());

    let result = transfer_stream(&input[..], &mut destination).unwrap();

    assert_eq!(destination.0, input);
    assert_eq!(result.size, input.len() as u64);
}

#[test]
fn interrupted_writes_are_retried() {
    struct InterruptedWriter {
        interrupted: bool,
        output: Vec<u8>,
    }

    impl Write for InterruptedWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if !self.interrupted {
                self.interrupted = true;

                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }

            self.output.extend_from_slice(bytes);

            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut destination = InterruptedWriter {
        interrupted: false,
        output: Vec::new(),
    };

    let result = transfer_stream(&b"abc"[..], &mut destination).unwrap();

    assert_eq!(destination.output, b"abc");
    assert_eq!(result.size, 3);
}

#[test]
fn write_failure_is_propagated() {
    struct BrokenWriter;

    impl Write for BrokenWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::other("Injected write failure"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    assert!(transfer_stream(&b"abc"[..], BrokenWriter,).is_err());
}

#[test]
fn zero_write_is_not_reported_as_success() {
    struct ZeroWriter;

    impl Write for ZeroWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Ok(0)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let error = transfer_stream(&b"abc"[..], ZeroWriter).unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
}

#[test]
fn incomplete_source_is_not_reported_as_success() {
    struct FailingSource(bool);

    impl Read for FailingSource {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.0 {
                return Err(io::Error::other("Injected source failure"));
            }

            self.0 = true;
            buffer[..3].copy_from_slice(b"abc");

            Ok(3)
        }
    }

    let mut destination = Vec::new();

    assert!(transfer_stream(FailingSource(false), &mut destination,).is_err());

    assert_eq!(destination, b"abc");
}

#[test]
fn large_generated_stream() {
    let size = 64 * 1024 * 1024 + 13;

    let source = io::repeat(0x5A).take(size);

    let result = transfer_stream(source, io::sink()).unwrap();

    assert_eq!(result.size, size);

    assert_eq!(
        result,
        inspect_stream(io::repeat(0x5A).take(size),).unwrap()
    );
}
