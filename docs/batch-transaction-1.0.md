# Incremental native batch transactions

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

Status: Proposed implementation contract.

## Objective

Eliminate repeated copying of committed report bytes
without weakening the accepted batch semantics.

Appending a record should require work proportional to
the new record size, independent of accumulated report
size, excluding filesystem and metadata overhead.

## Invariants

1. Only committed report bytes are visible to readers.
2. Appending must never modify previously committed bytes.
3. Readers retain their original committed length.
4. Readers retain the corresponding data-file identity.
5. Clearing must not invalidate previously opened readers.
6. Failed append must preserve the preceding report.
7. An interrupted writer may leave an uncommitted tail.
8. The next writer must recover that tail before appending.
9. Corrupt metadata must fail closed, not expose raw tails.
10. Batch traffic remains independent of user clipboard,
    clipboard history and artifact publication traffic.

## Proposed representation

Each batch has an append-only data generation and an
atomically replaced commit record.

A commit record identifies the exact data generation
and its committed length.

A stable namespace mutation lock coordinates opening
consistent snapshots, appending and clearing.

Readers acquire a consistent data descriptor and
committed length under the lock, then release the lock.

The retained reader must enforce its committed length
and must not expose later appended bytes.

A clear operation retires the current generation.
Existing reader descriptors retain the previous data.

A subsequent append creates a distinct generation.

## Transaction

Acquire the batch mutation lock.

Read and validate the current commit record.

Open and validate the corresponding data generation.

Reject a data file shorter than the committed length.

Truncate any uncommitted trailing bytes.

Append the prepared report.

Synchronize the data file.

Prepare and synchronize the replacement commit record.

Atomically publish the new commit record.

Release the mutation lock.

Atomic commit-record publication is the visibility
linearization point.

If preparation fails before that point, the previous
commit record remains authoritative.

## Qualification

Retain all existing batch regression contracts.

Additional acceptance must cover:

- Reader opened before append retains its old length.
- Reader opened before clear retains its old generation.
- Clear followed by append creates independent data.
- Failed source leaves previous committed bytes intact.
- Actual process termination during append.
- Recovery of uncommitted trailing bytes.
- Corrupt or inconsistent commit metadata rejected.
- Concurrent append and snapshot consistency.
- Private ownership, modes and descriptor validation.
- No clipboard notification from batch transactions.
- Bounded recovery of abandoned staging objects.
- Equivalent release-mode performance measurements.

## Boundaries

No arbitrary report size limit.

No resident service or periodic recovery scanner.

No full-report buffering.

No new dependency package without demonstrated need.

No graphical environment dependencies.

No automatic modification of production batch files.

Process-interruption consistency is distinct from
power-loss durability. The latter must not be claimed
without separate synchronization and fault qualification.

Legacy --path must not expose a mutable internal data
file containing potentially uncommitted bytes.
Its compatibility semantics require explicit treatment.

## Initial incremental implementation

The private batch namespace contains a data file and
a 32-byte commit record per committed batch.

Commit record layout:

- Bytes 0–7: CCBT0001 format signature.
- Bytes 8–15: filesystem device identity, little endian.
- Bytes 16–23: data inode identity, little endian.
- Bytes 24–31: committed byte length, little endian.

Readers acquire a shared namespace lock while opening
a consistent data descriptor and commit record.

Writers retain an exclusive namespace lock during
the transaction.

The public BatchReader exposes bounded Read semantics
without exposing the underlying mutable file descriptor.

Existing data bytes are not recopied during append.

Failed existing-generation appends attempt immediate
tail truncation. If truncation cannot complete, the
previous commit still defines the visible byte boundary.

Clearing removes the commit record before unlinking
the retired data generation.

An unpublished generation is recovered when its name
is next mutated. No periodic namespace scan is required.

Device and inode matching establishes consistency
within the cooperative same-user transaction model.
It is not cryptographic authentication against arbitrary
same-user filesystem modification.

Actual SIGKILL interruption qualification remains a
separate acceptance step.

The format is not yet a production storage contract.

## Actual process interruption qualification

CC1-06B.2B.3 terminates a real writer with SIGKILL
after the first partial record has been written and
before successful source EOF.

Both initial-generation creation and existing-generation
append are qualified.

The initial generation remains anonymous and disappears
when the interrupted process loses its descriptors.

For an existing generation, the previous commit record
remains unchanged and authoritative.

Previously opened readers exclude the uncommitted tail,
including while the writer holds its mutation lock.

Process termination releases the mutation lock.

A subsequent writer truncates the abandoned tail and
commits only its own prepared report.

Exact report bytes and complete release are verified.

This qualifies interruption during report-data
preparation. It is not exhaustive fault injection at
every commit-publication syscall boundary.

Power-loss durability, arbitrary same-user filesystem
tampering and legacy path export remain outside this
qualification.

Batch storage remains independent of user clipboard,
history and artifact publication traffic.
