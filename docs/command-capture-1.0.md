# Native command capture

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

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

## Native headless process ownership

Headless invocations launch captured commands in an
independent process group without creating a new session.

Ordinary descendants inherit that group.

On capture or storage failure, the native CLI terminates
the owned process group when the direct child is still
unreaped, then terminates and reaps the direct child.

Immediate SIGKILL is used for this failed-capture path.
Graceful external cancellation is a separate lifecycle
operation and remains to be implemented.

The caller's inherited process group is never signaled
by this cleanup path.

Interactive invocations retain their inherited group
until native terminal foreground transfer is implemented.

This milestone does not yet handle external signals
received by CatCopy, descendants escaping the owned
group, or group cleanup after the direct child has
already been reaped.

A terminated descendant may temporarily remain a zombie
until its responsible parent or system reaper collects it.

## Headless external cancellation

Headless command capture installs process-local handlers
for SIGHUP, SIGINT and SIGTERM.

The handler records the first cancellation signal and
wakes a blocking descriptor wait. Cleanup is performed
by ordinary Rust control flow, not by the signal handler.

Stdout readiness and cancellation are observed through
blocking kernel waits. After stdout closes, a pidfd
provides interruptible child-completion observation.

No periodic execution polling or additional supervisor
thread is introduced.

Cancellation terminates the owned process group before
reaping its direct child, provided that child has not
already been reaped.

Cancellation returns 128 plus the recorded signal.

Immediate SIGKILL is the current cancellation policy.
Graceful escalation and interactive terminal handoff
remain separate milestones.

The isolated cancellation module contains the necessary
low-level libc signal boundary. Unsafe code remains
denied elsewhere in the CLI and forbidden in the native
storage and core crates.

## Cancellation limitations

Cancellation does not guarantee rollback of a publication
which has already committed or is committing concurrently.

Blocking filesystem operations are not interrupted by
the stdout readiness mechanism.

Descendants escaping the owned process group are outside
this cancellation guarantee.

SIGKILL directed at CatCopy itself cannot be intercepted.

This implementation requires Linux pidfd support for
headless captured commands.

The standalone CLI installs its signal handlers for
the lifetime of the invocation; this is not a reusable
process-global signal manager for embedded libraries.

## Native interactive terminal ownership

Captured commands receive an independent process group
while retaining the original Unix session.

When CatCopy already belongs to the terminal foreground
group, foreground ownership is transferred to the
captured command group.

Terminal foreground changes temporarily block SIGTTOU
inside the isolated low-level signal module.

The terminal is restored before normal return or
explicit cancellation exit.

CatCopy does not knowingly take foreground ownership
from an unrelated interactive job.

Interactive commands use the same descriptor-driven
cancellation and atomic stdout publication mechanisms
as headless commands.

The actual PTY acceptance covers terminal input,
successful output, command failure, keyboard SIGINT,
external SIGINT, SIGTERM and SIGHUP.

This implementation does not yet establish complete
shell job-control semantics, terminal attribute
restoration, SIGTSTP/fg/bg handling or graceful
termination escalation.

Foreground ownership checking and transfer are separate
kernel operations, not an atomic compare-and-set.

Immediate group termination remains the external
cancellation policy.

## Graceful external cancellation

This section supersedes the earlier immediate external
cancellation policy.

External cancellation now sends SIGTERM to the owned
process group, retains the unreaped direct-child identity,
allows a three-second grace period, then applies SIGKILL
to the remaining group and reaps the direct child.

The direct child's exit during the grace period does not
prevent termination of surviving group members.

The full grace period is intentionally retained rather
than periodically inspecting descendant process state.

This means even a promptly terminating command normally
takes approximately three seconds to complete external
cancellation. Earlier sub-millisecond measurements describe
the previous immediate-termination implementation.

Storage and capture failures retain immediate termination.

The original external cancellation signal determines the
CLI exit status, independently of the signals used during
child-group cleanup.

No additional supervisor thread, persistent process or
dependency package is required.

The three-second grace interval is not a universal upper
bound on kernel termination or process reaping. Processes
stuck in uninterruptible kernel operations may take longer.

Descendants which leave the owned process group remain
outside the group cleanup guarantee.

The standalone command runner does not implement full
shell job control or cancellation after forced termination
of CatCopy itself.
