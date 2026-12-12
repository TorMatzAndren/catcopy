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
