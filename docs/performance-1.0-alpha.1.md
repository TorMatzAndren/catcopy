# CatCopy 1.0.0-alpha.1 performance baseline

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

Qualification: CC1-04B.1
Date: 2026-12-11
Host: TMW
Rust: 1.100.1
Payload: 67108864 bytes
SHA-256:
281e519df3077b557c6b03f5da83c4e8d397219259615dd7c3308f89cae8f2a6

## Release executable

Unstripped: 523000 bytes
Stripped: 394448 bytes

Release SHA-256:
0d6276ef392030a8e0f7d90cee04ee4ca1e6c966faa243188544817babd52d80

Both executable variants passed independent CLI acceptance.

## Persistent ext4 storage

Operation   Wall ms    MiB/s     User ms   System ms
publish     199.614     320.62    35.497     28.451
read         18.224    3511.79     4.660     13.389
verify       36.306    1762.80    31.797      4.348
import      211.188     303.05    29.173     34.479

## Transient tmpfs storage

Operation   Wall ms    MiB/s     User ms   System ms
publish      72.274     885.52    36.851     35.285
read         18.985    3371.14     0.000     18.846
verify       38.155    1677.35    33.891      4.127
import       57.440    1114.21    16.737     40.564

## Scope

Single-run end-to-end CLI measurements.
Read output directed to /dev/null.
Publication synchronizes file contents.
Storage overhead: 64 logical bytes per publication.

These are not sustained disk-speed measurements.
Cache effects, peak memory, physical allocation and
write amplification were not independently quantified.

No optimization changes are justified by this baseline.
Future optimization must be measured against equivalent
workloads and preserve correctness.
