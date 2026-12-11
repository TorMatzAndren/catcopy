# Native batch command-line interface

## Initial transport operations

    catcopy-native --batch NAME --append
    catcopy-native --batch NAME --show
    catcopy-native --batch NAME --clear

Append reads stdin into a private anonymous preparation
file before entering the batch mutation transaction.

No stdin wait holds the batch mutation lock.

Successful input preparation is appended atomically
through the qualified incremental BatchStore engine.

Append preserves exact input bytes, including binary
and empty input.

Show streams only the committed report snapshot to
stdout. Missing reports return failure without bytes.

Clear releases the named report independently of all
other reports and clipboard selections.

Batch operations do not implicitly publish clipboard
content or modify clipboard history.

The existing CATCOPY_STORE environment override and
native default store discovery are supported.

Initial syntax requires the batch selector first.
General option-order compatibility remains pending.

## Resource boundaries

Input preparation is streamed through anonymous file
storage, not accumulated in process memory.

The prepared report is transferred once more into the
incremental batch data generation. Previously committed
report bytes are never recopied.

This introduces temporary storage for the new report,
but does not introduce quadratic accumulated-report
copying or arbitrary payload size limits.

No persistent process or additional package is needed.

## Remaining compatibility

This initial interface is not complete legacy batch
parity.

Command execution, combined stdout/stderr capture,
original exit status propagation, legacy report framing,
output normalization, explicit raw mode, path export
and clipboard export remain to be integrated.

The native show operation currently returns exact
committed report bytes on stdout.

Production CatCopy and its existing batch files remain
unchanged.

## Raw native command reports

    catcopy-native --batch NAME --raw -- COMMAND [ARG ...]

Batch commands and ordinary clipboard command capture
share one native command supervision function.

Process-group ownership, cancellation, graceful
termination, pidfd waits and terminal foreground
restoration are not independently reimplemented.

Batch stdout and stderr share one kernel pipe.
Observable write order is preserved within the kernel's
pipe semantics. Application buffering and concurrent
writes can still affect that order.

The command inherits stdin and receives the legacy
TERM=dumb, NO_COLOR=1 and COLUMNS=100000 environment.

Combined output is streamed into private anonymous
storage. A complete report is prepared after command
completion, then appended to the incremental batch.

A completed unsuccessful command is recorded with its
actual exit status. Empty output also produces a record.

External cancellation does not append partial reports.

The command exit status is propagated after successful
report append.

No batch mutation lock is held during command execution.

Raw output preserves exact bytes.

Argument presentation currently uses provisional
shell-style single quoting, not exact Bash printf %q
compatibility.

This initial implementation retains two anonymous
preparation files. A future framing integration can
reduce preparation transfers without changing the
incremental storage transaction.

Command launch failures currently retain the shared
supervisor's direct exit behavior and do not produce
a batch record. This differs from legacy batch behavior
and requires correction before compatibility acceptance.

Automatic clipboard export, terminal normalization,
legacy path export and flexible global option ordering
remain pending.

Actual interactive batch PTY qualification remains
separate from the existing shared-supervisor tests.
