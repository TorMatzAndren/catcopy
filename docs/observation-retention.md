# Native observation retention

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
