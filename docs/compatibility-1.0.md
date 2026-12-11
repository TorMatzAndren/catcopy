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
