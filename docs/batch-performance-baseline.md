# Native batch performance baseline

Qualification: CC1-06B.2A
Date: 2026-12-11
Host: TMW
Implementation: afeafb7
Build: Rust release profile
Filesystem: tmpfs, /run/user/1000

## Measured results

| Record bytes | Records | Final MiB | Total ms | Median ms | P95 ms | Final append ms |
|---:|---:|---:|---:|---:|---:|---:|
| 4096 | 64 | 0.25 | 5.770 | 0.093 | 0.122 | 0.125 |
| 65536 | 256 | 16 | 1147.501 | 4.313 | 9.281 | 8.872 |
| 1048576 | 64 | 64 | 1229.070 | 19.137 | 36.045 | 38.577 |

Effective payload throughput:
43.33, 13.94 and 52.07 MiB/s respectively.

All accumulated report bytes independently verified.
All benchmark reports released.

Theoretical logical write amplification:
32.5x, 128.5x and 32.5x respectively.

These are logical byte volumes, not measured physical
storage writes.

The benchmark includes snapshot construction and
publication. It excludes process startup and CLI parsing.

These are single-run baseline observations rather than
statistical estimates across independent benchmark runs.

## Reproduction

    CATCOPY_BENCH_RUNTIME=/run/user/$(id -u) \
        cargo test --offline --locked --release \
        -p catcopy-store --test batch_performance \
        -- --ignored --nocapture --test-threads=1

The benchmark remains excluded from ordinary regressions.

## Incremental transaction comparison

Qualification: CC1-06B.2B.2
Host: TMW
Filesystem: tmpfs, /run/user/1000
Build: Rust release profile

| Record bytes | Records | Final MiB | Total ms | Median ms | P95 ms | Final append ms |
|---:|---:|---:|---:|---:|---:|---:|
| 4096 | 64 | 0.25 | 2.669 | 0.038 | 0.051 | 0.037 |
| 65536 | 256 | 16 | 15.534 | 0.057 | 0.071 | 0.061 |
| 1048576 | 64 | 64 | 24.728 | 0.361 | 0.415 | 0.350 |

Effective payload throughput:
93.67, 1030.03 and 2588.15 MiB/s respectively.

Report construction speedups:
2.16x, 73.87x and 49.70x respectively.

Existing report bytes are no longer recopied during
append. The incremental implementation writes new
report bytes plus a 32-byte commit record per append,
excluding filesystem-level metadata overhead.

The previous benchmark's amplification calculation
described the original replacement implementation,
not the incremental implementation.

## Negative observations

Complete report verification times:

| Final MiB | Original ms | Incremental ms |
|---:|---:|---:|
| 0.25 | 0.107 | 0.184 |
| 16 | 6.125 | 13.937 |
| 64 | 39.177 | 55.383 |

The incremental implementation exhibited slower
verification in these single-run observations.

The cause has not been established. These measurements
do not establish a statistically qualified read
performance regression.

Both implementations verified every accumulated byte.

The construction improvements are consistent with
eliminating repeated full-report copying.

All twenty batch regression tests passed.
No additional dependencies were introduced.
