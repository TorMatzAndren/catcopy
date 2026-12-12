# Optional X11 interoperability

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

## CC1-08B.2: Descriptor-driven event infrastructure

The native CatCopy core is independent of X11,
Wayland and graphical session services.

The separately deployable catcopy-x11 adapter uses
the existing cached x11rb 0.13.2 protocol library.

Default workspace builds exclude the adapter.
Native CLI dependencies do not include graphical
protocol libraries.

The initial adapter is observational only.

It subscribes to native user clipboard selection
notifications and XFixes CLIPBOARD ownership events.

Both sources share a single blocking descriptor
readiness loop.

There is no periodic polling, worker thread,
additional history database or independent
clipboard storage implementation.

The archived WS2 observer informed protocol
window construction and XFixes subscription.

Its independent history store, content classifier,
fixed polling interval and payload ceilings are
not restored.

Acceptance uses an isolated Xvfb server and
synthetic native selections.

Existing graphical clipboard contents, ClipboardBytes,
Jarri Register and production CatCopy remain untouched.

Actual bidirectional synchronization, MIME mapping,
incremental X11 transfers and synchronization identity
remain subsequent interoperability requirements.

Native selection notifications are state invalidations,
not a complete historical observation journal.

The adapter does not independently ingest history.

Idle measurements are observations of a finite
test interval, not universal performance guarantees.

## CC1-08B.3A: Direct native publication

    catcopy-x11 --provide

The optional adapter exposes native clipboard
representations to conventional X11 clients.

Native publication identity is retained.

Representations are prepared into anonymous files.
No independent persistent clipboard or history store
is introduced.

Ordinary valid UTF-8 text receives conventional
UTF8_STRING and text/plain aliases.

Binary content failing UTF-8 validation does not
receive text aliases.

Declared MIME representations retain exact bytes.
File references expose text/uri-list.

Multiple native representations can be advertised
and retrieved independently.

Repeated paste does not consume native selections.

TARGETS and TIMESTAMP requests are implemented.
Direct target discovery is covered by acceptance.

Server timestamp acquisition is integrated into the
ordinary event loop rather than consuming events
in a separate nested waiting loop.

Direct transfers have a temporary bounded allocation.
Requests exceeding direct transfer capacity are refused.

Incremental INCR transport is required before
production acceptance of large payloads.

External ownership changes, startup reconciliation,
bidirectional acquisition, synchronization echo
suppression and complete history integration remain
outstanding.

Concurrent native replacement is detected during
representation preparation and ownership acquisition.
Comprehensive race qualification remains outstanding.

This implementation is not production-ready.

Production graphical clipboard contents, ClipboardBytes,
Register history and installed CatCopy remain untouched.

## CC1-08B.3B.2: Outgoing incremental transport

Large clipboard representations are transmitted
using X11 INCR rather than refused at the direct
transfer threshold.

Each transfer retains the original anonymous
representation descriptor and its independent
logical offset.

Positional reads avoid shared seek-position races.

Incremental transfer chunks are bounded at 64 KiB,
subject to the server's request capacity.

The representation length and transfer offset use
64-bit values. The 32-bit INCR announcement is a
lower bound and saturates where necessary.

Transfer completion uses a zero-length property
of the original representation type.

Requestor destruction and inactivity release
outstanding transfer resources.

The provisional inactivity interval is 30 seconds.
This is a stalled-transfer resource lifetime policy,
not a payload size limit or total transfer duration.

The event loop uses a deadline only while
incremental transfers remain active.

Initial acceptance covers exact 16 MiB text and
binary transport, concurrent recipients, unchanged
native content, and existing direct operations.

An initial missing RequestConnection trait import
was corrected without modifying transfer semantics.

Controlled slow-recipient, publication replacement,
abandonment and provider idle-resource qualification
remain outstanding.

Native core and production installations remain
unchanged.

## CC1-08B.3B.3: Outgoing transfer lifetime

A controlled independent Xlib requestor qualifies
incremental transfer behaviour beyond ordinary
xclip retrieval.

The independent requestor is test infrastructure.
The production adapter does not depend on Xlib.

A paused requestor does not prevent independent
clipboard retrieval by another recipient.

An active incremental transfer retains its original
representation across native publication replacement.

Completed transfers release obsolete representations.

Requestor destruction releases abandoned transfers.

A live but inactive requestor releases its retained
transfer resources after the configured inactivity
interval without requiring client destruction.

Provider-mode CPU ticks, context switches, thread
count and proportional memory are independently
measured after active transfer completion.

Native clearing releases the final retained
representation.

The tests use private native storage and an
isolated Xvfb server.

No runtime implementation changes are required
by this qualification.

Outgoing incremental transport is accepted within
the tested scope.

Incoming acquisition, full bidirectional race
handling, conventional clipboard manager integration
and historical observation acceptance remain open.

## CC1-08B.4B.1: Conditional native publication

Incoming asynchronous graphical acquisition requires
an atomic native compare-and-replace primitive.

Checking selection identity outside the replacement
lock cannot prevent concurrent native publication
between validation and commit.

StoreDirectory::copy_bundle_if stages representations
using the existing native bundle implementation and
conditionally publishes under the existing selection
replacement lock.

An expected identity of None requires absence.

A mismatched current identity returns Ok(None)
without modifying the current selection.

Preparation and streaming remain outside the
replacement lock.

Existing unconditional publication APIs and storage
formats remain unchanged.

This is a narrowly scoped native source-freeze
exception required for safe graphical integration.

A conditional replacement guards native state at
commit time. It does not by itself establish global
ordering between independent X11 and native events.

An absent-present-absent sequence cannot be detected
using absence alone. The synchronization adapter
must additionally invalidate acquisition on
observed intervening native selection events.

Complete cross-domain ordering and graphical owner
validation remain adapter responsibilities.

Initial acceptance fixtures failed because temporary
directories did not satisfy the existing private
0700 storage permission requirement.

The fixtures were corrected. Runtime source identities
and existing permission enforcement remained unchanged.

No new persistent storage or graphical dependency
is introduced into the native engine.

## CC1-08B.4B.2–3: Incoming graphical acquisition

    catcopy-x11 --acquire

The isolated incoming acquisition mode observes
external XFixes clipboard ownership changes.

It negotiates TARGETS and acquires supported
byte-oriented MIME representations.

UTF8_STRING maps to text/plain;charset=utf-8.

Direct properties and incremental INCR properties
are streamed into anonymous preparation files.

Complete acquired representations are published
together using conditional native bundle publication.

The original graphical owner is not replaced.

Each acquisition uses a distinct requestor window,
isolating delayed responses from previous acquisitions.

### Observed INCR interoperability difference

The installed xclip 0.13 emits an INCR announcement
with the correct property type and 32-bit format,
but zero values and no remaining property bytes.

The initial receiver rejected this announcement
because it required exactly one 32-bit size value.

Acceptance now supports either one declared size
lower bound or an empty announcement with no
declared lower bound.

Other property validation remains unchanged.
Incremental transfers still require correctly
typed data chunks and a terminal empty property.

When a lower bound is supplied, receiving fewer
bytes than that bound remains an error.

When no size is supplied, completeness cannot be
independently established from an advertised size.
The receiver relies on protocol termination.

### Acceptance scope

Independent xclip and Qt graphical sources use
private native storage and an isolated Xvfb server.

Acceptance covers exact text, file references,
binary representations, large incremental transfers,
intentional identical copies, multiple representations,
preparation release and idle resource consumption.

Existing outgoing transport remains unchanged.

Controlled interruption, malformed protocol responses,
competing native publication, superseded acquisition
and combined bidirectional synchronization require
subsequent qualification.

Startup reconciliation, legacy text conversion and
incremental TARGETS negotiation remain outstanding.

No production history integration is introduced.

## CC1-08B.4B.4: Controlled incoming acquisition

An independent Xlib source announces a 128 KiB
incremental representation and pauses after
acknowledgement of its first 64 KiB chunk.

Tests qualify both standard nonempty INCR
announcements and the previously observed empty
xclip announcements.

The native selection remains unchanged while
an external representation is incomplete.

An observed native mutation cancels outstanding
external acquisition and releases preparation files.

A newer graphical owner supersedes the earlier
incomplete acquisition, even while the previous
source remains alive.

Current graphical owner termination preserves
the previous complete native publication.

A transfer terminating below its declared size
lower bound is rejected.

Incomplete acquisitions never become visible
as native clipboard publications in these tests.

No runtime source changes were required.

These controlled cases establish acquisition
cancellation and conditional publication behaviour.

They do not establish exhaustive global ordering
between independent graphical and native events.

Combined bidirectional synchronization, startup
reconciliation and graphical history integration
remain outstanding.

The independent Xlib source is test infrastructure,
not a production dependency.

## CC1-08B.5A–B: Unified synchronization

    catcopy-x11 --sync

Incoming and outgoing graphical transport share
a single process and descriptor-driven event loop.

Imported native publication identities are retained
for as long as that native publication remains
current, preventing immediate synchronization echoes.

Both incoming and outgoing active transfer deadlines
participate in the same event wait.

With no active transfer, the adapter sleeps
indefinitely until a descriptor becomes ready.

Startup prefers existing graphical ownership.
If no graphical owner exists, existing native
content is exposed to X11.

This is an explicit startup reconciliation policy,
not a comparison of independent publication clocks.

Acceptance covers native and graphical startup,
alternating bidirectional publications, distinct
identical copies, synchronization echo prevention,
file references, exact 16 MiB binary transport,
provider-owned clearing and unified idle efficiency.

The existing outgoing lifetime acceptance is
retained.

Remaining qualification includes controlled races
in unified mode, external-owner clearing policy,
clipboard-manager takeovers, restart identity
reconciliation and actual desktop integration.

Canonical ClipboardBytes and Register history
remain unchanged.

No production installation is performed.

## CC1-08B.5C.2: Explicit unified clipboard clearing

An observed native clipboard clear in unified
synchronization mode releases conventional X11
CLIPBOARD ownership, including external ownership.

An absent native selection at adapter startup is
not interpreted as an explicit clear operation.

A subsequent native publication or validated
external ownership change can supersede a pending
graphical clear.

Graphical release uses a server-generated timestamp.

Independent acquisition mode retains its existing
non-owning behaviour.

The native storage engine, CLI and storage formats
remain unchanged.

Clearing the current user selection does not delete
historical observations, affect other named
selections or modify X11 PRIMARY.

Acceptance covers ordinary explicit clearing with
adapter-owned and externally owned selections.

Concurrent clear ordering, idempotent native clears
when the selection is already absent, and actual
clipboard-manager persistence behaviour remain
outside this initial qualification.

## CC1-08B.5C.3: Real XFCE persistence observations

XFCE 4.20.1 was exercised in an isolated Xvfb
server with private D-Bus, HOME, XDG directories
and native CatCopy storage.

An independent xclip source terminated without
establishing graphical clipboard persistence.

A SAVE_TARGETS request from a separate requestor
produced unsuccessful acknowledgement and an
empty manager-owned selection advertising only
TARGETS and MULTIPLE.

Native content and identity survived both cases.

A real Qt application performing graceful shutdown
successfully transferred clipboard ownership to
the XFCE clipboard manager.

Exact UTF-8 bytes were preserved.

Observed original owner: 0xc00005.
Observed manager owner: 0x400003.

Both ownership notifications reported the same
selection timestamp: 364769154.

The resulting native representation metadata
retained identical MIME types, byte counts and
SHA-256 values, but acquired a new publication ID.

This is an observed unnecessary native publication
during graphical clipboard persistence.

Forced Qt termination instead left no graphical
owner while preserving native content and identity.

These cases distinguish actual clipboard-manager
persistence from intentional user publications.

Broad content-based deduplication is inappropriate.

The next implementation will qualify narrowly
identified manager handoffs using ownership
provenance, selection timestamps, representation
integrity and current native publication identity.

Recovery after external owner destruction is a
separate policy and is not yet implemented.

No production clipboard, canonical Register
history or installed executable was modified.

## CC1-08B.5C.4B: Manager persistence identity

External acquisition retains successful publication
provenance in adapter process memory.

A manager persistence candidate requires:

- Current owner is the registered CLIPBOARD_MANAGER.
- Previous acquisition originated from another window.
- Registered manager window has not changed.
- Nonzero selection timestamp matches the previous
  successfully acquired publication.
- Expected native publication identity still matches.

Candidate representations are acquired normally.

The complete ordered MIME representation sequence
is compared with existing native metadata using
byte counts and streaming SHA-256 verification.

Graphical owner, manager owner and current native
identity are checked again before suppression.

A verified matching handoff retains the existing
native identity without generating another
native selection publication.

Ordinary acquisition remains the default when
persistence constraints or representation comparison
do not match.

Intentional identical copies are not generally
deduplicated.

Real isolated XFCE 4.20.1 and graceful Qt shutdown
provide the positive persistence acceptance case.

Existing ordinary bidirectional synchronization
and interrupted acquisition tests remain accepted.

The mechanism is an interoperability heuristic,
not an X11 authentication or authorization boundary.

Provenance is not persisted across adapter restarts.

Native storage, CLI, formats and dependencies remain
unchanged.

Restoration after external owner destruction and
actual ClipboardBytes history integration remain
separate engineering tasks.
