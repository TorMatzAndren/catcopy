# CatCopy 1.0 native storage foundation

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

Status: accepted within the initial Linux storage scope.

## Implementation

- Rust native core and filesystem store.
- Independent 128-bit random publication identities.
- SHA-256 integrity and 64-bit payload length.
- Single-pass streaming with a 64 KiB transfer buffer.
- Versioned 64-byte internal storage header.
- Descriptor-relative private directory authority.
- Anonymous inode staging using O_TMPFILE.
- Non-overwriting publication using linkat.
- Independent metadata inspection and content verification.
- Verified imports before publication.
- Explicit publication removal.
- Existing readers retain their open descriptors after removal.

## Qualification

77 regression test entries passed, including the subprocess
helper and actual publisher forced-termination regression.

An actual Rust publisher was terminated with SIGKILL while
holding an anonymous inode containing 8 MiB of payload data.

No abandoned directory entry remained. Existing publications
remained intact and subsequent publication and removal succeeded.

Anonymous inode creation and unprivileged publication were
also demonstrated on ext4 and tmpfs storage locations on TMW.

## Boundaries and limitations

- No X11 or Wayland dependency.
- No mandatory daemon or cleanup service.
- O_TMPFILE support and accessible procfs are required.
- Unsupported storage environments fail explicitly.
- Atomic visibility is not full power-loss durability.
- Published content is immutable by API contract.
- Same-UID applications remain within one trust domain.
- Metadata inspection does not independently verify content.
- SHA-256 provides integrity, not sender authentication.
- Execution deadlines remain the caller's responsibility.
- Removal is namespace release, not secure erasure.
- Descriptor lifetime was demonstrated; reclaimed filesystem
  blocks were not independently measured.
- Automatic retention and storage selection are not defined.
- The storage header is not an Exec network wire protocol.

The existing production CatCopy installation remains unchanged.
