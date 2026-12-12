# CatCopy 1.0 installation and migration

## Package architecture

The native engine is independent of graphical sessions.

The Debian packages are:

- `catcopy`: native engine and compatibility commands.
- `catcopy-x11`: optional X11 synchronization.
- `catcopy-wayland`: optional Wayland synchronization.

The graphical packages require the matching native
package version.

The native package provides relative symbolic links
named `c` and `catcopy` to `catcopy-native`.

There is no mandatory native daemon.

## Building

Use the repository's pinned Rust toolchain, locked
dependencies, Debian package construction tools and
the system linker and binary utilities.

Acquire the locked dependencies before attempting an
offline build.

From a clean committed checkout:

    ./build-deb.sh

For an explicit output directory:

    ./build-deb.sh /absolute/path/to/output

The builder exports committed source, builds the
native executables, strips them, derives runtime
library dependencies and constructs Debian archives.

The build normalizes source paths and package
timestamps.

## Installing

Install the native package using the local Debian
package manager.

For the current candidate:

    sudo apt install ./catcopy_1.0.0~alpha.1_amd64.deb

For X11, additionally install the matching adapter:

    sudo apt install ./catcopy-x11_1.0.0~alpha.1_amd64.deb

For Wayland, use the matching Wayland package instead.

Use the actual architecture and version of your
downloaded packages.

Installation alone does not activate graphical
synchronization or historical retention.

## Headless usage

No graphical adapter is required.

    printf 'example\n' | c
    c --paste
    c --inspect

Native operations work independently of DISPLAY
and WAYLAND_DISPLAY.

The default runtime store is private to the user.

Use CATCOPY_STORE or --store for deliberately
isolated storage.

## Graphical sessions

Launch the appropriate adapter inside a compatible
graphical session:

    catcopy-x11 --sync

or:

    catcopy-wayland --sync

Run only one synchronization adapter for the
intended store and graphical session.

Do not start a graphical adapter from an SSH or
execution context without establishing the actual
session environment and credentials.

On X11 this includes DISPLAY and, when needed,
XAUTHORITY.

Wayland requires access to the actual compositor
socket and supported data-control protocol.

Session startup and supervision are deployment
responsibilities. The packages do not assume one
particular desktop environment.

The adapter can terminate when its display server
disconnects without destroying the native selection.

Avoid indefinite restart loops after graphical
logout. A session activation mechanism should
start the adapter when a suitable session exists.

## Historical recording

Historical retention is disabled by default.

The per-store .observation-policy file enables
bounded pending retention.

An example policy is:

    CCOR1 268435456 1024

This allows 256 MiB and 1024 pending publications.

The values are example deployment settings, not
universal recommendations or clipboard size limits.

The policy must satisfy the native store's ownership,
file type and permission requirements.

A qualified historical consumer is necessary to
deliver and acknowledge retained publications.

ClipboardBytes supports native-history acquisition
with a compatible Jarri Register installation.

Do not run legacy graphical historical acquisition
alongside native historical acquisition.

Pending retention resides in runtime storage and
does not survive reboot. Permanent history belongs
to the historical authority.

## Upgrading from 0.4.x

Before replacing the previous implementation:

1. Preserve the existing package and relevant
   deployment configuration.
2. Identify scripts that explicitly select old
   external clipboard backends.
3. Identify historical clipboard acquisition
   processes and competing clipboard managers.
4. Back up the historical database and all referenced
   content objects when an external history system
   is used.
5. Quiesce the legacy acquisition path before
   activating native historical acquisition.
6. Install the native packages.
7. Activate the optional graphical adapter.
8. Verify actual clipboard interoperability and
   historical delivery before accepting the upgrade.

The native CatCopy package does not migrate an
external historical database automatically.

The historical source installer and uninstaller
must not be used to replace or remove package-owned
native files.

## Compatibility considerations

The native compatibility commands retain ordinary
terminal capture, file classification, command
capture and named batch workflows.

Legacy external backend selection is not equivalent
to native 1.0 graphical integration.

Inspect the compatibility reference before upgrading
scripts that depend on explicit backend selection.

Remote clipboard publication requires a compatible
native receiver. Mixed-version remote endpoints
must be migrated deliberately.

Local capture of SSH command output remains possible
without CatCopy installed on the remote endpoint.

File references identify existing files. They are
not a general file-transfer protocol.

## Recovery

Retain the previous package until deployment
acceptance is complete.

Stop native historical and graphical acquisition
before reverting an integrated historical deployment.

Do not restore an older historical database over
newly acquired observations without first preserving
the newer data.

Historical migration and rollback depend on the
external historical authority's own contract.

Verify package integrity, historical consistency
and acquisition topology after recovery.

See also:

- [Compatibility](compatibility-1.0.md)
- [Observation retention](observation-retention.md)
- [Release qualification](release-qualification-1.0.md)
