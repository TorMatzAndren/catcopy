#![deny(unsafe_code)]

mod argument_quote;
mod backend;
mod batch_cli;
mod batch_command;
mod clipboard;
mod command_capture;
mod compatibility;
mod compatibility_command;
mod file_capture;
mod file_source;
mod inspect_selection;
mod process_lifecycle;
mod remote;
mod terminal_normalize;
mod terminal_ownership;
// The only low-level signal syscall boundary.
#[allow(unsafe_code)]
mod cancellation;
mod terminal;
mod watch;

use catcopy_core::{ContentDigest, ContentIntegrity, PayloadId, PayloadKind, PayloadMetadata};

use catcopy_store::StoreDirectory;

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

const HELP: &str = "\
CatCopy native data exchange

Usage:
  catcopy-native --version
  catcopy-native --help

  catcopy-native --copy [--private] [--mime TYPE] [--selection NAME] [--store DIRECTORY]
  catcopy-native --paste [--mime TYPE] [--selection NAME] [--store DIRECTORY]
  catcopy-native --clear [--selection NAME] [--store DIRECTORY]
  catcopy-native --types [--selection NAME] [--store DIRECTORY]
  catcopy-native --watch [--selection NAME] [--store DIRECTORY]
  catcopy-native --watch-owned [--selection NAME] [--store DIRECTORY]
  catcopy-native --inspect [--selection NAME] [--store DIRECTORY]

Inspect emits structured JSON selection metadata.
Stored digests are not freshly verified by inspection.

  catcopy-native --paste --id ID [--mime TYPE] [--selection NAME] [--store DIRECTORY]

Conditional paste retrieves only the requested publication.
A stale publication identity is rejected before payload output.

  catcopy-native --paste --once [--id ID] [--mime TYPE] [--selection NAME] [--store DIRECTORY]

One-time paste atomically claims and removes a selection.
Invalid identity or MIME constraints preserve the selection.
Consumption precedes output; failed delivery does not restore it.

  catcopy-native --copy [--private] [--mime TYPE] [--selection NAME] -- COMMAND [ARG ...]

Capture successful non-interactive command stdout.
Command stderr and exit status are preserved.
Failed commands and empty stdout preserve the selection.
Arguments are passed directly without implicit shell evaluation.

Watch emits ready, changed, cleared, resync or invalidated.
Notifications describe state changes, not payload contents.
Watch runs until terminated or its directory is invalidated.
Watch-owned additionally terminates when its output reader disappears.

Historical delivery:
  catcopy-native --pending [--store DIRECTORY]
  catcopy-native --pending-inspect ID [--store DIRECTORY]
  catcopy-native --pending-paste ID [--mime TYPE] [--store DIRECTORY]
  catcopy-native --acknowledge ID [--store DIRECTORY]

Pending observations retain publication identities and metadata.
Acknowledge releases pending retention after durable delivery.
History retention requires an explicitly configured store policy.
Private publications are excluded from native observation retention.
Privacy does not restrict ordinary access to clipboard contents.

  catcopy-native --copy [--private] --representation TYPE FILE [--representation TYPE FILE ...]

Multiple representations are published atomically.
The first representation is the default paste format.
--types lists all available MIME representations.

MIME declarations identify payload representations.
Untyped data is application/octet-stream.
Typed paste requires a matching stored declaration.

Native clipboard options may appear in any order.
Storage priority: --store, CATCOPY_STORE, native default.
Default: /run/user/UID/catcopy, or /tmp/catcopy-native-UID
when the canonical user runtime directory is absent.
Copy reads stdin; paste emits original bytes.
Copy and clear are silent on success.

  catcopy-native --send-clipboard HOST
  catcopy-native --receive-clipboard SIZE
  catcopy-native --send-private-clipboard HOST
  catcopy-native --receive-private-clipboard SIZE

Remote clipboard transport uses optional OpenSSH.
The receiver validates the declared byte count
before publishing the payload.
Remote destinations require a compatible native receiver.
Private remote capture uses an explicit privacy-aware receiver.

Named batches:
  catcopy-native --batch NAME --clear
  catcopy-native --batch NAME --append
  catcopy-native --batch NAME --show
  catcopy-native --batch NAME --path
  catcopy-native --batch NAME [--raw] -- COMMAND [ARG ...]
  catcopy-native --batch NAME --clipboard [--private] --show

Batch accumulation is independent of clipboard publication.
Private clipboard export does not erase the underlying batch.

  catcopy-native --classify-files FILE [FILE ...]
  catcopy-native --file-uris FILE [FILE ...]

File classification and URI output do not modify the clipboard.

  catcopy-native --stdout [FILE ...]
  catcopy-native --stdout --text [FILE ...]
  catcopy-native --text --stdout [FILE ...]


  catcopy-native store DIRECTORY publish KIND
  catcopy-native store DIRECTORY import KIND SIZE SHA256
  catcopy-native store DIRECTORY inspect ID
  catcopy-native store DIRECTORY read ID
  catcopy-native store DIRECTORY verify ID
  catcopy-native store DIRECTORY remove ID

Kinds:
  bytes
  text
  file-reference
  artifact

Publish and import consume standard input.
Read emits original payload bytes without framing.
Inspect validates metadata, not content integrity.
Verify independently checks content integrity.
Remove releases a publication.

DIRECTORY must be an existing absolute private directory.
Native storage commands require no graphical session.
";

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn argument(value: &OsString) -> io::Result<&str> {
    value
        .to_str()
        .ok_or_else(|| invalid("Expected a UTF-8 argument"))
}

fn parse_kind(value: &OsString) -> io::Result<PayloadKind> {
    match argument(value)? {
        "bytes" => Ok(PayloadKind::Bytes),
        "text" => Ok(PayloadKind::Text),
        "file-reference" => Ok(PayloadKind::FileReference),
        "artifact" => Ok(PayloadKind::Artifact),
        _ => Err(invalid("Unknown payload kind")),
    }
}

fn kind_name(kind: PayloadKind) -> &'static str {
    match kind {
        PayloadKind::Bytes => "bytes",
        PayloadKind::Text => "text",
        PayloadKind::FileReference => "file-reference",
        PayloadKind::Artifact => "artifact",
    }
}

fn parse_id(value: &OsString) -> io::Result<PayloadId> {
    argument(value)?
        .parse()
        .map_err(|_| invalid("Invalid publication identity"))
}

fn parse_digest(value: &OsString) -> io::Result<ContentDigest> {
    let input = argument(value)?.as_bytes();

    if input.len() != 64 {
        return Err(invalid(
            "SHA-256 must contain 64 lowercase hexadecimal characters",
        ));
    }

    fn nibble(value: u8) -> io::Result<u8> {
        match value {
            b'0'..=b'9' => Ok(value - b'0'),
            b'a'..=b'f' => Ok(value - b'a' + 10),
            _ => Err(invalid("Invalid SHA-256 hexadecimal character")),
        }
    }

    let mut bytes = [0_u8; 32];

    for (index, pair) in input.as_chunks::<2>().0.iter().enumerate() {
        bytes[index] = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }

    Ok(ContentDigest::from_bytes(bytes))
}

fn print_metadata(metadata: &PayloadMetadata, verified: bool) -> io::Result<()> {
    let mut output = io::stdout().lock();

    writeln!(output, "id={}", metadata.id)?;
    writeln!(output, "kind={}", kind_name(metadata.kind))?;
    writeln!(output, "size={}", metadata.integrity.size)?;
    writeln!(output, "sha256={}", metadata.integrity.sha256)?;
    writeln!(output, "verified={verified}")?;

    output.flush()
}

fn run() -> io::Result<()> {
    let mut invocation = std::env::args_os();

    let executable = invocation.next().unwrap_or_default();

    let arguments: Vec<OsString> = invocation.collect();

    if compatibility::recognizes(&executable) {
        return compatibility::run(&arguments);
    }

    if let Some((first, operands)) = arguments.split_first()
        && let Some(operation @ ("--classify-files" | "--file-uris")) = first.to_str()
    {
        return file_source::run(operation, operands);
    }

    match arguments.as_slice() {
        [operation, host] if operation == "--send-clipboard" => {
            return remote::send_stdin(host, catcopy_store::HistoryPolicy::Configured);
        }

        [operation, host] if operation == "--send-private-clipboard" => {
            return remote::send_stdin(host, catcopy_store::HistoryPolicy::Exclude);
        }

        [operation, size] if operation == "--receive-private-clipboard" => {
            return remote::receive(size, catcopy_store::HistoryPolicy::Exclude);
        }

        [operation, size] if operation == "--receive-clipboard" => {
            return remote::receive(size, catcopy_store::HistoryPolicy::Configured);
        }

        _ => {}
    }

    if batch_cli::recognizes(&arguments) {
        return batch_cli::run(&arguments);
    }

    if arguments.first().is_some_and(clipboard::recognizes) {
        return clipboard::run(&arguments);
    }

    match arguments.as_slice() {
        [first, second, files @ ..]
            if (first == "--stdout" && second == "--text")
                || (first == "--text" && second == "--stdout") =>
        {
            return terminal::run_stdout(files);
        }

        [first, files @ ..] if first == "--stdout" => {
            return terminal::run_stdout(files);
        }

        _ => {}
    }

    match arguments.as_slice() {
        [] => {
            io::stdout().lock().write_all(HELP.as_bytes())?;
            return Ok(());
        }
        [option] if option == "--help" || option == "-h" => {
            io::stdout().lock().write_all(HELP.as_bytes())?;
            return Ok(());
        }
        [option] if option == "--version" => {
            writeln!(
                io::stdout().lock(),
                "catcopy-native {}",
                env!("CARGO_PKG_VERSION")
            )?;
            return Ok(());
        }
        _ => {}
    }

    let [namespace, directory, command, operands @ ..] = arguments.as_slice() else {
        return Err(invalid("Invalid command; see --help"));
    };

    if namespace != "store" {
        return Err(invalid("Unknown command namespace"));
    }

    let store = StoreDirectory::open(std::path::Path::new(directory))?;

    match (argument(command)?, operands) {
        ("publish", [kind]) => {
            let metadata = store.publish(io::stdin().lock(), parse_kind(kind)?)?;

            print_metadata(&metadata, false)
        }

        ("import", [kind, size, digest]) => {
            let size = argument(size)?
                .parse::<u64>()
                .map_err(|_| invalid("Invalid payload size"))?;

            let expected = ContentIntegrity {
                size,
                sha256: parse_digest(digest)?,
            };

            let metadata =
                store.publish_verified(io::stdin().lock(), parse_kind(kind)?, expected)?;

            print_metadata(&metadata, true)
        }

        ("inspect", [id]) => {
            let metadata = store.inspect(parse_id(id)?)?;

            print_metadata(&metadata, false)
        }

        ("read", [id]) => {
            let mut reader = store.open_payload(parse_id(id)?)?;

            let mut output = io::stdout().lock();

            io::copy(&mut reader, &mut output)?;

            if reader.remaining() != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete stored payload",
                ));
            }

            output.flush()
        }

        ("verify", [id]) => {
            let metadata = store.verify(parse_id(id)?)?;

            print_metadata(&metadata, true)
        }

        ("remove", [id]) => store.remove(parse_id(id)?),

        _ => Err(invalid("Invalid storage operation; see --help")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            let _ = writeln!(io::stderr().lock(), "catcopy-native: {error}",);

            ExitCode::FAILURE
        }
    }
}
