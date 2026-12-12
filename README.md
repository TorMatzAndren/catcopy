# CatCopy

**One command. Content-aware native data exchange.**

CatCopy is a lightweight native data-exchange engine
for terminal, developer and graphical workflows.

CatCopy 1.0 separates native storage, optional graphical
interoperability, historical delivery and explicitly
addressed application data exchange.

Development version: 1.0.0-alpha.1.

The production 0.4.x implementation remains documented
in [the legacy README](docs/legacy-0.4-readme.md).

## Quick start

    command 2>&1 | tee >(c)
    git diff | c
    c main.rs README.md
    c archive.tar.gz
    c --file README.md
    c --paste
    c --inspect
    c --types
    c --clear

The `c` and `catcopy` entry points provide the native
compatibility interface.

The `catcopy-native` entry point exposes explicit native
storage and selection operations.

The native engine does not require a graphical session,
external clipboard utility or permanently running daemon.

## Graphical interoperability

Optional adapters connect the native clipboard to a
graphical session:

    catcopy-x11 --sync
    catcopy-wayland --sync

Run only the adapter appropriate to the active graphical
session. Adapters require access to that session.

Wayland supports protocol negotiation for EXT and WLR
data-control. Actual compositor qualification currently
covers KWin with WLR data-control version 2.

X11 and Wayland synchronization remain outside the
native storage engine.

Neither graphical adapter is necessary for headless use.

## Installation status

The native 1.0 package suite is undergoing release
qualification.

The intended Debian package layout is:

- catcopy: native engine and compatibility entry points.
- catcopy-x11: optional X11 interoperability.
- catcopy-wayland: optional Wayland interoperability.

Do not use the historical source installer to deploy
the native 1.0 candidate.

## Content-aware capture

Text files are captured with source boundaries.

Binary files are normally represented as file references.
Use `--file` to force file-reference semantics and
`--text` to force text capture.

    c --file archive.tar.gz
    c --text README.md
    c --stdout README.md

File references are not copies of the referenced file.
The original file must remain accessible to its recipient.

Remote clipboard transport does not constitute a general
remote artifact retrieval or file-transfer mechanism.

## Commands and diagnostics

    c -- git status
    c --stdout -- hostnamectl

Compatibility command capture preserves the command
exit status and retains nonempty diagnostic output
from failed commands.

Successful empty compatibility output is a valid
clipboard publication.

Explicit native command capture is transactional:

    catcopy-native --copy -- COMMAND

Failed commands and empty command output preserve the
previous native selection.

Bash process substitution is asynchronous. Returning to
the prompt does not establish that a copy has completed.

## Private clipboard publications

    printf 'sensitive content' | c --private
    c --private private-notes.txt
    c --private -- COMMAND

Private publications remain available for ordinary paste
but are excluded from native historical retention.

Graphical adapters communicate supported privacy
indications. External applications or clipboard managers
may ignore or remove these indications.

Private mode is not encryption, secure erasure,
redaction or clipboard access control.

## Remote clipboard transport

    c --to workstation README.md
    c --to workstation -- hostnamectl
    c --private --to workstation private-notes.txt

Remote transport uses optional OpenSSH and requires
a compatible native receiver on the destination.

Privacy-aware transport does not silently downgrade
to an ordinary publication.

To capture remote diagnostics locally:

    ssh workstation 'hostnamectl' 2>&1 | tee >(c)

This operation does not require CatCopy on the remote host.

## Named batches

    c --batch debug --clear
    c --batch debug -- git status
    c --batch debug -- free -h
    c --batch debug --show
    c --batch debug --path

Named batches accumulate reports independently of
clipboard publication.

Raw command capture is available with `--raw`.

Private clipboard export excludes the exported
publication from history, not the underlying batch.

## Native storage and history

Native operations include named selections,
multi-representation publications, identity-conditional
retrieval and one-time consumption.

    catcopy-native --help

The default store is /run/user/UID/catcopy, with a
private fallback when the canonical runtime directory
is absent.

Use --store or CATCOPY_STORE for explicitly isolated
storage.

Historical retention is opt-in. Its per-store
.observation-policy configuration establishes pending
byte and publication budgets.

ClipboardBytes consumes native pending observations.
Jarri Register provides canonical historical ingestion,
durable publication receipts and provenance.

Pending evidence is acknowledged after durable delivery.

Runtime pending retention is not persistent across reboot.
Budget exhaustion can prevent retention of a new
publication without preventing clipboard use.

See [observation retention](docs/observation-retention.md).

## Engineering qualification

Build and test using the pinned Rust toolchain:

    cargo fmt --all -- --check
    cargo clippy --offline --locked --workspace --all-targets -- -D warnings
    cargo test --offline --locked --workspace

Construct native release executables:

    cargo build --offline --locked --release \
        -p catcopy-cli -p catcopy-x11 -p catcopy-wayland

Actual graphical qualification uses isolated compositor
fixtures and independent clipboard clients.

See [Wayland interoperability](docs/wayland-interoperability.md)
for measured performance, reliability evidence and
qualification boundaries.

## Limitations

- File classification is heuristic.
- Graphical interoperability requires a compatible session.
- EXT data-control runtime qualification remains pending.
- Arbitrary third-party clipboard-manager privacy
  preservation cannot be guaranteed.
- Clipboard privacy is publication-scoped.
- Simultaneous cross-system ownership changes are not
  globally atomic.
- Build reproducibility remains a release qualification
  requirement.

## License

See [LICENSE](LICENSE).

## Jarri Systems

Built for practical terminal and engineering workflows.
