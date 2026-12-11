# Native command capture

Initial explicit native interface:

    catcopy-native --copy -- COMMAND [ARG ...]

Command arguments are transported directly, without
implicit shell evaluation.

Stdin and stderr are inherited. Stdout is streamed
through the existing anonymous-inode publication engine.

A successful command with nonempty stdout publishes
one complete selection.

A failed command or empty stdout preserves the previous
selection. Failed output is not published.

Command exit status is propagated. Signal termination
uses the conventional 128-plus-signal exit status.

Missing commands return 127. Permission-denied command
launch returns 126.

Named selections and explicit MIME declarations are
supported.

No full-payload buffering, graphical environment,
Python runtime or mandatory service is required.

## Qualification boundary

This initial implementation is non-interactive.

Interactive terminal process-group ownership, terminal
foreground restoration, parent signal forwarding and
descendant process cleanup require separate qualification.

A child or descendant retaining the stdout pipe may
delay EOF. The caller remains responsible for finite
execution deadlines.

A transfer failure terminates and reaps the direct child;
this is not yet a complete process-tree termination
guarantee.

Successful command side effects cannot be rolled back
if subsequent clipboard publication fails.

The legacy command runner and production CLI remain
installed and unchanged.

Implicit legacy command capture syntax and automatic
graphical interoperability remain separate milestones.
