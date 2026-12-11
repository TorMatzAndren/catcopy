# Native command batches

## Independent storage domain

Named command batches are explicit user-controlled
engineering reports.

They occupy a private namespace beneath the validated
native storage directory:

    .batches/batch-NAME

The namespace is owned by the current effective user
with permissions 0700. Batch files use mode 0600.

Batch traffic is independent of ordinary clipboard
selections, clipboard history and artifact publications.

Preparing, appending, inspecting or clearing a batch
must not implicitly publish user clipboard content.

A subsequent explicit batch export may publish content
to the clipboard or an artifact destination.

## Storage semantics

Batch appends preserve exact input bytes.

Mutations are serialized through the retained batch
directory, independently of clipboard mutation locks.

A replacement snapshot is prepared in an anonymous
inode and atomically published.

Failed preparation leaves the preceding batch unchanged.

Readers retain complete snapshots across replacement
and clearing.

Successful append ordering is determined by mutation
lock acquisition, not command start time.

The initial batch engine holds the mutation lock while
reading a prepared report. Command execution must finish
before entering that mutation scope.

## Implementation boundary

The initial implementation copies preceding batch bytes
when constructing an appended snapshot.

This prioritizes atomic visibility and straightforward
failure recovery but has linear append cost relative to
the accumulated batch size.

Repeated appends can therefore have quadratic aggregate
copying cost. Large-batch performance must be measured
before accepting this approach as the final storage
strategy.

No arbitrary report size limit is introduced.

Anonymous preparation requires a filesystem supporting
O_TMPFILE and the existing descriptor publication method.

A single bounded staging entry can remain after abrupt
termination during the final publication window.
The next mutation reclaims it.

File synchronization and atomic replacement do not
establish complete power-loss durability.

The empty private namespace may remain after clearing
all batches. It does not contain retained report data.

Same-user applications remain within the existing
native storage trust boundary.

## Remaining compatibility

Legacy command batches require exact report framing,
combined stdout/stderr capture, exit status retention,
terminal-output normalization and raw-output mode.

Legacy CLI operations and path compatibility require
separate integration qualification.

No existing production batch files are migrated or
modified by this implementation.
