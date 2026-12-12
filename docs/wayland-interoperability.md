# CatCopy native Wayland interoperability

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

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

## CC1-11C.2B — Native outgoing publication

The optional --provide operation exposes exact native
MIME representations through the negotiated Wayland
data-control protocol.

Source objects retain positional representation readers.
Send events adopt recipient descriptors and schedule
bounded nonblocking transfers.

One event loop integrates Wayland socket readiness,
native selection notifications and outgoing descriptors.

No complete intermediate payload representation is
created by the provider.

External graphical selections are not imported.
Subsequent native publications may reclaim ownership.
Native clear propagates to the graphical clipboard.

Private publications are explicitly rejected until
graphical history-exclusion indications are qualified.
The native private publication remains intact.

The provisional scheduler admits 64 concurrent transfers
and expires transfers after 30 seconds without progress.
These are resource and liveness policies, not payload
size limits.

Initial actual KWin acceptance passed every functional
assertion. Fixture cleanup encountered a race between
mount discovery and independent portal unmounting.

CC1-11C.2B-R1 corrects both retained fixtures without
modifying the Rust provider implementation.
Actual mount absence is the authoritative cleanup result.

### Initial functional measurements

TMW, isolated KWin 6.3.6, WLR data-control v2:
- 16 MiB transfer: 44.063 ms
- Effective end-to-end throughput: approximately 363.1 MiB/s
- PSS: 953 KiB
- RSS: 2656 KiB
- Private dirty memory: 944 KiB
- Threads: 1
- Observed idle CPU ticks: 0
- Observed idle context switches: 0

These are individual end-to-end measurements, not
statistical throughput benchmarks.

### Repeated qualification measurements

- PASS: Exact outgoing binary 0 bytes, 0.002309s
- PASS: Exact outgoing binary 65536 bytes, 0.002194s
- PASS: Exact outgoing binary 16777216 bytes, 0.043795s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2660 kB
- Pss:                 969 kB
- Private_Dirty:       960 kB
- Effective 16 MiB throughput: 365.34 MiB/s

### Remaining qualification boundaries

Exact stored MIME types are supported. Text aliases,
graphical privacy indications, EXT compositor testing,
actual stalled-recipient scheduling, compositor socket
backpressure and production diagnostic output policy
remain outstanding.

Incoming acquisition and bidirectional synchronization
are not implemented by this checkpoint.

Existing native CLI and X11 implementations remain
unchanged. No production deployment has occurred.

## CC1-11D.1 — Incoming representation streaming

The incoming transfer primitive creates a CLOEXEC pipe
and enables nonblocking operation only on its receiving end.

The source writer retains ordinary blocking pipe semantics.
This allows the descriptor to be supplied directly to a
Wayland data-offer receive request.

Each step reads at most 64 KiB into a caller-owned scratch
buffer and stages received bytes in a private anonymous inode
inside the native store filesystem.

The transfer length is established by EOF. WouldBlock
does not terminate acquisition. A failed transfer cannot
subsequently be presented as complete.

Incomplete acquisition never mutates the native selection.
Dropping the transfer releases its anonymous staging inode
and receiving descriptor.

Completed representations are returned as files positioned
at their beginning. Existing native conditional bundle
publication supplies the atomic commitment and history policy.

Acceptance covers real pipes, blocking-mode separation,
backpressure, exact binary content, empty representations,
16 MiB streaming, anonymous private staging, independent
sources, atomic multi-representation publication, and rejection
of stale acquisition after a newer native publication.

The transfer primitive does not infer source intention from EOF.
A producer terminating early may be indistinguishable from a
producer intentionally completing a shorter representation.

The staging file uses ordinary filesystem writes. Pipe
nonblocking behavior does not imply nonblocking filesystem
I/O or immunity to storage latency.

The production adapter must still implement offer-generation
validation, transfer cancellation, inactivity expiry, resource
admission, MIME negotiation and graphical history policy.

No existing outgoing provider or native store implementation
has changed.

## CC1-11D.2A — Actual graphical acquisition

The optional --acquire operation receives ordinary
clipboard offers through the negotiated data-control
protocol without changing graphical selection ownership.

Valid MIME representations are acquired sequentially
into private anonymous staging files. Non-MIME targets
and known privacy metadata are not stored as ordinary
representations.

Completed representations are committed together
through native conditional atomic bundle publication.

Observed graphical generation replacement cancels
incomplete earlier acquisition. Native selection
replacement invalidates the capture expectation.

All acquired publications are temporarily excluded
from history pending graphical privacy qualification.

Graphical clear cancels acquisition without clearing
the native selection. This is the acquire-only policy,
not the final unified synchronization contract.

Existing graphical offers are acquired on startup.
Repeated identical graphical copies remain distinct
native publications.

The scheduler integrates Wayland socket readiness,
native selection notifications and incoming pipe
readiness. No periodic idle polling or transfer
worker thread is required.

The 30-second inactivity deadline is provisional.

Actual KWin qualification covers startup acquisition,
UTF-8 multi-MIME offers, empty and binary data,
16 MiB streaming, identical copies, independent
primary selection, history exclusion and idle behavior.

The native conditional commitment prevents overwriting
a changed native publication. Wayland generation
validation covers observed protocol events; it is not
a globally atomic transaction with compositor state.

Source interruption, actual stalled acquisitions,
resource admission, socket backpressure, privacy
reconciliation and EXT compositor qualification
remain outstanding.

This is not yet a unified synchronization service.

### Actual acquisition measurements

- Acquisition elapsed: 0 bytes, 0.006529s
- Acquisition elapsed: 65536 bytes, 0.087897s
- Acquisition elapsed: 16777216 bytes, 0.049257s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2764 kB
- Pss:                1128 kB
- Private_Dirty:      1120 kB

## CC1-11D.2B — Acquisition interruption and recovery

Actual KWin qualification uses independently executing
Wayland clipboard sources suspended after establishing
graphical ownership.

Anonymous staging descriptors establish that acquisition
has begun before testing interruption behavior.

A stalled graphical source preserves the native selection
without observed idle CPU ticks or context switches.

Native replacement cancels stale acquisition. Resuming
the stale producer cannot overwrite the newer native
publication.

Graphical replacement supersedes stalled acquisition.
Superseded staging resources are released.

The initial fixture failed while using an additional
graphical paste client to establish replacement readiness.

R1 separates replacement acquisition from independent
graphical paste verification. No Rust changes were made.

The actual inactivity deadline is exercised without
altering the production timeout constant. Expiry preserves
native content and releases incomplete staging resources.

Subsequent healthy graphical acquisition remains possible.

All acquired content remains excluded from history at
this qualification stage.

These tests cover controlled source suspension, not every
possible compositor or producer failure.

Measured acceptance:

- PASS: Actual inactivity expiry after 30.010s

## CC1-11E.2A — Submitted source lifecycle

Both EXT and WLR source cancellation events now feed
one shared source lifecycle tracker.

Tracking uses the actual protocol ObjectId rather than
native payload identity or representation hashes.

Submitting a replacement supersedes the tracked source.
Delayed cancellation of an earlier source cannot
invalidate the replacement.

Explicit native clear releases submitted-source tracking.
Delayed or duplicate cancellation is harmless.

The tracker intentionally describes submitted source
state, not authenticated compositor ownership.

A subsequent synchronization stage must establish an
appropriate protocol reconciliation boundary before
classifying graphical selection notifications.

Actual KWin qualification distinguishes cancellation of
superseded sources from cancellation of the current
submitted source following external replacement.

Existing outgoing transfer lifetimes remain independent
of source tracking. Native storage, incoming streaming
and outgoing streaming are unchanged.

No proprietary MIME identity marker is introduced.
No additional thread or dependency is required.

This checkpoint does not yet enable unified synchronization.

## CC1-11E.2B.1 — Shared transfer scheduler

The independently qualified provide and acquire operations
now use one descriptor-driven event loop.

The scheduler integrates the Wayland connection, native
selection subscription, optional incoming representation
and active outgoing transfers.

The earliest active transfer deadline determines the
kernel wait. Idle operation has no periodic timeout.

Outgoing readiness is consumed before protocol dispatch
can change the corresponding transfer indices.

Incoming data processing yields to pending graphical
and native state notifications.

Existing capture cancellation, conditional publication,
source lifecycle tracking and retained outgoing
representation semantics remain unchanged.

The read-only observer retains its existing simple
Wayland blocking dispatch operation.

Both transfer directions remain independently selectable.
Simultaneous provision and acquisition are explicitly
rejected until ownership reconciliation is implemented.

Actual KWin provider, acquisition, interruption and
observer regression acceptance is retained.

No native storage change, additional dependency,
worker thread or production installation is introduced.

Measured regression evidence:

### provider

- PASS: Exact outgoing binary 16777216 bytes, 0.030218s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2696 kB
- Pss:                1012 kB

### acquire

- Acquisition elapsed: 16777216 bytes, 0.050705s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2796 kB
- Pss:                1104 kB

### interruption

- PASS: Actual inactivity expiry after 30.010s

## CC1-11E.2B.2 — Bidirectional synchronization

The explicit --sync operation enables both transfer
directions in the shared descriptor scheduler.

Native publication identities suppress republication
of successfully acquired graphical content.

Submitted graphical source lifecycle is reconciled
using asynchronous Wayland display synchronization
callbacks before classification of changed offers.

Reconciliation epochs distinguish state changes occurring
while a synchronization callback is outstanding.

The implementation does not introduce a proprietary
MIME ownership marker or compare content hashes as
publication identity.

Startup acquires an existing graphical offer. When the
graphical clipboard is empty, an existing native
publication is exposed instead.

Native clear propagates to Wayland. External graphical
clear preserves retained native content.

Actual KWin qualification covers startup, alternating
native and graphical publications, repeated identical
content, exact large binary representations, primary
selection isolation, clearing and idle behavior.

Acquired publications remain excluded from history.
Unsupported private outgoing publication fails closed.

Independent provider, acquisition and observation
operations retain their previous behavior.

Protocol synchronization establishes an ordering
boundary, not authenticated ownership or a globally
atomic transaction between compositor and native store.

Concurrent bidirectional interruption, compositor socket
backpressure, private publication interoperability,
resource admission and EXT runtime acceptance remain
outstanding before production deployment.

No native storage change, additional dependency or
resident worker thread is introduced.

### Measured synchronization evidence

- Outgoing synchronization: 16777216 bytes 0.025753s
- Incoming synchronization: 16777216 bytes 0.066070s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2940 kB
- Pss:                1157 kB
- Private_Dirty:      1148 kB

## CC1-11F.1 — Incoming graphical history eligibility

Unified synchronization establishes history eligibility
for each newly observed graphical offer.

Ordinary live graphical acquisitions use the existing
configured native observation retention mechanism.

Initial graphical acquisition remains excluded from
history because its provenance predates observation.

Known KDE and Jarri privacy indications exclude the
entire graphical publication. These declarations are
not acquired as ordinary payload representations.

Diagnostic acquire-only operation remains excluded
from history.

The policy belongs to an individual capture. Identical
content does not inherit privacy state from previous
unrelated publications.

Native conditional publication preserves the established
history eligibility at the atomic commitment boundary.

Actual synchronization acceptance verifies that ordinary
graphical copies create one retained native observation,
that native copies are not reimported, and that identical
deliberate copies remain separately retained.

Marker-only graphical offers do not replace native data
or create historical observations.

Startup acquisition creates no historical observation.

Privacy marker classification is advisory. It does not
constitute access control or authenticate source identity.

Outgoing private publication remains unsupported until
its graphical indications are implemented and qualified.

Mixed private payload and marker interoperability,
external clipboard-manager persistence reconciliation,
and complete ClipboardBytes/Register delivery acceptance
remain subsequent qualification boundaries.

Existing production components remain unchanged.

## CC1-11F.2A — Private publication interoperability

Private native publications can be exposed through
the optional Wayland provider and synchronization
operations without creating historical observations.

History eligibility is retained with the individual
publication descriptor, independently of subsequent
selection replacement.

Private sources advertise two advisory declarations:

- application/x-kde-passwordManagerHint: secret
- application/x-jarri-catcopy-private: exclude

Ordinary sources advertise neither indication.

Privacy indications are reserved adapter metadata,
not native payload representations. Reserved user
payload declarations are not advertised as ordinary
graphical representations.

Fixed metadata responses use immediate nonblocking
writes. Delivery failure is local to the individual
request. Reliable metadata delivery to backpressured
descriptors has not yet been established.

Ordinary payload delivery retains the existing
bounded outgoing scheduler and positional readers.

Actual KWin qualification covers private outgoing
payloads, both exact privacy indication values,
private synchronization echo suppression, and mixed
external private offers supplied by an independent
provider using an isolated native store.

The acquired private bundle contains exactly the
ordinary payload representation. Privacy indication
representations are excluded.

Subsequent deliberate ordinary copies of identical
bytes remain independently eligible for retention.

The initial mixed-offer acceptance stopped at its
representation inspection assertion. R1 establishes
the actual native CLI inspection schema and retains
strict representation cardinality and MIME checks.

Privacy indications communicate history exclusion.
They do not encrypt data or prohibit other clipboard
clients from accessing or retaining it.

Arbitrary external clipboard-manager persistence
and complete ClipboardBytes/Register delivery remain
outstanding qualification boundaries.

Existing production components remain unchanged.

### Initial measured synchronization evidence

- Outgoing 16 MiB: 20.906 ms
- Incoming 16 MiB: 72.564 ms
- PSS: 1128 KiB
- RSS: 2832 KiB
- Private dirty memory: 1120 KiB
- Threads: 1
- Observed idle CPU ticks: 0
- Observed idle context switches: 0

Individual end-to-end measurements, not statistical
throughput benchmarks.

### Repeated qualification evidence

- Outgoing synchronization: 16777216 bytes 0.031226s
- Incoming synchronization: 16777216 bytes 0.070476s
- Idle CPU ticks: 0
- Idle context switches: 0
- Threads: 1
- RSS: 2852 kB
- Pss:                1149 kB
- Private_Dirty:      1140 kB
- Mixed external representation metadata: [{"byte_count": 31, "default": true, "mime_type": "application/octet-stream", "sha256": "8c39e5ef26150999a022d362e08fe66134fa51b17595d0c49f2094be71d1b0fa"}]
- PASS: Mixed external private offer acquired
- PASS: Privacy metadata excluded from native bundle
- PASS: External private acquisition creates no history
- PASS: Later identical external copy retained normally

## CC1-11F.2B.2 — Actual Wayland historical delivery

Actual KWin synchronization is connected to ClipboardBytes
NativeConsumer and canonical Register historical delivery.

The acceptance runner reuses the established compositor
fixture through its verified AST structure. The historical
scenario is maintained separately without duplicating
compositor initialization or cleanup.

ClipboardBytes native privacy acceptance infrastructure
provides isolated native storage, Register database,
physical content-object storage and historical auditing.

Four ordinary publication identities produce exactly four
historical observations and three unique content objects.

Three excluded publication identities produce no
historical receipts or private-only content objects.

The scenario covers conservative startup acquisition,
ordinary graphical copies, repeated identical content,
native private copies, mixed external private offers,
ordinary republication of previously private content,
and native-to-graphical synchronization.

Exact historical payload retrieval is verified.

Durable receipts match SQLite publication provenance.
Publication sequence is preserved in chronological order.

Successful delivery releases pending native observations
without changing current clipboard content.

SQLite integrity and foreign-key verification pass.

Consumer shutdown releases its owned native watcher.

Qualification uses ClipboardBytes 50e35ec and Register
8633a09. No production implementation is modified.

The Python memory measurement includes test infrastructure
and is not a standalone ClipboardBytes benchmark.

Third-party privacy-marker stripping and arbitrary
clipboard-manager persistence remain outside the
qualified behavior.

### Historical acceptance evidence

- Receipt: 20009cc927c657807073d5eae75f0592 sequence= 1 observation= 1
- Receipt: 525d532b9a7fbf94cb520876ba3198d3 sequence= 2 observation= 2
- Receipt: 9e882673b62d85fee6c1e1915a2559ab sequence= 3 observation= 3
- Receipt: c593859d24c016c133f0c250eac14aad sequence= 4 observation= 4
- Historical observations: 4
- Unique retained content objects: 3
- Python acceptance process with NativeConsumer:
- Threads: 1
- RSS: 49980 kB
- Pss:               26284 kB
- Private_Dirty:     18516 kB
- Native subscription watcher:
- Threads: 1
- RSS: 2276 kB
- Pss:                 775 kB
- Private_Dirty:       768 kB
- Unified Wayland adapter:
- Threads: 1
- RSS: 2732 kB
- Pss:                 674 kB
- Private_Dirty:       312 kB

## CC1-11G.2A — Recoverable nonblocking transport

The pinned Wayland backend explicitly distinguishes
recoverable WouldBlock errors from terminal connection
and protocol failures.

The shared transfer scheduler monitors socket
writability when flushing encounters backpressure.

Successful flushing restores ordinary read-only socket
interest. No periodic retry timer, additional thread
or resident service is introduced.

An advisory readable notification followed by an empty
nonblocking read is recoverable.

Terminal connection errors remain terminal.

A real Unix socket pair exercises the pinned backend's
outgoing request buffering and actual kernel backpressure.
All submitted synchronization requests are recovered
and verified at the wire-byte boundary.

Const-generic request decoding explicitly rejects
trailing bytes and duplicate request identities.

This establishes actual backend flush recovery, not
arbitrary compositor behavior under sustained overload.

Existing KWin observation, provider, acquisition,
interruption, unified synchronization and historical
delivery acceptance remain operational.

No native storage, privacy, ownership or payload
transfer implementation is modified.

Startup registry negotiation and initial protocol
roundtrip behavior retain their existing contract.

Concurrent native publication preparation and
bidirectional interruption are separate reliability
qualification boundaries.

The initial candidate was rejected by strict Clippy
qualification. R1 corrects test wire decoding without
suppressing warnings or modifying runtime semantics.

### Actual transport acceptance

Actual backend reached WouldBlock after 
279 submitted sync requests
PASS: All 279 queued requests 
recovered exactly (3348 bytes)

## CC1-11G.2B.2 — Single-snapshot publication preparation

The native SelectionSnapshot API supports borrowed
construction of independent positional representation
readers.

Existing consuming representation-reader interfaces
remain available.

Bundle representation construction uses offsets and
lengths from the retained validated index rather than
repositioning the underlying file cursor.

Wayland publication preparation acquires one native
selection snapshot. History policy, publication identity
and all representation readers originate from that
same retained inode.

For N representations, selection snapshot acquisitions
decrease structurally from N+2 to one.

Concurrent pathname replacement and clearing cannot
invalidate construction from an already retained
snapshot.

Deterministic tests exercise private snapshot retention,
replacement, clearing, subsequent publication
construction and independently positioned readers.

Actual KWin qualification includes 32 rapid private
bundle replacements followed by a distinct stable
three-representation publication.

Final native and graphical representation bytes,
privacy indications, publication identity and
historical exclusion are verified.

This eliminates the pathname reopening race during
publication preparation. It does not establish a
globally atomic transaction between the native store
and compositor selection ownership.

Intermediate rapidly superseded clipboard publications
need not individually reach the compositor. The
latest stable publication must converge.

No new dependency, payload format, thread or
intermediate payload copy is introduced.

X11 source integration remains unchanged.
The additive native reader interface is available
for subsequent reuse where appropriate.

Existing production executables remain unchanged.

## CC1-11G.3A — Concurrent transfer isolation

The native publication identity tracked by unified
synchronization is the actual submitted publication
identity, rather than an earlier selection lookup.

Actual KWin qualification exercises an outgoing
16 MiB representation with a backpressured wl-paste
recipient.

Recipient output remains unread while the adapter
serves an independent paste and acquires a replacement
external graphical publication.

The original outgoing transfer retains its original
publication bytes across graphical ownership changes.

Resuming the recipient does not replace the newer
native selection or create a historical observation.

Recipient disconnection releases its transfer
descriptors without terminating the adapter.

A final ordinary native publication converges on the
graphical clipboard.

Historical verification permits only the deliberate
ordinary publications. Private source publications
remain excluded.

Descriptor counts are compared at corresponding stable
single-representation publication states.

After concurrent transfer recovery, the adapter
returns to its single-threaded event-driven idle state.

This is actual compositor qualification of controlled
concurrent transfer scenarios, not an exhaustive
proof of all possible interleavings.

No new dependency, storage format, background worker
or resident service is introduced.

Existing production executables remain unchanged.

### Concurrent acceptance evidence

Baseline adapter descriptors: 7
Stalled recipient stdout: 65536 / 65536 bytes
Adapter descriptors during transfer: 9
Independent 16 MiB paste: 0.019347s
Resumed outgoing transfer: 16777216 bytes 0.015047s
Original retained SHA-256: 341aacac661ccb210720bedaa9ead5d668fe5ea41a73532fc147c71e34040df1
Final adapter descriptors: 7
Final idle CPU ticks: 0
Final idle context switches: 0
Final threads: 1
Final RSS: 2744 kB
