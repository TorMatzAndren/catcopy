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
