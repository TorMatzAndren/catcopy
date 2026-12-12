# CatCopy native Wayland interoperability

## Component boundary

catcopy-wayland is an optional graphical protocol adapter.
The native engine remains independent of graphical sessions.

The user-facing c interface retains its established semantics.
Graphical interoperability does not create another history store,
application messaging system or mandatory native daemon.

## Upstream protocol policy

Prefer ext-data-control-v1 when available.
Support wlr-data-control-unstable-v1 for existing compositors.
The WLR protocol is deprecated by its retained upstream definition.

Only one data-control protocol is selected per connection.
Runtime negotiation does not imply runtime protocol fallback
after a failed or partially completed publication.

Both protocols are per-seat.
Ambiguous multi-seat environments are rejected until explicit
seat-selection support is implemented.

The regular clipboard is the initial interoperability target.
Primary selection must not implicitly enter clipboard history.

## Dependency boundary

wayland-client 0.31.15
wayland-protocols 0.32.13
wayland-protocols-wlr 0.3.12

Use the native Rust backend rather than the system Wayland
client library. Preserve existing native dependency identities.

The Wayland adapter is not a default workspace member.

## Qualified environment

CC1-11A.2-R1 established an isolated KWin 6.3.6 virtual
compositor on TMW without installing system packages.

Actual registry:
- One seat: seat0
- WLR data-control version 2
- EXT data-control unavailable

Independent wl-copy and wl-paste transfers preserved exact
UTF-8 and binary representations, including 16 MiB binary data.
Selection clearing released the independent source.

These are test-environment results, not CatCopy adapter
transfer qualification.

## CC1-11B.1

Introduces the optional native component, registry discovery
and deterministic protocol-version negotiation.

The probe does not bind data devices, access clipboard payloads,
modify selections, or open the native store.

Protocol negotiation is tested independently of a compositor.
Actual registry discovery is qualified against isolated KWin.

EXT device binding and transfers remain unqualified.

## Subsequent implementation requirements

- One descriptor-driven event loop.
- Nonblocking, bounded streaming transfers.
- No periodic polling while idle.
- Exact publication identity and MIME representation semantics.
- Reuse native history and privacy primitives.
- Conservative handling of ambiguous graphical reconciliation.
- No global content-hash suppression of deliberate publications.
- No concurrent competing X11 and Wayland synchronization
  within a single graphical session.
- Preserve the native clipboard on compositor failure.
- Qualify actual interoperability and resource costs before
  production deployment.

Privacy indications communicate history exclusion, not
authenticated source identity or clipboard access control.

## CC1-11B.2 — Read-only data-device observation

Both EXT and WLR dispatchers feed one shared offer and
selection lifecycle. Only the negotiated protocol is bound.

The selected seat and manager are bound explicitly.
Clipboard replacement destroys the previous offer.
Primary selection remains independent of ordinary
clipboard generations.

The observer requests no payloads, modifies no selections,
and does not open or mutate the native store.

Selected seat removal, selected manager removal, device
invalidation and compositor disconnection terminate observation.

Actual KWin qualification covers initial empty selection,
UTF-8 and binary offers, independent primary selection,
32 consecutive replacements, clearing, descriptor stability,
healthy idle operation and compositor loss.

The initial acceptance fixture failed because mutable
Python bytearrays were used as dictionary keys. A separate
document portal FUSE mount complicated fixture cleanup.
CC1-11B.2-R1 corrected both fixture problems without changing
the Rust implementation.

EXT dispatch is compiled but actual EXT compositor
interoperability remains outstanding.

This diagnostic observer is not yet a production
synchronization service. Native subscription integration,
nonblocking payload streaming, backpressure and production
diagnostic policy remain subsequent implementation boundaries.

## CC1-11C.1 — Direct retained representation access

The native store exposes RepresentationReader through
SelectionSnapshot::into_representation_reader.

The reader retains the original publication inode through
an owned descriptor and a validated representation extent.

Positional reads operate relative to the representation.
They cannot expose native format headers or adjacent
bundle representations.

Cloned readers retain independent sequential positions.
Selection replacement, clearing and successful historical
acknowledgement do not invalidate existing readers.

No additional payload inode or complete intermediate
representation is created by reader construction.

Existing MIME declarations and selection validation remain
authoritative. Reader creation does not change selection
ownership, history eligibility or retention state.

Ordinary streaming does not independently verify SHA-256.
The existing integrity verification contract is unchanged.

This is a storage primitive, not a graphical protocol
implementation or a kernel zero-copy guarantee.

Existing X11 and CLI consumers remain unchanged.
Wayland outgoing streaming will be its first adapter
integration. Other consumers may adopt it after separate
qualification.

## CC1-11C.2A — Nonblocking outgoing transfer primitive

The outgoing transfer engine adopts an owned recipient
descriptor and enables nonblocking writes.

Each scheduling step reads at most 64 KiB from the
original retained representation and performs at most
one successful write.

The scratch buffer belongs to the scheduler and can be
shared between independent transfers. No complete payload
copy or transfer-specific worker thread is required.

Only successfully written bytes advance the transfer
offset. Partial writes and backpressure preserve exact
representation boundaries. Unwritten data can be read
again from the original publication inode.

A disconnected recipient terminates only its own transfer.
Completed and disconnected transfers must be dropped by
the caller to release their descriptors.

Real Linux pipe qualification covers exact binary data,
empty representations, 16 MiB streaming, backpressure,
partial writes, independent recipients, source replacement,
clearing, bundle isolation and terminal state handling.

The engine assumes ordinary Rust executable SIGPIPE
handling. Other embedding environments must establish
their equivalent signal policy.

This component is not yet attached to compositor source
events. Descriptor readiness scheduling, transfer expiry,
resource admission and actual Wayland interoperability
remain the next integration boundary.

No existing native or X11 consumer has changed.
