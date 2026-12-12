# CatCopy 1.0 release qualification

## Status

The native 1.0.0-alpha.1 implementation has been
qualified on an actual Debian 13 production workstation.

This document summarizes accepted candidate evidence.
It does not establish that the final version-promoted
packages have already been built or published.

## Native distribution

Measured stripped executable sizes from candidate
engineering builds:

| Component | Bytes |
|---|---:|
| Native CLI | 728600 |
| X11 adapter | 780224 |
| Wayland adapter | 908192 |
| Combined | 2417016 |

Measured compressed amd64 Debian candidate packages:

| Package | Bytes |
|---|---:|
| catcopy | 281696 |
| catcopy-x11 | 299632 |
| catcopy-wayland | 312900 |
| Combined | 894228 |

Two independent builds from the same committed source
produced byte-for-byte identical Debian archives.

Package contents, permissions, ownership, entry-point
links and absence of maintainer-script side effects
were verified.

The measured packages belong to the alpha candidate.
Version promotion may change their exact sizes.

## Native storage performance

Candidate measurements on an AMD Ryzen 9 5900X
workstation using a tmpfs runtime store:

| Operation | Payload | Median |
|---|---|---:|
| Copy without retention | 16 MiB | 21.581 ms |
| Copy with retention | 16 MiB | 21.664 ms |
| Paste without retention | 16 MiB | 14.046 ms |
| Paste with retention | 16 MiB | 13.706 ms |

The 16 MiB measurements used seven observations
per configuration.

These are host-specific measurements, not guaranteed
throughput on other systems.

Retention uses shared physical payload storage
rather than duplicating the selected payload.

## Production interoperability

Actual installed-package acceptance established:

- Native publication to the graphical X11 clipboard.
- External graphical publication to native storage.
- File references with spaces and Unicode filenames.
- Preservation of exact URI representation bytes.
- Native publication while the adapter is stopped.
- Preservation of native identity during adapter restart.
- Restoration of the latest native selection to X11.
- Private publication exclusion from native history.
- Ordinary historical delivery before and after restart.

Each tested ordinary fixture produced exactly one
canonical historical observation.

The referenced file itself was not transferred.

## Production idle resource measurements

Measured after actual graphical and historical
operations over 10.002 seconds of idle operation:

| Component | PSS KiB | Threads | CPU ticks | Context switches |
|---|---:|---:|---:|---:|
| X11 adapter | 1078 | 1 | 0 | 0 |
| Native history watcher | 776 | 1 | 0 | 0 |
| ClipboardBytes consumer | 30361 | 1 | 0 | 0 |

Combined proportional resident memory was 32215 KiB.

The two native resident components accounted for
1854 KiB, approximately 1.81 MiB.

ClipboardBytes is an optional external historical
consumer, not a dependency of the native engine.

These observations establish measured healthy idle
behavior over the stated interval, not a guarantee
of zero activity under all workloads.

## Historical migration

A real historical database was migrated additively.

Acceptance preserved:

- 36305 existing observations.
- 34471 distinct referenced content objects.
- 3587025213 bytes of historical content.

Every referenced source object was SHA-256 verified
and independently copied into recovery storage.

The physical recovery copies were independently
verified again.

Existing database rows, schema definitions, integrity
and foreign keys were preserved.

Repeated initialization was logically idempotent.

Native publication receipt and provenance tables
were introduced without rebuilding historical data.

## Interruption and recovery

Native publisher interruption tests qualified the
tested SIGKILL boundaries on tmpfs and ext4.

Actual graphical restart acceptance preserved
native selection bytes and publication identity.

An isolated Xvfb disconnection caused the installed
X11 adapter to exit in 63.467 ms.

The historical consumer remained independent of
graphical adapter lifecycle.

These results do not establish power-loss durability
or exhaustive correctness across all interleavings.

## Wayland

Actual compositor testing covered KWin with WLR
data-control version 2.

Accepted scenarios include native publication,
external acquisition, synchronization, privacy,
interrupted acquisition, concurrent transfers and
canonical historical delivery.

EXT data-control negotiation is implemented but
actual EXT compositor runtime qualification remains
outstanding.

## Known deployment boundaries

- Native storage requires supported Linux filesystem
  operations and user-private store permissions.
- Graphical adapters require a suitable actual session.
- A real production XFCE logout/login cycle has not
  yet been exercised.
- Explicit adapter restart may be necessary following
  unexpected graphical adapter termination.
- Third-party privacy propagation is advisory.
- Private mode is not encryption or access control.
- Pending retention is bounded and runtime-local.
- Native sequence numbers are store-local.
- One representative payload is archived per publication
  by the current external historical consumer.
- Global atomicity across native and graphical ownership
  changes is not established.
- General remote artifact transfer and application
  message transport are separate future capabilities.

## Engineering records

The other technical documents retain chronological
implementation evidence.

Statements about outstanding work in earlier milestone
sections describe that milestone, not necessarily
the current release status.

This summary is the current qualification index.

## Version-promoted source qualification

All five native crates were promoted to version 1.0.0.

Rust formatting, strict Clippy and the complete
ordinary workspace regression suite passed.

One explicitly designated runtime-filesystem
performance benchmark remained ignored.

All three release executable version declarations
were verified.

The companion ClipboardBytes 0.3.0 regression suite
completed all 92 tests with zero failures, errors
or skipped tests.

The suite used actual version-promoted native and
X11 executables, isolated historical storage and
an isolated Xvfb graphical environment.

The canonical Register implementation passed all
148 regression tests.

These results qualify the version-promoted source.
Historical alpha measurements above retain their
original candidate attribution.
