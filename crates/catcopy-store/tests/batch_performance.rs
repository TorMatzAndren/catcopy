//! Explicit release-mode batch scaling qualification.
//!
//! Excluded from ordinary regression runs because it
//! measures comparatively large accumulated reports.

use catcopy_store::{BatchStore, StoreDirectory};

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Instant;

fn measure(runtime: &Path, record_size: usize, record_count: usize) {
    let directory = tempfile::Builder::new()
        .prefix("catcopy-batch-bench-")
        .tempdir_in(runtime)
        .unwrap();

    fs::set_permissions(directory.path(), fs::Permissions::from_mode(0o700)).unwrap();

    let store = StoreDirectory::open(directory.path()).unwrap();

    let batches = BatchStore::open(&store).unwrap();

    let mut record = vec![0_u8; record_size];

    let mut samples = Vec::new();

    let started = Instant::now();

    println!("\n===== RECORD SIZE: {} KiB =====", record_size / 1024);

    println!("records\tbatch_MiB\tappend_ms\tcumulative_ms");

    for index in 0..record_count {
        record.fill(index as u8);

        let append_started = Instant::now();

        assert_eq!(
            batches.append("benchmark", &record[..]).unwrap(),
            record_size as u64
        );

        let elapsed = append_started.elapsed().as_secs_f64() * 1000.0;

        samples.push(elapsed);

        let count = index + 1;

        if count == 1 || count == record_count || count.is_power_of_two() {
            println!(
                "{}\t{:.3}\t{:.3}\t{:.3}",
                count,
                (count * record_size) as f64 / 1048576.0,
                elapsed,
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
    }

    let total_seconds = started.elapsed().as_secs_f64();

    let payload_bytes = record_count as u64 * record_size as u64;

    let logical_write_bytes =
        record_size as u64 * record_count as u64 * (record_count as u64 + 1) / 2;

    let mut sorted = samples.clone();

    sorted.sort_by(f64::total_cmp);

    let median = sorted[sorted.len() / 2];

    let p95 = sorted[(sorted.len() * 95).div_ceil(100).saturating_sub(1)];

    println!("Final payload: {:.3} MiB", payload_bytes as f64 / 1048576.0);

    println!(
        "Original replacement logical write volume: {:.3} MiB",
        logical_write_bytes as f64 / 1048576.0
    );

    println!(
        "Original replacement write amplification: {:.2}x",
        logical_write_bytes as f64 / payload_bytes as f64
    );

    let incremental_bytes = payload_bytes + 32 * record_count as u64;

    println!(
        "Incremental logical content and commit bytes: {}",
        incremental_bytes
    );

    println!(
        "Incremental logical write amplification: {:.6}x",
        incremental_bytes as f64 / payload_bytes as f64
    );

    println!("Median append: {median:.3} ms");
    println!("P95 append: {p95:.3} ms");

    println!("Final append: {:.3} ms", samples.last().unwrap());

    println!("Total append time: {:.3} ms", total_seconds * 1000.0);

    println!(
        "Effective payload throughput: {:.2} MiB/s",
        payload_bytes as f64 / 1048576.0 / total_seconds
    );

    println!("===== VERIFY COMPLETE REPORT =====");

    let verify_started = Instant::now();

    let mut reader = batches.open_batch("benchmark").unwrap();

    for index in 0..record_count {
        reader.read_exact(&mut record).unwrap();

        assert!(
            record.iter().all(|byte| *byte == index as u8),
            "Incorrect record {index}"
        );
    }

    let mut tail = [0_u8; 1];

    assert_eq!(reader.read(&mut tail).unwrap(), 0);

    println!(
        "Verified every byte in {:.3} ms",
        verify_started.elapsed().as_secs_f64() * 1000.0
    );

    drop(reader);

    batches.clear("benchmark").unwrap();

    assert_eq!(
        fs::read_dir(directory.path().join(".batches"))
            .unwrap()
            .count(),
        0
    );

    println!("PASS: Exact report integrity");
    println!("PASS: Complete report release");
}

#[test]
#[ignore = "Explicit runtime-filesystem performance qualification"]
fn native_batch_scaling() {
    let runtime =
        std::env::var_os("CATCOPY_BENCH_RUNTIME").expect("Set CATCOPY_BENCH_RUNTIME explicitly");

    let runtime = Path::new(&runtime);

    measure(runtime, 4096, 64);
    measure(runtime, 65536, 256);
    measure(runtime, 1048576, 64);

    println!("\n===== BATCH SCALING QUALIFICATION COMPLETE =====");
}
