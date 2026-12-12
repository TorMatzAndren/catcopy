# Native observation retention

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

## Purpose

Retain eligible committed user clipboard publications
until canonical Register ingestion is acknowledged.

This mechanism is temporary delivery state, not an
independent historical database.

## Filesystem evidence

TMW runtime storage uses tmpfs.

Measured 64 MiB retention primitives:

- Hard link: 59.711 microseconds.
- Streaming copy: 30.869740 milliseconds.
- Kernel copy: 28.405563 milliseconds.
- FICLONE: unsupported, errno 95.

Hard-link retention avoids additional payload allocation.

The existing global single-link validation must not
be relaxed indiscriminately.

## Transaction model

All publication and recovery operations share the
existing selection mutation lock.

A completed anonymous payload is linked into the
existing selection staging namespace.

An eligible user clipboard publication receives one
additional prepared observation link.

Atomic selection replacement is the publication
commit boundary.

After replacement, the prepared observation link
is promoted into the pending delivery namespace.

Before subsequent publication, clearing, consuming
retrieval or pending-observation access, interrupted
transactions must be recovered under the lock.

When the prepared inode is also the current
selection inode, publication committed.

Otherwise the preparation is discarded.

Recovery promotes committed evidence before another
selection mutation can destroy this distinction.

The independent filesystem model exercises actual
SIGKILL at each transaction boundary.

## Acknowledgement

Register ingestion uses native publication identity
for idempotent retries.

After successful ingestion, acknowledgement removes
the pending retention link.

The current selection remains independently usable.

A repeated acknowledgement is harmless.

## Scope

Only eligible user clipboard publications enter
this retention domain.

Explicitly excluded publications, internal
application selections and independent artifacts
must not enter pending clipboard history.

Existing payload representation formats are retained.

The model does not yet implement production link
validation, ordering metadata, retention budgets,
history configuration or consumer notification.

The model is not a production storage backend.

Process interruption recovery on a live filesystem
does not establish power-loss durability.

Runtime tmpfs retention survives process failure,
but not destruction of the runtime filesystem or
machine reboot.

## CC1-09B.2C.1: Native recovery foundation

Native Rust recovery shares the existing
selection mutation lock.

Recovery independently validates preparation type,
ownership, permissions and link count.

Every additional preparation link must correspond
to the exact staging or current clipboard inode.

An unexplained link, excessive links, symbolic
link or insecure permission causes rejection.

Committed preparations are decoded using existing
native snapshot format validation and promoted
under their publication identity.

Uncommitted preparations are discarded.

Existing pending evidence is never overwritten by
cooperating recovery operations.

Ordinary payload link validation remains unchanged.

The recovery interface is not yet invoked by
ordinary selection publication, clearing or reading.

No retention is enabled by this checkpoint.

A retained current selection still requires the
next checkpoint's scoped reader validation before
it can participate in normal clipboard operation.

The recovery interface is qualified independently
using synthetic namespace states. Process termination
ordering remains covered by the filesystem model.

## CC1-09B.2C.2: Scoped retained clipboard readers

Unified clipboard snapshot acquisition validates
the current inode under the selection mutation lock.

A second link is accepted only when accounted for
by the exact pending publication identity or the
prepared observation namespace.

Unexpected additional links remain forbidden.

The validated descriptor survives subsequent
acknowledgement and selection replacement.

Streaming occurs outside the selection lock.

Conditional publication and consuming retrieval
use the internal already-locked snapshot interface
to avoid recursive locking.

Other named selections and ordinary artifact
retrieval retain their existing link validation.

The legacy single-representation open_selection
and open_bundle interfaces have not yet been
converted to retained clipboard access.

Publication-time retention remains disabled.

Recovery must be integrated into all mutation
boundaries before enabling retention.

## CC1-09B.2C.3: Mutation recovery and reader compatibility

All existing selection mutation boundaries recover
interrupted observation preparation while holding
the selection mutation lock.

This includes unconditional and conditional
publication, clearing and consuming retrieval.

Recovery also precedes mutations of independent
named selections because the staging namespace
is shared.

Committed evidence is promoted before a subsequent
mutation can remove its current-selection identity.

Uncommitted preparation is discarded.

Invalid preparation blocks destructive mutation
rather than silently destroying uncertain evidence.

This corruption policy is distinct from ordinary
retention resource exhaustion.

Existing open_selection and open_bundle readers
now use scoped snapshot validation for clipboard
access while preserving their format-specific
return types.

Other named selections retain ordinary validation.

Payload streaming remains outside the lock.

Automatic observation retention is not yet enabled.

The next implementation must establish explicit
retention configuration, publication eligibility,
resource budgets and the pending-delivery interface.

## CC1-09B.2D.1: Configurable publication retention

Native selection publication now supports optional
per-store observation retention.

The private store configuration entry is:

    .observation-policy

Its versioned content format is:

    CCOR1 MAXIMUM_BYTES MAXIMUM_PUBLICATIONS

The entry must be a regular, user-owned, single-link
file with permissions 0600.

No default policy file is installed.

Only the canonical clipboard selection is eligible.
Independent named selections and ordinary artifact
publications remain outside this retention domain.

Pending budgets account for complete stored payload
lengths, including native representation metadata.

Budget inspection and preparation share the existing
selection mutation lock.

A completed publication is retained using one additional
hard link rather than copying its payload bytes.

Missing configuration disables new retention.

Existing pending evidence survives policy removal.

Budget exhaustion or a policy preparation error produces
a diagnostic while allowing clipboard publication.

Existing pending observations are never automatically
evicted to accommodate a new publication.

Selection replacement remains the commit boundary.

A post-commit promotion failure leaves recoverable
preparation rather than reporting the copy as uncommitted.

Corrupt preparation remains subject to the existing
fail-closed recovery policy.

Current limitations:

- Pending occupancy is scanned at publication time.
- Diagnostics are best-effort stderr reporting.
- Per-publication sensitive-content exclusion is not
  yet exposed through the public copy interfaces.
- Ordered delivery metadata is not yet implemented.
- Consumer retrieval and acknowledgement remain pending.
- Actual Rust process interruption qualification
  remains to be completed.
- Runtime retention does not survive reboot.

Production policy must not be enabled until exclusion,
delivery and acknowledgement are qualified.

The numerical test budgets are synthetic fixtures,
not production defaults or clipboard size limits.

## CC1-09B.2D.2: Pending delivery interface

StoreDirectory exposes three independent operations:

    pending_observations()
    open_pending_observation(id)
    acknowledge_observation(id)

Pending access first recovers interrupted publication
transactions under the existing selection mutation lock.

Each pending inode is validated for regular file type,
ownership, private permissions and authorized link count.

A second link must correspond to the current
clipboard inode.

The stored publication identity must match its
pending namespace identity.

Retrieved descriptors remain valid after selection
replacement, clearing and acknowledgement.

Payload streaming occurs outside the mutation lock.

Acknowledgement removes only the pending evidence link.

Repeated acknowledgement is harmless.

Corrupt or substituted pending evidence is rejected
rather than silently removed.

The caller is responsible for confirming successful
Register ingestion before acknowledgement.

Multiple consumers may acquire the same publication.
Canonical Register receipts provide ingestion
idempotency; retrieval is not an exclusive claim.

Enumeration currently returns deterministic identity
order, not publication chronology.

Enumeration validates stored structure, not fresh
payload integrity.

A malformed pending entry currently prevents a
successful complete enumeration. Individual valid
identities remain independently addressable.

Chronological metadata, explicit publication exclusion
and CLI delivery interfaces remain outstanding.

Production retention remains disabled.

## CC1-09B.2D.3: Per-publication history eligibility

HistoryPolicy::Configured follows the existing
per-store retention configuration.

HistoryPolicy::Exclude bypasses history preparation
for the individual publication.

Explicit eligibility is supported for:

- Single representation publication.
- Typed representation publication.
- Multi-representation bundle publication.
- Conditional bundle publication.

Existing copy APIs retain configured behaviour.

Exclusion is local to the publication and does not
modify shared store policy.

Concurrent ordinary publications remain eligible
for configured retention.

Excluded content remains available in the current
clipboard through the ordinary selection APIs.

Excluded content does not consume pending history
retention budgets.

Exclusion does not erase existing historical
observations or previously retained publications.

Exclusion is not secure memory erasure, encryption
or a prohibition on external clipboard access.

External graphical clipboard managers and unrelated
history loggers are outside this storage guarantee.

CLI privacy options and graphical round-trip privacy
acceptance remain outstanding.

Production retention remains disabled.

## CC1-09C.1: Native pending delivery CLI

The native executable exposes:

    catcopy-native --pending
    catcopy-native --pending-inspect ID
    catcopy-native --pending-paste ID
    catcopy-native --pending-paste ID --mime TYPE
    catcopy-native --acknowledge ID

All operations support the existing store selection
configuration.

Pending delivery operations are independent of named
clipboard selections.

Enumeration emits one publication identity per line.

Pending inspection shares the existing native metadata
JSON serializer.

Pending paste emits exact representation bytes.

Acknowledgement is idempotent and produces no payload
output.

Pending retrieval does not consume evidence.

The consumer must verify content integrity and establish
successful Register ingestion before acknowledgement.

Metadata inspection describes stored integrity rather
than freshly verified bytes.

Enumeration remains identity ordered rather than
chronologically ordered.

Compatibility CLI privacy propagation, chronological
metadata and event-driven pending delivery are not
implemented by this checkpoint.

Production retention remains disabled.

## CC1-09C.2: End-to-end Register delivery qualification

The actual native executable, existing ClipboardBytes
classification implementation and actual Register
ingestion interface are exercised together.

The fixture uses isolated selection and Register
storage with synthetic evidence.

The consumer obtains retained metadata and exact
identity-bound representation bytes.

Byte count and SHA-256 are independently checked
before classification and ingestion.

Register ingestion includes native publication
identity.

Acknowledgement follows a matching successful
Register receipt.

The acceptance fixture exercises rapid publication,
independent clearing, identical intentional copies,
and repeated ingestion after a simulated lost
acknowledgement.

The fixture currently supports exact UTF-8 text
delivery. It refuses silently transformed content.

It does not replace the production ClipboardBytes
application or its existing Register adapter.

Chronological metadata, complete representation
classification, event-driven consumer operation,
CLI privacy propagation and production migration
remain outstanding.

The interrupted delivery fixture simulates a
missing acknowledgement; it does not yet terminate
the consumer process at that boundary.

Production history remains untouched.

## CC1-09C.3: Actual consumer interruption qualification

The integrated delivery fixture now launches a
separate consumer process for the interruption case.

The child retrieves and verifies the retained native
publication, classifies it, commits its observation
through the actual Register CLI and validates the
returned receipt.

The child is then terminated by SIGKILL before
acknowledging CatCopy retention.

A later consumer retries the same native publication
identity, obtains the original canonical Register
receipt and acknowledges the retained evidence.

The complete integration fixture verifies 36 canonical
observations, 36 publication receipts and 35 unique
content objects.

SQLite integrity and foreign-key consistency are
independently checked.

This qualifies actual consumer process termination
after ingestion, rather than only simulated omission
of acknowledgement.

Native publisher interruption at each Rust transaction
boundary remains separately outstanding.

Production ClipboardBytes and Register are unchanged.

## CC1-09D.2: Original publication chronology

Retained publications receive a store-local sequence
and original UTC timestamp under the existing selection
mutation lock.

The sequence high-water mark is atomically replaced
using a complete private metadata record.

Sequence reservation precedes clipboard commit.
Interrupted or failed reservations may leave gaps.

Sequence continuity is maintained across an empty
pending queue and independent publisher processes.

Chronology is prepared before clipboard replacement.
Committed recovery promotes chronology before promoting
the retained payload reference.

Recovery can resume between these promotion operations.

Pending enumeration sorts sequenced observations by
their original publication sequence.

Legacy retained fixtures without chronology metadata
remain readable and precede sequenced observations in
deterministic identity order.

Pending inspection adds these optional JSON fields:

    publication_sequence
    published_unix_seconds
    published_nanoseconds

Current selection inspection remains unchanged.

Acknowledgement removes pending payload evidence and
its associated chronology metadata.

No CCPY or CCPB payload format changes are introduced.

### Serialization correction

Initial acceptance detected incorrectly escaped newline
characters in sequence and chronology record generation.

The correction preserves strict numeric parsing.
The integration fixture explicitly verifies the actual
record bytes as well as decoded chronology.

### Limitations

The timestamp is sampled during preparation immediately
preceding clipboard replacement, rather than at an
atomic filesystem clock boundary.

Sequence order is authoritative when the system
clock changes.

Acknowledgement interrupted after payload unlink may
leave an orphan chronology record. Repeating the
acknowledgement reclaims that record.

Runtime metadata does not provide power-loss durability.

Recovery tests reconstruct interrupted namespace states.
Actual Rust publisher SIGKILL testing remains outstanding.

Register timestamp forwarding remains outstanding.

Register observation IDs still represent ingestion order.
Delayed retry after later successful ingestion requires
explicit chronological presentation handling.

Production retention remains disabled.

## Client-owned notification subscriptions

The explicit --watch-owned operation requires a pipe
as standard output.

It waits on both the existing native selection event
descriptor and the output pipe's terminal conditions.

Normal output readiness is not requested.

Client pipe closure terminates the watcher without
requiring clipboard activity or periodic polling.

Ordinary --watch behaviour remains unchanged.

The lifetime boundary is the output pipe's readership,
not a particular numeric parent process identifier.

If another process inherits the client read descriptor,
the watcher remains connected until that descriptor
is also closed.

Native acceptance verifies notification parity,
idle disconnection and repeated watcher lifetimes.

ClipboardBytes uses the owned subscription mode.

## Explicit native publication privacy

Native copy operations accept --private for stdin,
typed content and representation bundles.

The option maps to HistoryPolicy::Exclude for the
individual publication.

Private publications remain accessible through ordinary
clipboard retrieval.

Private publications do not create pending observation
references or historical chronology records.

Existing history and concurrent ordinary publications
remain unaffected.

The configured retention policy is not modified.

Invalid privacy combinations fail explicitly.

Private command capture remains rejected until its
publication path is qualified.

This option excludes native history retention. It does
not provide encryption, secure erasure or protection
against independent clipboard-reading applications.

Compatibility capture, batch exports, SSH transport
and graphical interoperability require additional
privacy propagation qualification.

Production activation remains outstanding.

## Local compatibility and command privacy

The --private modifier applies to local compatibility
stdin capture, framed text files, file references
and command capture.

Native command capture also supports --private,
including explicit MIME declarations.

The existing HistoryPolicy::Exclude mechanism is
propagated through each publication path.

Native failed command capture preserves the previous
selection.

Compatibility failed command capture retains its
existing partial-output publication semantics.
Any resulting private publication is excluded
from historical retention.

Explicit local destination aliases preserve privacy.

Private stdout, remote destinations and batch
operations remain rejected at this checkpoint.

Unsupported private command combinations must fail
before the source command executes.

The earlier restriction on native private command
capture is superseded by this qualification.

No global retention policy change occurs.

Privacy remains history exclusion, not encryption
or secure erasure.

Graphical round-trip privacy remains outstanding.

## Batch clipboard export privacy

The --private modifier applies to batch show and batch
command operations that publish to the local clipboard.

Compatibility operations retain their established
default clipboard destination.

Native batch operations require an explicit clipboard
destination when privacy is requested.

Private batch exports propagate HistoryPolicy::Exclude
through the existing native publication path.

The explicitly retained batch itself is unchanged.

Privacy does not suppress batch accumulation, delete
existing batch data or securely erase report content.

Command exit status and partial report semantics remain
unchanged.

Privacy combined with append, clear, path, stdout or
remote destinations is rejected at this checkpoint.

Invalid combinations are rejected before the batch
store is opened or source commands execute.

Local destination aliases preserve privacy.

Ordinary batch exports retain their existing historical
observation semantics.

The earlier restriction on all private batch operations
is superseded by this qualification.

Remote and graphical round-trip privacy remain
outstanding.

## Authenticated remote publication privacy

Private SSH transfers use the distinct receiver operation:

    catcopy-native --receive-private-clipboard SIZE

The explicit native sender operation is:

    catcopy-native --send-private-clipboard HOST

Compatibility stdin, commands, framed files and batch
exports forward publication-scoped history exclusion.

The receiver validates the complete declared byte count
before publishing the payload with HistoryPolicy::Exclude.

Unsupported private receiver operations fail without
falling back to ordinary historical publication.

Ordinary SSH transfers retain their existing operation
and configured history policy.

Sender clipboard state and existing historical
observations remain unchanged.

Explicit batch storage remains independent of privacy.

Acceptance exercises the actual native sender and
receiver through a substituted SSH executable.

Actual authenticated inter-host privacy acceptance
remains outstanding.

Graphical round-trip privacy remains outstanding.
Privacy does not suppress independent clipboard readers.

The initial source transformation stopped before writing
files because rustfmt had changed the batch validation
layout. Recovery scopes matching to the actual privacy
validation expression without relying on whitespace.

## Inode-bound publication privacy

Explicit history exclusion is retained on the published
selection inode as:

    user.jarri.catcopy.history = exclude

The attribute is established before namespace staging,
retention preparation and atomic selection replacement.

Private publication fails before visibility if the
attribute cannot be established.

Existing CCPY and CCPB encodings remain unchanged.

Ordinary publications and legacy inodes without the
attribute retain configured history semantics.

SelectionSnapshot::history_policy exposes policy through
the retained payload descriptor.

PayloadReader and BundleReader provide corresponding
descriptor-relative policy access.

Malformed attributes and filesystem read failures are
returned as errors rather than silently interpreted as
history eligibility.

Existing snapshots retain their privacy after replacement,
clear and consuming retrieval.

Conditional publication refusal leaves the prior
selection unchanged.

No separate privacy database or metadata namespace is
introduced.

The implementation uses the existing rustix dependency.

Compiled CLI acceptance covers the canonical runtime
tmpfs, fallback tmpfs and secure ext4 storage.

### Filesystem qualification correction

The initial ext4 acceptance used a temporary directory
under the group-writable project directory ancestry.

Both the frozen native executable and privacy candidate
correctly rejected that location with:

    Replaceable ancestor directory

This was an acceptance fixture error, not a regression
in publication privacy or extended attribute support.

The corrected acceptance uses a private fixture directly
under the qualified ext4 home directory.

No directory security rules or existing permissions
were changed.

### Limitations

Explicit private publication requires user extended
attribute support.

The attribute is not authenticated against hostile
same-UID processes. It is immutable by API contract.

External copying of payload files may discard attributes.
Older CatCopy implementations do not understand this
privacy metadata.

Graphical propagation and canonical end-to-end privacy
qualification remain outstanding.

Production activation remains outstanding.

## X11 publication privacy indications

The optional X11 adapter reads publication history
eligibility from the retained native snapshot.

Private native publications advertise:

    _JARRI_CATCOPY_PRIVATE
    application/x-kde-passwordManagerHint

The corresponding values are exclude and secret.

Ordinary publications do not advertise these targets.

Incoming advertised privacy indications conservatively
select HistoryPolicy::Exclude.

Privacy indications are protocol metadata rather
than ordinary native payload representations.

Conditional graphical acquisition forwards the
resulting history policy to native publication.

The policy remains publication-scoped. Identical
content deliberately copied again without a privacy
indication is not automatically excluded.

These hints are advisory and unauthenticated.
Independent clipboard applications may ignore them.

Acceptance uses an isolated Xvfb server and actual
compiled CatCopy native and X11 executables.

Privacy across lost indications, ambiguous startup
reconciliation and clipboard-manager handoffs
requires further qualification.

Production activation remains outstanding.

## Conservative graphical reconciliation

An existing graphical owner encountered during unified
adapter startup lacks an observed publication event.

Startup reconciliation therefore uses history exclusion.

The graphical bytes remain accessible through native
selection retrieval, without creating an ambiguous
historical observation.

A subsequent ordinary graphical publication resumes
configured history semantics.

When TARGETS discovery fails and acquisition falls back
to UTF8_STRING, the absence of privacy indications
cannot be established. Such acquisition is excluded.

Verified clipboard-manager persistence continues to
preserve the existing native publication identity.

Unverified acquisition from the CLIPBOARD_MANAGER
owner uses history exclusion, even if privacy hints
have been discarded.

This manager policy is applied after considering
the existing verified persistence path.

The policy does not use a global content blacklist.

Actual adapter restart acceptance covers an existing
unmarked graphical owner, deliberately repeated
ordinary content and private content whose graphical
indication has been lost.

Actual clipboard-manager privacy and TARGETS fallback
qualification remain outstanding.

Conservative reconciliation may omit a legitimate
historical observation when provenance is unavailable.
This is intentional.

Independent applications that republish sensitive
content as an apparently new ordinary copy without
privacy indications remain outside this guarantee.

Production activation remains outstanding.

## Actual XFCE privacy qualification

The existing XFCE persistence fixture was extended
with isolated native observation retention.

Ordinary Qt publication creates one historical
observation. Verified XFCE persistence preserves
the existing native publication identity.

Restart with an existing XFCE clipboard owner
reconciles content without historical duplication.

Private Qt publication advertises the CatCopy
privacy indication and creates no historical
observation.

Graceful termination preserves the private native
selection and creates no historical evidence.

All clipboard and history operations use temporary
storage, isolated Xvfb and a private D-Bus session.

The retention policy is explicitly checked at the
byte level before the acceptance environment starts.

Actual private XFCE persistence and restart qualified.


Third-party managers may decline persistence or
discard privacy indications. The test distinguishes
these outcomes from successful persistence.

Controlled unmarked manager takeover and failed
TARGETS fallback remain separate acceptance boundaries.

Production activation remains outstanding.

## Controlled graphical reconciliation qualification

An independent Xlib fixture deliberately acquires both
CLIPBOARD_MANAGER and CLIPBOARD ownership without
advertising the original private publication's hints.

The unified adapter acquires the exact payload while
excluding the ambiguous manager publication from
history.

A second controlled source refuses TARGETS discovery
and provides UTF8_STRING directly.

The fallback remains usable without historical
retention.

An ordinary subsequent source deliberately publishes
the same content without privacy indications.

That new publication follows configured history
semantics.

The qualification exercises actual X11 ownership,
SelectionNotify replies, native conditional publication
and inode-bound policy.

No Rust implementation changes were required.

Independent applications that disguise a private
republication as an unrelated ordinary copy remain
outside the advisory privacy guarantee.

Canonical end-to-end Register acceptance remains
outstanding.

Production activation remains outstanding.

## End-to-end historical privacy qualification

Actual native CatCopy, the optional X11 adapter,
ClipboardBytes NativeConsumer and the canonical
Jarri Register implementation are qualified together
using isolated storage and an isolated X server.

Private publications are exercised during startup,
live operation, mixed publication bursts, watcher
interruption and subsequent recovery.

Graphical qualification includes outgoing private
native content, incoming KDE privacy indications,
unmarked manager acquisition and TARGETS fallback.

Ordinary deliberate republication of identical
content remains eligible for historical retention.

Acceptance independently verifies publication
receipts, observations, publication provenance,
content-object identities and physical stored bytes.

Every expected ordinary observation is acknowledged
and remains retrievable with exact payload bytes.

No private publication identity may appear in the
historical database.

No content object may exist exclusively because of
an excluded private publication.

If identical content is deliberately published
through an ordinary publication, its historical
content object is legitimate.

SQLite integrity and foreign-key validation pass.

This contract does not prohibit independent explicit
storage, including batch storage, external clipboard
managers or ordinary republication of the same bytes.

It is not a secure-erasure or confidentiality claim.

Production databases and running desktop components
are not used by the acceptance fixture.

## Actual publisher process interruption

The unmodified compiled release executable is
interrupted using parent-owned Linux ptrace.

System-call exit stops and the actual isolated
filesystem namespace identify interruption boundaries.

The acceptance fixture does not inject production
failpoints, modify publisher code or emulate the
Rust transaction implementation.

Nine ordinary and four private interruption
boundaries are exercised on both runtime tmpfs
and secure ext4 storage.

Twenty-six actual publisher SIGKILL interruptions
are qualified.

Uncommitted candidates are discarded. Committed
ordinary selections retain exact payloads and
recoverable observation evidence.

Chronology preparation and promotion recover
without inventing publication timestamps.

Uncommitted sequence reservations may leave gaps.

Committed private selections preserve inode-bound
privacy and create no historical observation or
chronology record.

Existing historical evidence remains unchanged.

Repeated recovery is idempotent. Subsequent
ordinary publication and acknowledgement remain
operational.

The ptrace fixture is qualification-only and
currently targets Linux x86-64.

This establishes process-termination recovery,
not sudden power-loss durability or recovery from
arbitrary filesystem corruption.

The matrix exercises native typed single-payload
publication and the shared selection transaction.

Production activation remains outstanding.
