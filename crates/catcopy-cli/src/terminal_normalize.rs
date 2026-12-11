//! Streaming normalization of captured terminal output.
//!
//! This is report normalization, not terminal emulation.
//! Raw capture remains available for exact byte transport.

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};

#[derive(Clone, Copy)]
enum EscapeState {
    Ground,
    Start,
    Csi,
    Osc,
    OscEscape,
    String,
    StringEscape,
}

struct EscapeFilter {
    state: EscapeState,
}

impl EscapeFilter {
    fn new() -> Self {
        Self {
            state: EscapeState::Ground,
        }
    }

    fn accept(&mut self, byte: u8) -> Option<u8> {
        use EscapeState::*;

        self.state = match self.state {
            Ground if byte == 0x1b => Start,

            Ground => return Some(byte),

            Start => match byte {
                b'[' => Csi,
                b']' => Osc,
                b'P' | b'^' | b'_' | b'X' => String,
                0x1b => Start,
                _ => Ground,
            },

            Csi => match byte {
                0x40..=0x7e => Ground,
                0x1b => Start,
                _ => Csi,
            },

            Osc => match byte {
                0x07 => Ground,
                0x1b => OscEscape,
                _ => Osc,
            },

            OscEscape => match byte {
                b'\\' | 0x07 => Ground,
                0x1b => OscEscape,
                _ => Osc,
            },

            String => match byte {
                0x1b => StringEscape,
                _ => String,
            },

            StringEscape => match byte {
                b'\\' => Ground,
                0x1b => StringEscape,
                _ => String,
            },
        };

        None
    }
}

const SPINNERS: &str = "⠁⠂⠄⡀⢀⠠⠐⠈⠙⠹⠸⠼⠴⠦⠧⠇⠏";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prefix {
    Detect,
    Whitespace,
    Complete,
}

struct LineWriter<'a> {
    output: BufWriter<&'a mut File>,
    position: u64,
    line_start: u64,
    pending_cr: bool,
    prefix: Prefix,
    candidate: [u8; 3],
    candidate_len: usize,
}

impl<'a> LineWriter<'a> {
    fn new(file: &'a mut File) -> Self {
        Self {
            output: BufWriter::with_capacity(65536, file),
            position: 0,
            line_start: 0,
            pending_cr: false,
            prefix: Prefix::Detect,
            candidate: [0; 3],
            candidate_len: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.output.write_all(bytes)?;

        self.position += bytes.len() as u64;

        Ok(())
    }

    fn flush_candidate(&mut self) -> io::Result<()> {
        let candidate = self.candidate;
        let length = self.candidate_len;

        self.candidate_len = 0;

        self.write(&candidate[..length])
    }

    fn reset_prefix(&mut self) {
        self.prefix = Prefix::Detect;
        self.candidate_len = 0;
    }

    fn overwrite_line(&mut self) -> io::Result<()> {
        self.output.flush()?;

        self.output.seek(SeekFrom::Start(self.line_start))?;

        self.output.get_mut().set_len(self.line_start)?;

        self.position = self.line_start;

        self.reset_prefix();

        Ok(())
    }

    fn content(&mut self, byte: u8) -> io::Result<()> {
        match self.prefix {
            Prefix::Complete => self.write(&[byte]),

            Prefix::Whitespace => {
                if matches!(byte, b' ' | b'\t' | 0x0b | 0x0c) {
                    Ok(())
                } else {
                    self.prefix = Prefix::Complete;

                    self.write(&[byte])
                }
            }

            Prefix::Detect => {
                // All supported spinner characters
                // occupy three UTF-8 bytes.
                if self.candidate_len == 0 && byte != 0xe2 {
                    self.prefix = Prefix::Complete;

                    return self.write(&[byte]);
                }

                self.candidate[self.candidate_len] = byte;

                self.candidate_len += 1;

                if self.candidate_len < 3 {
                    return Ok(());
                }

                let is_spinner = std::str::from_utf8(&self.candidate)
                    .ok()
                    .is_some_and(|text| SPINNERS.contains(text));

                if is_spinner {
                    self.candidate_len = 0;
                    self.prefix = Prefix::Whitespace;

                    Ok(())
                } else {
                    self.prefix = Prefix::Complete;

                    self.flush_candidate()
                }
            }
        }
    }

    fn accept(&mut self, byte: u8) -> io::Result<()> {
        if self.pending_cr {
            self.pending_cr = false;

            match byte {
                b'\n' => {
                    // CRLF retains the current line.
                }

                b'\r' => {
                    self.pending_cr = true;

                    return Ok(());
                }

                _ => {
                    // A carriage-return update replaces
                    // the preceding progress-line content.
                    self.overwrite_line()?;
                }
            }
        }

        match byte {
            b'\r' => {
                self.pending_cr = true;

                Ok(())
            }

            b'\n' => {
                self.flush_candidate()?;

                self.write(b"\n")?;

                self.line_start = self.position;

                self.reset_prefix();

                Ok(())
            }

            // Legacy report cleanup.
            0x08 | 0x0b | 0x0c => Ok(()),

            _ => self.content(byte),
        }
    }

    fn finish(mut self) -> io::Result<()> {
        self.flush_candidate()?;

        self.output.flush()
    }
}

/// Normalize captured output into separate anonymous
/// storage with bounded userspace working memory.
///
/// Source and destination must be distinct files.
pub fn normalize(source: &mut File, destination: &mut File) -> io::Result<()> {
    source.seek(SeekFrom::Start(0))?;

    destination.set_len(0)?;
    destination.seek(SeekFrom::Start(0))?;

    let mut source = BufReader::with_capacity(65536, source);

    let mut filter = EscapeFilter::new();

    let mut output = LineWriter::new(destination);

    let mut buffer = [0_u8; 65536];

    loop {
        let count = match source.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                continue;
            }

            result => result?,
        };

        if count == 0 {
            break;
        }

        for &byte in &buffer[..count] {
            if let Some(byte) = filter.accept(byte) {
                output.accept(byte)?;
            }
        }
    }

    output.finish()
}
