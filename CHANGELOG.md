# Changelog

## 1.0.0 — 2026-12-12

### Native architecture

- Replace the legacy Bash/Python clipboard dispatch
  implementation with native Rust components.
- Separate native storage from graphical interoperability.
- Provide daemonless headless operation.
- Add optional native X11 and Wayland synchronization.
- Support typed and multi-representation publications.
- Add publication identities and integrity metadata.
- Add identity-conditional retrieval and one-time
  selection consumption.
- Introduce event-driven selection subscriptions.

### Compatibility

- Retain the c and catcopy entry points.
- Preserve content-aware file and command capture.
- Implement native named batch storage.
- Distinguish transactional native command capture
  from compatibility diagnostic capture.
- Support native remote clipboard publication through SSH.
- Require compatible native remote receivers.

### Historical acquisition and privacy

- Add opt-in bounded observation retention.
- Preserve original publication chronology.
- Support explicit delivery acknowledgement.
- Add publication-scoped private history exclusion.
- Propagate supported graphical privacy indications.
- Integrate with ClipboardBytes native historical
  delivery and Jarri Register receipts.

### Packaging and qualification

- Separate native engine and graphical Debian packages.
- Qualify byte-for-byte reproducible candidate builds.
- Verify actual X11 and Wayland interoperability.
- Qualify publisher interruption and adapter restart.
- Preserve existing historical records through additive
  migration.
- Measure production idle resource consumption.

See docs/release-qualification-1.0.md for evidence
and qualification limits.


## v0.4.2 — 2026-12-11

- Isolate clipboard backend stdout and stderr from
  execution-scoped output pipes.
- Preserve persistent clipboard ownership after command exit.
- Preserve synchronous backend diagnostics and exit status.
- Apply isolation through the common backend dispatch boundary.
- Add permanent descriptor lifecycle regression coverage
  for xclip, xsel, wl-copy and pbcopy dispatch.
- 81 passing functional and lifecycle regression checks.
- Real X11 reproduction and correction verified using Xvfb.

CR-00 qualification demonstrated that the previous xclip
implementation could retain both execution output pipes
after CatCopy had exited. The correction preserves text
and file-reference clipboard contents while allowing EOF.

Native clipboard qualification was performed with xclip.
Other backend dispatch paths were verified using controlled
persistent-process fixtures.

This release does not change remote artifact transport
or replace the existing clipboard backends.


## v0.4.1 — 2026-12-05

- Silent successful stdin capture by default.
- Explicit quiet and verbose output controls.
- Prevent late success messages from disturbing shell prompts.
- Preserve failure diagnostics and binary attachment support.
- 73 passing functional regression checks.
- Verified real X11 clipboard transport.

## v0.4.0 — 2026-12-05

- Automatic content-aware file classification.
- Native binary file-reference clipboard transport.
- Multiple binary attachments and Unicode filenames.
- Explicit file and text transport overrides.
- Preserve legacy byte-oriented stdout behavior.
- Correct Debian dependencies and manual installation.
- 59 passing functional regression checks.
- Verified end-to-end binary attachment transfer.

## Historical documentation (v0.3.1 and earlier)

## Catcopy v0.3.1

This maintenance release corrects regressions introduced by the
v0.3.0 process-handling and terminal-output changes.

### Corrections

- Preserve UTF-8 symbols when cleaning terminal output in named batches.
- Remove recognized Braille spinner prefixes without corrupting other text.
- Preserve piped stdin for ordinary command and batch capture.
- Preserve controlling-terminal access for interactive commands.
- Restore foreground terminal ownership after normal completion,
  SIGINT and SIGTERM.
- Terminate command process groups when the wrapper is interrupted.
- Avoid replacing the clipboard when a command fails without output.
- Preserve nonempty output from commands that exit unsuccessfully.

### Verification

The original 30-case regression suite, five targeted regression
checks and six integrated pseudo-terminal checks passed.

Separate lifecycle audits verified descendant cleanup and foreground
terminal restoration.

Real-X11 xclip detachment remains unverified. The existing mock
clipboard tests do not establish real-X11 detachment behavior.

### Debian package

The package includes the Python command runner in addition to
the `c` and `catcopy` launchers.

Build from a clean committed checkout:

```bash
./build-deb.sh
```

The resulting package is placed in `dist/`.

# catcopy — copy files and command output to the clipboard from Linux

**catcopy** (`c`) is a Linux command-line clipboard tool for copying multiple files, stdin, command output, and command batches while preserving useful source boundaries.

Use it to copy files or terminal output directly to the clipboard:

    c README.md script.py
    git diff | c
    c -- git status
    echo "hello world" | c

When copying multiple files, catcopy keeps each file identifiable with transport headers instead of collapsing everything into an ambiguous text blob. It can also write to stdout or send clipboard payloads to another machine over SSH.

catcopy is designed for developer workflows including:

- copying multiple files to the clipboard
- copying command output from the Linux terminal
- sending Git diffs and diagnostics to LLMs
- preserving filenames and source boundaries
- remote clipboard transport
- headless and SSH workflows

catcopy installs two identical commands:

- `c`
- `catcopy`

---

## Quick Start

Catcopy makes it easy to move terminal output, files, and
diagnostics into AI conversations, bug reports, and code reviews.

### Display and copy simultaneously

    command 2>&1 | tee >(c)

Keep output visible in the terminal while copying the same
stdout and stderr to the clipboard.

### Capture a command

    c -- git status

### Copy multiple files

    c README.md script.py config.json

File boundaries are preserved using transport headers.

### Copy a Git diff

    git diff | c

### Capture several diagnostics

    {
      uname -a
      free -h
      df -h
    } 2>&1 | tee >(c)

### Send output to another machine

    c --to workstation README.md

Remote clipboard delivery uses SSH and requires Catcopy on
the receiving machine. `c --to HOST -- command` runs the command locally,
then sends its captured output to HOST; it does not execute the command remotely.
Remote clipboard setup currently supplies X11 `DISPLAY` and does not claim
Wayland support. `C_REMOTE_SESSION` must remain `x11`.

**Privacy:** Catcopy does not automatically redact secrets.
Review captured data before sharing it externally.

---

# Core Concept

catcopy separates:

- Sources
- Destinations

A source produces text.

A destination receives text.

Examples:

    file → clipboard

    command → clipboard

    stdin → stdout

    file → remote clipboard

    batch → remote clipboard

This makes catcopy useful for:

- LLM workflows
- debugging
- Git review
- diagnostics
- documentation
- JSON inspection
- remote administration
- copy/paste-heavy development

---

# Sources

## Files

Copy one or more files with transport headers:

    c README.md

    c script.py notes.md

File mode preserves boundaries using transport headers:

    ===== TRANSPORT HEADER (NOT PART OF FILE) =====
    PATH: README.md
    NOTE: Do NOT include this header in any saved documents.
    ===============================================

Transport headers are intended for:

- LLM workflows
- code review
- debugging
- multi-file sharing

---

## Stdin

Capture stdin directly:

    echo "hello world" | c

    git diff | c

Stdin mode copies raw input without transport headers.

To keep command output visible in the terminal while also copying it, compose
catcopy with `tee`:

    git diff | tee >(c)

To include both stdout and stderr:

    command 2>&1 | tee >(c)

Here `tee` preserves the normal terminal stream while process substitution sends
the same captured stream to catcopy. This is useful for diagnostics and
copy/paste-heavy development sessions where the terminal output and clipboard
capture should contain the same evidence.

---

## Commands

Run a command and capture stdout:

    c -- git status

    c -- jq '.' data.json

    c -- hostnamectl

This is useful for:

- diagnostics
- JSON inspection
- Git review
- system snapshots

---

# Destinations

## Automatic Destination (Default)

Default mode behaves as follows:

- clipboard when available
- stdout when no clipboard is available

Examples:

    c README.md

    git diff | c

This allows catcopy to work in both desktop and headless environments.

---

## Stdout

Force stdout output:

    c --stdout README.md

    c --stdout -- hostnamectl

This never touches the clipboard.

Useful for:

- SSH sessions
- pipes
- scripting
- CI environments

---

## Local Clipboard

Force local clipboard usage:

    c --clipboard README.md

    c --clipboard -- hostnamectl

If no clipboard backend is available, catcopy exits with an error.

---

## Remote Clipboard

Send a payload to another machine and copy it there:

    c --to turbopi README.md

    c --to 100.87.218.21 -- hostnamectl

Remote mode transfers payloads over SSH.

The destination machine must:

- be reachable through SSH
- have catcopy installed
- have a usable clipboard backend

Localhost is detected automatically and handled without SSH:

    c --to localhost README.md

### Remote command to local clipboard

The opposite direction does not use `--to`.

To run a command on another machine while copying its output to the clipboard
of the machine where you are sitting, keep `c` outside SSH:

    ssh lucy 'command' 2>&1 | tee >(c)

The data path is:

    remote command -> SSH -> local c -> local clipboard

Here `c` runs locally. The remote machine only produces command output, so it
does not need clipboard access or catcopy installed.

By contrast:

    c --to lucy README.md

uses the opposite data path:

    local source -> SSH -> remote c -> remote clipboard

Use `--to HOST` when the destination clipboard is remote. Put `c` outside
`ssh` when the destination clipboard is local.

---

# Batch Mode

Batch mode accumulates multiple command captures into a single payload.

Clear batch:

    c --batch debug --clear

Append commands:

    c --batch debug -- git status

    c --batch debug -- git diff --stat

    c --batch debug -- jq '.' config.json

Show batch:

    c --batch debug --show

Print batch path:

    c --batch debug --path

Each batch records:

- command
- exit status
- cleaned output

Batch cleaning is intentionally lossy: ANSI control sequences are removed,
carriage-return progress updates are reduced to their final line, and selected
spinner prefixes/control bytes are stripped. This mode preserves non-UTF-8
bytes, but these cleanup rules can alter payload bytes. Use raw batch mode when
the exact command output matters:

    c --batch archive --raw -- command-that-emits-binary-data

Raw mode preserves command output bytes within the framed batch record.

Catcopy requires its state directory to be owned by the current user with mode
0700, batch files with mode 0600, and every ancestor directory to be non-writable
by other UIDs or protected by the sticky bit. Unsafe pre-existing paths are
rejected without changing them. Processes running as the same UID share the
trust boundary and can still modify the directory concurrently outside Catcopy.

Example:

    ===== COMMAND =====
    git status

    ===== EXIT STATUS =====
    0

    ===== OUTPUT =====
    On branch main

---

# ANSI Cleanup

Batch mode automatically removes common terminal formatting:

- ANSI escape sequences
- progress bars
- spinners
- carriage-return updates

Useful for:

- Ollama
- long-running diagnostics
- terminal captures
- interactive tools

Example:

    c --batch llm -- ollama run qwen3:8b "Explain this code"

---

# Clipboard Backends

catcopy supports:

- wl-copy
- xclip
- xsel
- pbcopy

Display detected backends:

    c --backends

Select a backend explicitly:

    c --backend xclip README.md

    c --backend wl-copy README.md

Override auto-selection priority:

    CATCOPY_PRIORITY=xsel,xclip,wl-copy,pbcopy c README.md

---

# Environment Variables

Remote clipboard defaults:

    C_REMOTE_DISPLAY=:0.0

    C_REMOTE_SESSION=x11

Override when necessary:

    C_REMOTE_DISPLAY=:1 c --to workstation README.md

---

# Installation

Install from source:

    sudo ./install.sh

Installed commands:

    /usr/local/bin/c
    /usr/local/bin/catcopy

---

# Build Debian Package

Build:

    ./build-deb.sh

Install:

    sudo apt install ./dist/catcopy_0.1.0_all.deb

---

# Uninstall

    sudo ./uninstall.sh

---

# Examples

Copy files:

    c README.md script.py

Capture command output:

    c -- git status --porcelain=v1 --branch

Copy JSON extraction:

    c -- jq '.items[] | .name' data.json

Remote clipboard transport:

    c --to turbopi README.md

Remote diagnostics:

    c --to 100.87.218.21 -- hostnamectl

Headless output:

    c --stdout README.md

---

# Design Philosophy

catcopy does not attempt to interpret or modify payload content.

Its purpose is to provide:

- deterministic capture
- explicit transport boundaries
- minimal workflow friction
- terminal interoperability
- reliable clipboard transport
- reliable remote transport

If output is malformed, the preferred fix is usually:

- adjusting the command
- disabling formatting at the source
- using cleaner CLI options

rather than mutating payloads aggressively inside catcopy.

---

# Positioning

catcopy is not:

- a clipboard manager
- a shell replacement
- a terminal multiplexer

catcopy is a text transport utility for terminal workflows.

---

# License

MIT

# Author

Tor Matz Andrén

https://jarri.systems

https://www.gbsproductions.se

## Content-aware file transport

Catcopy automatically distinguishes ordinary UTF-8/ASCII
text files from binary files when copying file operands
to a clipboard.

    c README.md
    c archive.tar.gz
    c image.png
    c archive.tar.gz image.png

Text files retain their existing transport headers.

Binary files use native text/uri-list clipboard
transport through xclip or wl-copy. Mixed text and
binary selections are transported as file references.

Explicit overrides:

    c --file README.md
    c --text README.md

File references require the original files to remain
available until the receiving application reads them.

Automatic content detection uses libmagic (file)
and complete UTF-8 validation. Detection is heuristic;
use --file when exact file attachment semantics
are required.

Explicit --stdout preserves the original framed
file-content stream, including binary bytes.

Explicit --file requires a compatible clipboard
destination. Remote binary file attachments are not
yet implemented.

Stdin, command execution, batches and SSH text
transport retain their existing behavior.

## Pipeline status output

Successful stdin capture is silent by default.

    command 2>&1 | tee >(c)

This prevents asynchronous clipboard confirmations from
interfering with the next interactive shell prompt.

Explicit file and command operations retain their
normal confirmations.

Suppress successful operation messages:

    c --quiet README.md

Enable stdin capture confirmations:

    command | c --verbose

Errors remain visible regardless of the status mode.

Bash process substitution is asynchronous. A returned
shell prompt does not itself guarantee that the
clipboard update has completed.
