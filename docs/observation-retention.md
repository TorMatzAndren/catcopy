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
