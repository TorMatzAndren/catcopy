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
