# CatCopy 1.0 compatibility

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

## CC1-05A: Explicit stdout transport

Preserve exact legacy stdin bytes, file framing and
successful file-capture status messages.

The native implementation additionally accepts:

    c --text --stdout FILE

The legacy implementation accepts:

    c --stdout --text FILE

Both native arrangements produce the same output
as the supported legacy arrangement.

This is an intentional parser extension, not a
requirement to reproduce unsupported legacy syntax.

Qualification is limited to tested argument arrangements.
Complete argument parsing, diagnostic parity on failure,
command capture and other legacy operations remain pending.

## CC1-07B.1: Executable-name compatibility interface

A single native executable provides two presentation
interfaces selected by its invocation basename.

The c and catcopy basenames select the user-facing
compatibility interface.

The catcopy-native basename retains the explicit
native interface.

Compatibility stdin capture defaults to publication
in the native user clipboard, independently of any
graphical environment.

This deliberately replaces legacy graphical-backend
availability detection and implicit stdout fallback.

Explicit --stdout remains available for terminal
transport without clipboard mutation.

Successful stdin capture remains silent by default.
Quiet and verbose status controls are supported.

The familiar shell pipeline and tee process-substitution
workflows are qualified against the native clipboard.

Explicit native selection operations remain accessible
through the compatibility executable names.

Both interfaces share the same selection engine and
storage policy.

No separate clipboard storage, external clipboard
utility or resident service is introduced.

This is an isolated development entry point.
The production c and catcopy commands remain unchanged.

Remaining compatibility work includes file sources,
implicit command capture, batch automatic destinations,
backend reporting and remote transport.

Legacy command failure publication differs from the
explicit native command transaction policy. That
difference must be addressed at the compatibility
boundary rather than by weakening native capture.

Optional graphical interoperability is separate from
the native compatibility interface and its dependencies.

## CC1-07B.2A: Native file sources

The native file-source implementation retains opened
regular-file descriptors across validation,
classification and framed payload preparation.

Nonblocking opening avoids waiting indefinitely on
FIFO operands before regular-file validation.

All operands are opened and validated before framed
or URI output begins.

Regular-file symlinks remain supported.

Native classification uses bounded-memory streaming
UTF-8 validation and explicit binary control-byte
detection.

Empty files are text. Invalid or incomplete UTF-8,
NUL and selected binary control bytes select file
references.

Mixed selections select file references.

This policy deliberately replaces the external file
utility's libmagic heuristics. It does not claim
exact classification equivalence for every format.

Explicit text and file-reference overrides will
remain available in the compatibility interface.

Legacy transport framing is centralized and shared
with explicit stdout transport.

File URI generation preserves Unix path bytes using
percent encoding and CRLF record delimiters.

File references identify original paths, not embedded
file contents. Original files must remain available
to consumers.

Retaining a source descriptor does not create an
immutable snapshot of a concurrently modified file.

Explicit native --classify-files and --file-uris
operations emit inspection or representation output
without modifying clipboard state.

Compatibility file publication will consume the same
source implementation.

No external classifier, URI generator, graphical
dependency or resident service is introduced.

## CC1-07B.2B: Compatibility file publication

    c FILE [FILE ...]
    c --file FILE [FILE ...]
    c --text FILE [FILE ...]
    c --stdout FILE [FILE ...]

Compatibility file capture uses the shared native
regular-file source implementation.

Automatic classification selects framed text when
all source files satisfy the native text policy.
Mixed and binary selections use file references.

Explicit --file forces URI references.
Explicit --text forces legacy byte-preserving framing.

Explicit stdout defaults to framed transport and
rejects forced file-reference mode.

File references are published with text/uri-list.
They identify original filesystem paths, not embedded
artifact contents.

Framed content satisfying the native text policy is
published with text/plain;charset=utf-8.

Other framed content is published as untyped bytes.
This preserves forced binary framing and unusual
filename bytes without a false text declaration.

The actual prepared framed representation is
classified before publication, including filenames.
This also accounts for changes to source contents
between initial classification and preparation.

Payload preparation uses anonymous storage.
The existing selection publication engine provides
atomic clipboard replacement.

Failed file preparation preserves the old selection.

Quiet mode suppresses success messages.
Normal file capture retains familiar status output.

No independent clipboard storage or new external
runtime dependencies are introduced.

File references require original source paths to
remain available to consumers. They are not a remote
artifact transport mechanism.

Ordinary command capture, legacy automatic batch
destinations, backend diagnostics and remote
transport remain subsequent compatibility work.

## CC1-07B.3A: Compatibility batch operations

    c --batch NAME -- COMMAND
    c --batch NAME --raw -- COMMAND
    c --batch NAME --show

The compatibility executable names select automatic
native user clipboard publication for command reports
and batch show.

Explicit stdout overrides automatic publication.

Completed unsuccessful commands and recognized launch
failures retain and publish their diagnostic reports
before returning the original command status.

The explicit native executable retains independent
default command accumulation and stdout retrieval.

Both interfaces reuse the same parser, execution
engine, storage engine and export implementation.

The independent --append operation never implicitly
publishes user clipboard content, regardless of
executable name.

Clear and path export remain independent operations.

Clear releases committed report storage and retained
snapshot exports rather than creating an empty
legacy batch file.

Path returns a committed snapshot, not mutable
transaction storage.

Quiet and verbose status options are recognized
before the command execution separator.

Compatibility success messages do not reproduce
obsolete legacy internal storage paths.

No changes to storage transactions, process
supervision or terminal normalization are introduced.

## CC1-07B.4A: Ordinary command capture

    c -- COMMAND [ARG ...]
    c --stdout -- COMMAND [ARG ...]

The compatibility command consumer reuses the native
command supervisor and anonymous payload preparation.

Command stdout is captured byte-for-byte.
Command stderr and stdin remain inherited.

Original command arguments are passed directly
without shell evaluation.

Successful commands publish their captured output,
including an empty payload.

Unsuccessful commands with captured output publish
that output before returning the original status.

Unsuccessful commands without captured output
preserve the existing destination.

Recognized launch failures preserve the existing
clipboard and conventional exit status.

External cancellation during command execution
prevents destination publication.

These compatibility semantics deliberately differ
from explicit native command capture, which
preserves the existing clipboard on unsuccessful
commands and empty stdout.

Both policies reuse the same command supervisor
and selection publication implementation.

Explicit stdout transports captured bytes without
mutating clipboard state.

Quiet mode suppresses CatCopy success messages,
not command stderr or failure diagnostics.

The compatibility consumer currently prepares
captured bytes in anonymous native storage before
destination publication.

The accepted command supervisor, process ownership,
terminal ownership and storage implementation
remain unchanged.

Cancellation during post-execution preparation or
destination publication is not comprehensively
qualified by this milestone.

Dedicated compatibility command PTY qualification
remains outstanding.

No additional runtime dependencies are introduced.

## CC1-07B.4B: Compatibility controlling-terminal qualification

The ordinary compatibility command interface is
qualified against an actual controlling pseudoterminal.

Interactive commands receive terminal input through
the shared native foreground ownership implementation.

Command stdout is captured independently of inherited
stderr.

Interactive command failures retain captured output
according to compatibility publication policy.

Actual keyboard-generated SIGINT terminates the
foreground command and retains captured diagnostics.

External cancellation of CatCopy during command
capture preserves the previous clipboard publication.

Original foreground terminal ownership is restored
in all qualified scenarios.

This qualification changes no runtime implementation.

The existing limitations concerning full shell job
control, escaped descendants and cancellation outside
active command capture remain applicable.

Local compatibility capture development is closed.
Backend diagnostics, remote transport and release
integration remain outstanding.

## CC1-07C.1: Native backend policy

    c --backend native
    c --backend auto
    c --backends

Native is the standalone default clipboard backend.

Auto selects native independently of graphical
environment variables and external executable
availability.

CATCOPY_PRIORITY no longer redirects native
clipboard operations to external utilities.

Explicit requests for legacy graphical backends
fail with an interoperability diagnostic.

No legacy backend name silently aliases native.

Backend diagnostics are emitted to stderr and
do not consume input or mutate clipboard state.

The diagnostic report describes compiled native
capabilities, not proof of current filesystem
accessibility or successful graphical integration.

Graphical environment variables are informational.

Backend selectors are resolved before capture
dispatch. Native option operands and command
arguments remain intact.

Backend diagnostics cannot be combined with
capture operations.

Optional graphical adapters remain a separate
integration concern.

The native engine does not acquire dependencies
on X11, Wayland, external clipboard utilities
or resident services.

Production CatCopy remains unchanged.

## CC1-07D.1: Explicit native SSH transport

    catcopy-native --send-clipboard HOST
    catcopy-native --receive-clipboard SIZE

The optional SSH transport uses the existing OpenSSH
client and its authentication and host verification.

No independent SSH implementation, listener or
resident transport service is introduced.

The sender prepares the complete payload anonymously
before opening the SSH connection.

The SSH host is passed as a literal argument and
validated before input preparation.

The remote command contains a fixed receiver operation
and a decimal payload length.

The receiver stages the complete payload anonymously
and rejects both incomplete and excess input before
native clipboard publication.

Successful transfer replaces only the destination
user clipboard. Local clipboard state is unchanged.

Payload bytes, including empty and binary payloads,
are preserved.

The initial transport publishes untyped bytes.
Typed representation transport and actual file
artifact exchange are separate concerns.

SSH protects the authenticated communication channel.
The declared length detects incomplete transfer.
This protocol does not independently verify SHA-256.

SSH transport failure after remote publication may
leave the sender uncertain about the result.

No automatic retry or exactly-once delivery guarantee
is introduced.

SSH process ownership reuses the existing native
command supervisor.

Initial acceptance uses an isolated SSH test double
and the actual native receiver. It qualifies argument
construction, payload handling and receiver publication,
not real network authentication or SSH interoperability.

Real SSH qualification and compatibility --to dispatch
remain outstanding.

The remote native executable must be installed and
accessible through the remote account's command path.

The local native clipboard engine does not require SSH
unless remote delivery is explicitly requested.

## CC1-07D.2: Real cross-architecture SSH qualification

CatCopy was cross-compiled on TMW for
aarch64-unknown-linux-gnu using the retained Rust
toolchain and GNU ARM64 cross-compiler.

Both architectures use the same source revision
and locked dependencies.

The ARM64 executable passed an emulated smoke test
before physical-device qualification.

Real authenticated OpenSSH transport was qualified
from x86-64 TMW to ARM64 JarriPi5 over Tailscale.

Strict host key verification remained enabled.

Qualification used the existing administrative
identity rather than the specialized publisher
account.

The remote executable identity was verified with
SHA-256 before execution.

Exact 16 MiB binary delivery was verified by byte
comparison and independent SHA-256 measurement.

Local clipboard identity remained unchanged.

Incomplete and excessive remote input was rejected
without replacing the existing remote publication.

Empty payload delivery was qualified.

Both clipboard namespaces were isolated from
normal user selections.

A temporary test adapter redirected the fixed remote
operation to the isolated executable and storage.
The underlying authentication and network transport
used real OpenSSH.

The temporary remote executable and both test
selection stores were released.

No compiler, package, persistent service or
configuration change was introduced on JarriPi5.

Production executable discovery remains a subsequent
deployment requirement.

Engineering SSH invocations not carrying payloads
explicitly isolate stdin with -n to prevent consumption
of the surrounding execution heredoc.

No runtime source changes were required.

## CC1-07D.3A: Compatibility SSH destinations

    c --to HOST
    c --to HOST FILE [FILE ...]
    c --to HOST --text FILE [FILE ...]

Compatibility remote capture reuses the qualified
native SSH sender and receiver.

Host validation precedes capture and transport.

Conflicting destinations fail without publication.

Stdin and framed file payloads retain exact bytes.
Remote delivery does not replace the local clipboard.

Automatic binary or mixed file-reference selections
are refused for remote transport.

Explicit --text permits framed arbitrary bytes,
including binary source content.

Remote path references are not treated as actual
transferred file artifacts.

Localhost, 127.0.0.1 and the current kernel hostname
select direct local publication without SSH.

Explicit user-qualified destinations retain SSH
semantics, even when addressing a local machine.

Remote stdin capture is silent on success by default.
Verbose mode enables confirmation messages.
Quiet mode suppresses file capture confirmations.

The optional SSH client retains its existing
authentication and host verification configuration.

No changes to the previously qualified wire format,
receiver implementation or SSH sender are introduced.

Compatibility command and batch remote destinations
remain outstanding.

This qualification uses an SSH test double and the
actual receiver. Real cross-architecture transport
was separately qualified in CC1-07D.2.

## CC1-07D.3B: Remote ordinary command destinations

    c --to HOST -- COMMAND [ARG ...]

The source command executes locally.

Command stdout is captured through the existing
native command supervisor and compatibility consumer.

The completed anonymous payload is delivered through
the qualified SSH transport instead of replacing
the local clipboard.

Successful commands deliver captured output,
including an empty payload.

Failed commands with captured stdout deliver
that output before returning the original command
status, provided delivery succeeds.

Failed commands without output and command launch
failures do not initiate SSH delivery.

Transport failure takes precedence over the original
source command status and is reported as an
infrastructure failure.

Inherited command stderr remains local.

Literal arguments are passed to the source executable
without shell evaluation.

Local destination aliases bypass SSH and retain
ordinary local command publication.

No independent remote command execution interface
is introduced.

The native command supervisor, SSH transport,
receiver and storage engines remain unchanged.

Cancellation outside active supervised execution
retains the previously documented limitations.

Remote batch destination integration remains
outstanding.

## CC1-07D.3C: Remote batch destinations

    c --to HOST --batch NAME -- COMMAND
    c --to HOST --batch NAME --raw -- COMMAND
    c --to HOST --batch NAME --show

Source commands execute locally.

Batch reports remain committed in local native
batch storage.

Remote publication exports a bounded committed
report snapshot through the existing SSH transport.

Anonymous preparation is completed before network
transmission. No batch mutation lock is held during
network delivery.

Successful and unsuccessful source commands retain
their ordinary batch reporting semantics.

When delivery succeeds, the original command status
is preserved.

When delivery fails, the committed local report
remains available and the infrastructure failure
takes precedence over the source command status.

A subsequent remote --show may deliver the committed
report without executing the original command again.

No automatic retry or command re-execution occurs.

External cancellation during active source command
capture prevents append and remote delivery.

Remote delivery preserves local clipboard identity.

Local destination aliases bypass SSH.

Explicit --to is restricted to batch command and
show operations through the compatibility entry
points. Independent append, path and clear operations
do not accept remote destinations.

The explicit native batch interface retains its
previous independent destination contract.

Batch recognition skips known option operands so
literal native MIME, selection and representation
arguments are not mistaken for batch selectors.

The underlying batch storage, command supervision,
SSH transport and receiver implementations remain
unchanged.

Remote export uses untyped clipboard bytes. Actual
file artifact exchange and typed remote representation
transport are outside this compatibility milestone.

Uncertain remote publication after connection loss
and cancellation outside active supervised capture
retain their documented limitations.

The integrated remote compatibility interface is
qualified using an isolated SSH test double and
actual native receiver. Physical x86-64 to ARM64
OpenSSH transport was separately qualified.

An initial acceptance fixture incorrectly expected
one trailing newline where the source command and
report framing each contributed a newline.

Exact byte inspection confirmed existing framing.
The fixture was corrected without modifying runtime
implementation or removing either newline.

Remote clipboard compatibility feature development
is closed within the documented native scope.

Production deployment and optional graphical
interoperability remain outstanding.
