# CatCopy native watcher performance

> **Release context:** This document retains chronological engineering milestones.
> Earlier implementation and deployment status statements describe their original checkpoints.
> See [current release qualification](release-qualification-1.0.md) and [installation](installation-1.0.md).

## Qualification

Milestone: CC1-05E.2A-R1
Date: 2026-12-11
Host: TMW
Platform: Linux x86_64
Implementation: Rust, rustix 1.1.5, inotify
Build: native release

## Idle observation

Observation interval: 3.000 seconds
CPU ticks: 0
CPU time: 0.000000 seconds
Mean observed CPU utilization: 0.000000%
Voluntary context switches: 0
Nonvoluntary context switches: 0
VmHWM: 2120 KiB
VmRSS: 2120 KiB
PSS: 566 KiB
Private clean memory: 0 KiB
Private dirty memory: 556 KiB
Threads: 1

Kernel wait channel:
poll_schedule_timeout.constprop.0

## End-to-end notification latency

Sequential samples: 32

Minimum: 0.807 ms
Median: 0.883 ms
P95: 1.040 ms
Maximum: 1.044 ms

Measurement includes independent publisher startup,
publication and notification retrieval.

## Executable

Unstripped release executable: 643872 bytes

Runtime dynamic libraries:
libc.so.6
libgcc_s.so.1
Linux dynamic loader

No graphical libraries or mandatory resident services.

## Acceptance

160 native regression test entries passed.
Seven CLI acceptance suites passed.
Installed production CatCopy remained unchanged.

## Limitations

The idle observation is a finite measurement and does
not prove indefinite zero CPU consumption.

The latency measurement does not isolate kernel
notification latency from publication and process startup.

Notifications are state invalidations, not a durable
history journal. Events may coalesce or overflow.

An idle CLI watcher requires explicit termination by
its owner. Disconnected output consumers are not yet
detected until another notification is emitted.

The native subscription descriptor can be integrated
directly into an existing application event loop.

No performance superiority over other clipboard
utilities is claimed without comparable measurements.
