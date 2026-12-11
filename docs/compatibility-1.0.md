# CatCopy 1.0 compatibility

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
