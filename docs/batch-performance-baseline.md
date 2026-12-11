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
