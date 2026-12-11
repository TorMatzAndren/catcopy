# CatCopy 1.0 — Native data exchange

## Purpose

CatCopy is Jarri's native data exchange capability.

It is independently usable from terminals, applications,
headless systems and future Jarri communication buses.

The conventional graphical clipboard is an optional
integration destination, not the underlying architecture.

## Implementation language

Rust is the production implementation language.

Qualified initial compiler: Rust 1.100.1.
Language edition: 2024.

Shell scripts remain acceptable for engineering orchestration,
qualification and packaging.

## Mandatory independence

The native CatCopy core must not depend on:

- X11
- Wayland
- Xwayland
- xclip
- xsel
- wl-copy or wl-paste
- pbcopy or pbpaste
- GTK or Qt
- Python or Bash runtime execution
- A graphical session
- Jarri Exec
- WS2
- A mandatory resident daemon

Optional external interoperability adapters must remain
outside the core dependency graph.

## Architectural boundaries

### Core

Owns payload identity, metadata, ownership, access semantics,
integrity, publication and lifecycle.

Does not implement application message routing, graphical
protocols, network authentication or remote command authority.

### Storage

Provides secure native payload storage and streaming access.

Storage mechanisms must be selected through qualification,
including correctness, security and performance evaluation.

No unbounded accumulation of transient payloads.

### CLI

Preserves c and catcopy command compatibility.

The existing terminal workflow remains first-class:

    command 2>&1 | tee >(c)

Existing stdout, stderr, status, framing and exit behaviour
must be preserved unless explicitly revised and documented.

### Optional adapters

Conventional desktop interoperability belongs outside
the native core.

Existing SSH text delivery remains a compatibility feature.

Future Android, WS2 and Jarri Exec integration must consume
well-defined CatCopy interfaces rather than internal files
or implementation-specific state.

## Payload semantics

Distinguish at least:

- Raw byte streams
- Text payloads
- Local file references
- Materialized binary artifacts

A file reference is not equivalent to the file contents.

Text transport framing remains a presentation capability,
not a mutation of the underlying payload.

Binary data must never require conversion to base64 or
embedding in a textual execution report.

Payload identifiers must not implicitly grant access authority.

## Public interface

Initial conceptual operations:

- Publish a payload
- Inspect payload metadata
- Read a payload as a stream
- Remove or release a payload

The final API and serialization contracts will be established
after storage and lifecycle semantics are qualified.

Do not expose a Rust ABI as a stable cross-process protocol.

## Lifecycle

Publication must be atomic.

An unsuccessful publication must not corrupt or replace
the previously valid payload.

Concurrent readers must observe consistent payloads.

Ownership, retention and deletion semantics must be explicit.

Graphical selection owners must never inherit execution-scoped
stdout or stderr descriptors.

Persistent components require demonstrated operational need.

## Compatibility

CatCopy 0.4.2 is the accepted production fallback.

Preserve:

- Stdin capture
- Process substitution workflows
- Text file framing
- Multiple file operands
- Binary file references
- Explicit stdout delivery
- Clipboard interoperability
- Existing SSH text delivery
- Command execution and exit status
- Process group and terminal ownership behaviour
- Named batch operations
- Raw and cleaned batch modes
- Quiet and verbose status behaviour
- Secure file and state handling

Legacy backend selectors require an explicit compatibility
or migration contract.

Native payload exchange extends existing functionality.
It must not silently change established CLI semantics.

## Future Exec integration

CatCopy must be prepared for future local and distributed
application communication.

Its payload contract must remain independent of bus routing,
transport authentication and device discovery.

No Exec bus implementation is required for CatCopy 1.0.

## Engineering discipline

Prefer small independently testable changes.

Measure compiled size, memory, CPU, throughput and latency.

Do not impose arbitrary size limits or sacrifice correctness
for superficial dependency or byte-count reductions.

Retain evidence, qualify behaviour and close accepted stages.

No production replacement before demonstrated compatibility.
