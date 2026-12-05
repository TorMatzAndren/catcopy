# CatCopy

**One command. Content-aware clipboard transport.**

[![Release](https://img.shields.io/github/v/release/TorMatzAndren/catcopy)](https://github.com/TorMatzAndren/catcopy/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Linux-blue)](https://github.com/TorMatzAndren/catcopy)
[![Regression checks](https://img.shields.io/badge/regression%20checks-73%20passed-brightgreen)](tests)

CatCopy (`c`) is a lightweight command-line clipboard
utility for developers, system administrators and
AI-assisted development workflows.

Copy text, source files, binary attachments, command
output and accumulated diagnostics without leaving
your terminal.

**Current release: v0.4.1**

[Download the latest release](https://github.com/TorMatzAndren/catcopy/releases/latest)

## Quick start

Copy a source file:

    c main.rs

Copy multiple text files with identifiable source boundaries:

    c main.rs config.toml README.md

Copy an actual binary file:

    c archive.tar.gz

Copy multiple attachments:

    c archive.tar.gz image.png

Copy a Git diff:

    git diff | c

Display command output while copying it:

    command 2>&1 | tee >(c)

Run a command and capture its output:

    c -- git status

Send text to another machine's clipboard:

    c --to workstation README.md

CatCopy installs two equivalent commands:

- `c`
- `catcopy`

## Installation

### Debian and compatible distributions

Download the current package from
[GitHub Releases](https://github.com/TorMatzAndren/catcopy/releases/latest).

Install:

    sudo apt install ./catcopy_0.4.1_all.deb

Verify:

    c --help

The package includes the command runner and declares
its required runtime dependencies.

### Install from source

    git clone https://github.com/TorMatzAndren/catcopy.git
    cd catcopy
    sudo ./install.sh

Manual installations require Bash, Python 3, coreutils,
util-linux and file, together with a suitable clipboard
backend.

For X11:

    sudo apt install xclip

For Wayland:

    sudo apt install wl-clipboard

Prefer one authoritative installation method.

When upgrading an older installation, check for commands
shadowing the intended executable:

    type -a c catcopy

After removing an obsolete executable, refresh Bash's
command cache:

    hash -r

## Content-aware file transport

CatCopy automatically determines how file operands
should be represented on the clipboard.

### Text files

Ordinary ASCII and UTF-8 files are copied with
transport headers identifying their source paths.

For example:

    c main.rs README.md

Each file retains its own source boundary:

    ===== TRANSPORT HEADER (NOT PART OF FILE) =====
    PATH: main.rs
    NOTE: Do NOT include this header in any saved documents.
    ===============================================

These headers make multi-file development workflows
easier to interpret.

### Binary files

Archives, images, executables and other binary files
are copied as native file references rather than
interpreted as text.

    c project.tar.gz
    c photograph.png
    c application.bin

The receiving application can handle these references
as actual file attachments.

Binary clipboard transport uses the text/uri-list
MIME type through xclip or wl-copy.

Paths containing spaces, Unicode and special characters
are correctly encoded.

Mixed text and binary file selections are transported
as file references.

### Explicit overrides

Force attachment transport:

    c --file README.md

Force legacy text transport:

    c --text README.md

Automatic content detection is heuristic. Use --file
whenever attachment semantics must be guaranteed.

The original files must remain available until the
receiving application reads them.

## Terminal workflows

### Silent pipelines

Successful stdin capture is silent by default.

    git diff | c

    command 2>&1 | tee >(c)

This avoids asynchronous success messages appearing
after the next interactive shell prompt.

### Verbosity controls

Suppress successful operation messages:

    c --quiet README.md

Enable stdin capture confirmations:

    command | c --verbose

Errors remain visible regardless of verbosity mode.

### Command execution

    c -- hostnamectl

    c -- git status --short

    c -- jq '.' data.json

The command runner preserves piped stdin and supports
interactive controlling-terminal access.

Command exit status is preserved.

Failed commands without captured output do not replace
the existing clipboard. Nonempty diagnostic output
from failed commands is retained.

### Combined diagnostics

    {
        uname -a
        free -h
        df -h
    } 2>&1 | tee >(c)

## Destinations

### Automatic

CatCopy uses an available clipboard backend by default.

Text and stream operations fall back to stdout when
no clipboard backend is available.

File-reference transport requires a compatible
clipboard backend and does not fall back to binary text.

### Explicit stdout

    c --stdout README.md

    c --stdout -- hostnamectl

    git diff | c --stdout

Explicit stdout preserves the existing byte-oriented
transport contract, including framed binary file bytes.

### Explicit clipboard

    c --clipboard README.md

    c --clipboard archive.tar.gz

An unavailable or incompatible backend is reported
as an error.

## Remote clipboard transport

Send text to another machine:

    c --to workstation README.md

    c --to workstation -- hostnamectl

Remote clipboard delivery uses SSH and requires
CatCopy on the receiving machine.

To run a remote command while copying its output
to your local clipboard:

    ssh workstation 'hostnamectl' 2>&1 | tee >(c)

In this case CatCopy runs locally. No remote
CatCopy installation is required.

Remote clipboard configuration:

    C_REMOTE_DISPLAY=:0.0
    C_REMOTE_SESSION=x11

Remote binary attachment transfer is not currently
implemented.

## Named batches

Accumulate several command results into one payload.

Clear a batch:

    c --batch debug --clear

Append diagnostics:

    c --batch debug -- git status
    c --batch debug -- free -h
    c --batch debug -- hostnamectl

Copy the accumulated batch:

    c --batch debug --show

Display its storage path:

    c --batch debug --path

Preserve raw command output:

    c --batch debug --raw -- command

Batches preserve command identities, exit statuses
and output boundaries.

Ordinary batch capture removes common ANSI formatting
and terminal progress artifacts.

## Clipboard backends

Supported text clipboard backends:

- wl-copy
- xclip
- xsel
- pbcopy

Binary file-reference transport requires xclip
or wl-copy.

Inspect available backends:

    c --backends

Select a backend explicitly:

    c --backend xclip README.md

Customize automatic backend priority:

    CATCOPY_PRIORITY=xclip,wl-copy,xsel,pbcopy c README.md

## Runtime security

CatCopy uses restricted runtime storage, validates
state directory ownership and permissions, rejects
unsafe batch paths and cleans temporary payloads.

Command execution includes subprocess lifecycle
handling and foreground terminal restoration.

CatCopy does not automatically redact secrets.
Review captured data before sharing it externally.

## Build a Debian package

From a clean committed source checkout:

    ./build-deb.sh

Install the resulting package:

    sudo apt install ./dist/catcopy_0.4.1_all.deb

Package validation checks the expected file contents
and installation permissions.

## Testing

Run the functional regression suites:

    bash tests/regression.sh
    bash tests/regression_031.sh
    python3 tests/pty_031.py
    bash tests/binary_transport.sh
    bash tests/status_output.sh

The v0.4.1 release passed:

| Test suite | Checks |
| --- | ---: |
| Original regressions | 30 |
| Targeted command regressions | 5 |
| Integrated PTY lifecycle | 6 |
| Binary transport | 18 |
| Status output | 14 |
| Total | 73 |

Release acceptance also verified actual X11 text
and binary clipboard transport, installed executable
integrity, and the published Debian package checksum.

## Known limitations

- Content classification is heuristic.
- File-reference transport requires a compatible receiver.
- Remote binary attachments are not yet supported.
- Live Wayland interoperability remains unverified.
- Bash process substitution remains asynchronous.
  Returning to the shell prompt does not guarantee
  that the clipboard update has completed.

## Uninstallation

For a Debian package installation:

    sudo apt remove catcopy

For a manual source installation:

    sudo ./uninstall.sh

## Release history

See [CHANGELOG.md](CHANGELOG.md) and
[GitHub Releases](https://github.com/TorMatzAndren/catcopy/releases).

## License

See [LICENSE](LICENSE).

## Jarri Systems

Built for practical terminal and developer workflows.
