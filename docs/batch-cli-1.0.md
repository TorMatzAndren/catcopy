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

## Raw command outcome completion

CC1-06B.3B.2A supersedes the earlier launch-failure
and two-preparation-file limitations.

The shared command supervisor distinguishes completed
command outcomes from recognized launch failures.

Missing executable and permission-denied launch
failures retain conventional status 127 and 126.

Ordinary clipboard command capture still reports
launch errors on stderr without replacing clipboard
content.

Batch capture instead retains a complete framed
diagnostic record and propagates the corresponding
status after successful append.

Other infrastructure errors remain distinct from
command outcomes.

Batch execution now uses one anonymous captured-output
file. Only command framing metadata is buffered.

The report header, retained output descriptor and
trailing newline form a chained streaming reader
passed directly to the incremental batch engine.

Previously committed report bytes are not recopied.

Command execution still finishes before acquiring
the batch mutation lock.

Native diagnostic wording need not reproduce the
legacy Python exception presentation byte-for-byte.

Exact argument presentation, terminal normalization
and dedicated interactive batch PTY qualification
remain outstanding.

## Native terminal normalization

    catcopy-native --batch NAME -- COMMAND [ARG ...]
    catcopy-native --batch NAME --raw -- COMMAND [ARG ...]

Normal batch capture applies native streaming terminal
normalization before report publication.

Raw batch capture preserves exact combined output bytes.

The normalizer removes ANSI control sequences and
control strings, handles carriage-return progress
updates, removes supported leading Braille spinner
characters and removes selected legacy control bytes.

Working memory remains bounded independently of
report size or line length.

Long progress lines are handled through seek and
truncation of private anonymous output storage.

Normalization does not hold a batch mutation lock.

Normal capture temporarily uses both original and
normalized anonymous output files. Raw capture retains
its single preparation file.

No previously committed report bytes are recopied.

This is a report normalizer, not a terminal emulator
or exhaustive reproduction of legacy regex behavior.

Deliberate differences include keeping the latest
carriage-return progress update before CRLF and
discarding unterminated terminal control strings.

Malformed terminal sequences, uncommon escape forms
and unusual combinations of control bytes are not
claimed to have exhaustive legacy equivalence.

Raw mode remains available for exact byte preservation.

Dedicated interactive batch PTY qualification and
exact legacy argument framing remain outstanding.

## Native argument presentation

Command headers use native shell-compatible quoting
with deterministic C-locale presentation.

Ordinary arguments remain readable without redundant
surrounding quotes.

Empty arguments, shell metacharacters, whitespace,
control characters and non-UTF-8 bytes receive explicit
representations.

Argument presentation does not affect command execution.
Original OS argument values are passed directly
to the command without shell evaluation.

Development qualification compares native presentation
against Bash printf %q under LC_ALL=C.

The printable escape table was established using
the reference implementation rather than assumptions
about individual shell metacharacters.

Differential qualification includes every non-NUL
byte in standalone, leading, embedded and trailing
argument contexts.

Bash is a development test oracle only.
There is no Bash runtime dependency.

These tests do not establish exhaustive equivalence
for arbitrary argument sequences or every locale.

Dedicated interactive batch PTY qualification and
legacy destination/export integration remain pending.

## Interactive batch command qualification

CC1-06B.3B.4A-R1 qualifies actual controlling-terminal
operation using a real pseudo-terminal.

Commands receive interactive input and own terminal
foreground process-group authority during execution.

Combined stdout and stderr remain captured as report
content. Direct controlling-terminal communication
remains possible through /dev/tty.

Normal and unsuccessful completion retain reports
and restore foreground ownership.

Keyboard-generated SIGINT directed at the foreground
command group is retained as a command outcome
with status 130.

The test synchronizes after partial output has been
written and uses the operating system's default
SIGINT disposition rather than Python's exception
presentation.

External cancellation directed at CatCopy itself
returns status 143 and preserves the previous report.

User clipboard identity remains unchanged throughout
batch execution and retrieval.

The qualification does not establish full shell job
control or supervision of deliberately escaped
descendants.

No runtime implementation changes were required.

## Explicit batch destinations

    catcopy-native --batch NAME --show
    catcopy-native --batch NAME --show --stdout
    catcopy-native --batch NAME --show --clipboard

Show defaults to stdout and does not change clipboard
state.

Explicit clipboard export publishes the complete
committed report through the native selection engine.

The report remains available after publication.
Every explicit publication receives a distinct
clipboard publication identity.

Missing reports fail without changing clipboard state.

Exact report bytes are retained, including empty and
binary reports. The initial export uses the native
untyped byte representation.

Global batch options may appear in flexible order
before the command execution separator.

An explicit --store overrides CATCOPY_STORE and the
native default discovery policy.

Duplicate selectors, incompatible destinations and
multiple operations are rejected before execution.

Arguments following the command execution separator
are passed unchanged to the command.

Destinations currently apply only to batch show.

Ordinary report append and command capture remain
independent of user clipboard publication.

Legacy automatic publication following command append
and safe path export remain outstanding compatibility
work.

No additional dependencies, storage format changes
or process supervision changes are introduced.

## Explicit command destinations

    catcopy-native --batch NAME -- COMMAND
    catcopy-native --clipboard --batch NAME -- COMMAND
    catcopy-native --stdout --batch NAME -- COMMAND

A destination-free command appends its complete report
without publishing to the user clipboard.

An explicit destination exports the accumulated report
after successful batch append.

Completed unsuccessful commands and recognized launch
failures retain their diagnostic reports, perform the
requested export and then return their command status.

Batch append and export are separate operations.

Export opens a consistent committed snapshot after
append. Concurrent batch contributions may therefore
be included in the exported report.

An export failure does not roll back a successfully
committed report. Infrastructure failure takes
precedence over the command exit status when export
cannot complete.

External cancellation during command capture prevents
report append and destination export.

The existing cancellation boundary does not promise
rollback after report publication.

Both show and command export share one destination
implementation.

Explicit conflicting destinations are rejected before
command execution.

The independent --append transport operation does not
implicitly publish clipboard content.

Legacy automatic destination selection remains a
compatibility-interface concern.

No changes to native storage transactions, shared
process supervision, terminal normalization or
argument presentation are required.

## Committed snapshot path export

    catcopy-native --batch NAME --path

The native path operation materializes an independent
snapshot containing only committed report bytes.

It never exposes the mutable transaction data file
or uncommitted trailing bytes.

The snapshot is privately owned, mode 0600,
and atomically published.

One named export is retained per batch. Repeated path
requests atomically refresh that export.

Previously opened descriptors retain their original
contents after replacement.

Subsequent appends do not implicitly refresh exports.

Modifying exported bytes cannot change committed
report data.

Explicit batch clearing also removes the associated
export.

Missing reports fail without emitting a path.

Path export does not modify user clipboard state.

Materialization holds the batch mutation lock while
copying committed report bytes. This serializes export
publication against append and clear.

The copying cost is proportional to report size,
but occurs only on explicit export.

The existing incremental append transaction and
commit metadata format are unchanged.

Unsafe existing export entries are refused rather
than silently repaired or followed.

A bounded staging entry may survive interruption
during publication. Subsequent export or clear
reclaims that entry.

The returned pathname identifies a snapshot, not
a permanently immutable file or a live report.

Subsequent export, directory movement or clearing
can invalidate or update the returned pathname.

Callers requiring stable content should retain an
opened snapshot descriptor.

The private same-user cooperative trust model
remains unchanged.

Legacy callers expecting a live mutable batch path
require adaptation. Snapshot export deliberately
preserves the stronger transaction boundary.
