# Optional X11 interoperability

## CC1-08B.2: Descriptor-driven event infrastructure

The native CatCopy core is independent of X11,
Wayland and graphical session services.

The separately deployable catcopy-x11 adapter uses
the existing cached x11rb 0.13.2 protocol library.

Default workspace builds exclude the adapter.
Native CLI dependencies do not include graphical
protocol libraries.

The initial adapter is observational only.

It subscribes to native user clipboard selection
notifications and XFixes CLIPBOARD ownership events.

Both sources share a single blocking descriptor
readiness loop.

There is no periodic polling, worker thread,
additional history database or independent
clipboard storage implementation.

The archived WS2 observer informed protocol
window construction and XFixes subscription.

Its independent history store, content classifier,
fixed polling interval and payload ceilings are
not restored.

Acceptance uses an isolated Xvfb server and
synthetic native selections.

Existing graphical clipboard contents, ClipboardBytes,
Jarri Register and production CatCopy remain untouched.

Actual bidirectional synchronization, MIME mapping,
incremental X11 transfers and synchronization identity
remain subsequent interoperability requirements.

Native selection notifications are state invalidations,
not a complete historical observation journal.

The adapter does not independently ingest history.

Idle measurements are observations of a finite
test interval, not universal performance guarantees.

## CC1-08B.3A: Direct native publication

    catcopy-x11 --provide

The optional adapter exposes native clipboard
representations to conventional X11 clients.

Native publication identity is retained.

Representations are prepared into anonymous files.
No independent persistent clipboard or history store
is introduced.

Ordinary valid UTF-8 text receives conventional
UTF8_STRING and text/plain aliases.

Binary content failing UTF-8 validation does not
receive text aliases.

Declared MIME representations retain exact bytes.
File references expose text/uri-list.

Multiple native representations can be advertised
and retrieved independently.

Repeated paste does not consume native selections.

TARGETS and TIMESTAMP requests are implemented.
Direct target discovery is covered by acceptance.

Server timestamp acquisition is integrated into the
ordinary event loop rather than consuming events
in a separate nested waiting loop.

Direct transfers have a temporary bounded allocation.
Requests exceeding direct transfer capacity are refused.

Incremental INCR transport is required before
production acceptance of large payloads.

External ownership changes, startup reconciliation,
bidirectional acquisition, synchronization echo
suppression and complete history integration remain
outstanding.

Concurrent native replacement is detected during
representation preparation and ownership acquisition.
Comprehensive race qualification remains outstanding.

This implementation is not production-ready.

Production graphical clipboard contents, ClipboardBytes,
Register history and installed CatCopy remain untouched.
