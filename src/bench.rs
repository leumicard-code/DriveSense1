// ============================================================================
// bench.rs — Non-Destructive Storage Benchmark (SEQ1M & RND4K Read/Write)
// ============================================================================

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const SEQ_BLOCK: usize = 1024 * 1024; // 1 MiB
const RND_BLOCK: usize = 4096; // 4 KiB
const RND_OPS: usize = 1500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchResult {
    pub target_dir: String,
    pub test_size_mb: u64,
    pub seq_write_mb_s: f64,
    pub seq_read_mb_s: f64,
    pub rnd4k_read_mb_s: f64,
    pub rnd4k_read_iops: f64,
    pub rnd4k_write_mb_s: f64,
    pub rnd4k_write_iops: f64,
    pub timestamp: String,
}

#[derive(Debug, Clone)]
pub struct BenchProgress {
    pub phase: String,
    pub fraction: f64,
    pub live_mb_s: f64,
}

struct TempBenchGuard {
    path: PathBuf,
}

impl Drop for TempBenchGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Evicts OS page cache for the benchmark file so reads measure real drive speed.
fn drop_page_cache(fd: i32, len: u64) {
    unsafe {
        let _ = libc::posix_fadvise(fd, 0, len as libc::off_t, libc::POSIX_FADV_DONTNEED);
    }
}

pub fn run_benchmark<F>(
    target_dir: &Path,
    test_size_mb: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<BenchResult>
where
    F: FnMut(BenchProgress),
{
    if !target_dir.is_dir() {
        bail!("Target path is not a directory: {}", target_dir.display());
    }
    let size_mb = test_size_mb.clamp(16, 2048);
    let total_bytes = size_mb * 1024 * 1024;

    if let Some((_, free_bytes)) = crate::smart::statvfs_usage(&target_dir.to_string_lossy())
        && free_bytes < total_bytes + 64 * 1024 * 1024 {
            bail!(
                "אין מספיק מקום פנוי בתיקייה ({} פנוי, נדרש לפחות {} MB)",
                crate::smart::format_bytes(free_bytes),
                size_mb + 64
            );
        }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = target_dir.join(format!(".drivesense_bench_{}_{nanos}.tmp", std::process::id()));
    let _guard = TempBenchGuard {
        path: tmp_path.clone(),
    };

    // Non-zero incompressible-ish deterministic pattern (avoids Btrfs/ZFS zero-page compression!)
    let mut seq_buf = vec![0u8; SEQ_BLOCK];
    fill_prng(&mut seq_buf, 0xA55A_1234_5678_9ABC);

    // ── Phase 1/4: Sequential 1 MiB Write ──────────────────────────────────
    on_progress(BenchProgress {
        phase: "1/4 כתיבה רציפה (SEQ1M Write)...".into(),
        fraction: 0.02,
        live_mb_s: 0.0,
    });

    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .read(true)
        .write(true)
        .open(&tmp_path)
        .with_context(|| format!("Cannot create benchmark file in {}", target_dir.display()))?;

    let blocks = (total_bytes / SEQ_BLOCK as u64) as usize;
    let t0 = Instant::now();
    for i in 0..blocks {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבנצ׳מרק בוטל על ידי המשתמש");
        }
        // Vary first 8 bytes per block so dedup/compression can't cheat
        seq_buf[..8].copy_from_slice(&(i as u64).to_le_bytes());
        file.write_all(&seq_buf)?;
        if i % 8 == 7 || i + 1 == blocks {
            let secs = t0.elapsed().as_secs_f64().max(0.001);
            let done_mb = (i + 1) as f64;
            on_progress(BenchProgress {
                phase: "1/4 כתיבה רציפה (SEQ1M Write)...".into(),
                fraction: 0.25 * ((i + 1) as f64 / blocks as f64),
                live_mb_s: done_mb / secs,
            });
        }
    }
    file.sync_all()?;
    let seq_write_mb_s = (total_bytes as f64 / (1024.0 * 1024.0)) / t0.elapsed().as_secs_f64().max(0.001);

    // Evict page cache before measuring Sequential Read
    drop_page_cache(file.as_raw_fd(), total_bytes);

    // ── Phase 2/4: Sequential 1 MiB Read ───────────────────────────────────
    on_progress(BenchProgress {
        phase: "2/4 קריאה רציפה (SEQ1M Read)...".into(),
        fraction: 0.27,
        live_mb_s: 0.0,
    });

    file.seek(SeekFrom::Start(0))?;
    let mut read_buf = vec![0u8; SEQ_BLOCK];
    let t1 = Instant::now();
    for i in 0..blocks {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבנצ׳מרק בוטל על ידי המשתמש");
        }
        file.read_exact(&mut read_buf)?;
        if i % 8 == 7 || i + 1 == blocks {
            let secs = t1.elapsed().as_secs_f64().max(0.001);
            let done_mb = (i + 1) as f64;
            on_progress(BenchProgress {
                phase: "2/4 קריאה רציפה (SEQ1M Read)...".into(),
                fraction: 0.25 + 0.25 * ((i + 1) as f64 / blocks as f64),
                live_mb_s: done_mb / secs,
            });
        }
    }
    let seq_read_mb_s = (total_bytes as f64 / (1024.0 * 1024.0)) / t1.elapsed().as_secs_f64().max(0.001);

    // ── Phase 3/4: Random 4K Read ──────────────────────────────────────────
    drop_page_cache(file.as_raw_fd(), total_bytes);
    on_progress(BenchProgress {
        phase: "3/4 קריאה אקראית (RND4K Read)...".into(),
        fraction: 0.52,
        live_mb_s: 0.0,
    });

    let total_4k_slots = (total_bytes / RND_BLOCK as u64).max(1);
    let mut rng_state: u64 = 0xDEAD_BEEF_CAFE_BABE;
    let mut rnd_buf = vec![0u8; RND_BLOCK];
    let t2 = Instant::now();
    for op in 0..RND_OPS {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבנצ׳מרק בוטל על ידי המשתמש");
        }
        rng_state = xorshift64(rng_state);
        let slot = rng_state % total_4k_slots;
        file.seek(SeekFrom::Start(slot * RND_BLOCK as u64))?;
        file.read_exact(&mut rnd_buf)?;
        if op % 100 == 99 || op + 1 == RND_OPS {
            let secs = t2.elapsed().as_secs_f64().max(0.001);
            let mb = ((op + 1) * RND_BLOCK) as f64 / (1024.0 * 1024.0);
            on_progress(BenchProgress {
                phase: "3/4 קריאה אקראית (RND4K Read)...".into(),
                fraction: 0.50 + 0.25 * ((op + 1) as f64 / RND_OPS as f64),
                live_mb_s: mb / secs,
            });
        }
    }
    let rnd_read_secs = t2.elapsed().as_secs_f64().max(0.001);
    let rnd4k_read_mb_s = ((RND_OPS * RND_BLOCK) as f64 / (1024.0 * 1024.0)) / rnd_read_secs;
    let rnd4k_read_iops = RND_OPS as f64 / rnd_read_secs;

    // ── Phase 4/4: Random 4K Write ─────────────────────────────────────────
    on_progress(BenchProgress {
        phase: "4/4 כתיבה אקראית (RND4K Write)...".into(),
        fraction: 0.77,
        live_mb_s: 0.0,
    });

    fill_prng(&mut rnd_buf, 0x1122_3344_5566_7788);
    let write_ops = RND_OPS / 2;
    let t3 = Instant::now();
    for op in 0..write_ops {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבנצ׳מרק בוטל על ידי המשתמש");
        }
        rng_state = xorshift64(rng_state);
        let slot = rng_state % total_4k_slots;
        rnd_buf[..8].copy_from_slice(&(op as u64).to_le_bytes());
        file.seek(SeekFrom::Start(slot * RND_BLOCK as u64))?;
        file.write_all(&rnd_buf)?;
        if op % 75 == 74 || op + 1 == write_ops {
            let secs = t3.elapsed().as_secs_f64().max(0.001);
            let mb = ((op + 1) * RND_BLOCK) as f64 / (1024.0 * 1024.0);
            on_progress(BenchProgress {
                phase: "4/4 כתיבה אקראית (RND4K Write)...".into(),
                fraction: 0.75 + 0.24 * ((op + 1) as f64 / write_ops as f64),
                live_mb_s: mb / secs,
            });
        }
    }
    file.sync_all()?;
    let rnd_write_secs = t3.elapsed().as_secs_f64().max(0.001);
    let rnd4k_write_mb_s = ((write_ops * RND_BLOCK) as f64 / (1024.0 * 1024.0)) / rnd_write_secs;
    let rnd4k_write_iops = write_ops as f64 / rnd_write_secs;

    drop(file);

    on_progress(BenchProgress {
        phase: "הבנצ׳מרק הושלם!".into(),
        fraction: 1.0,
        live_mb_s: seq_read_mb_s,
    });

    Ok(BenchResult {
        target_dir: target_dir.display().to_string(),
        test_size_mb: size_mb,
        seq_write_mb_s,
        seq_read_mb_s,
        rnd4k_read_mb_s,
        rnd4k_read_iops,
        rnd4k_write_mb_s,
        rnd4k_write_iops,
        timestamp: local_hhmm(),
    })
}

fn xorshift64(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

fn fill_prng(buf: &mut [u8], seed: u64) {
    let mut s = seed;
    for chunk in buf.as_chunks_mut::<8>().0 {
        s = xorshift64(s);
        chunk.copy_from_slice(&s.to_le_bytes());
    }
}

fn local_hhmm() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mins = (secs / 60) % 60;
    let hrs = (secs / 3600) % 24;
    format!("{hrs:02}:{mins:02} UTC")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn benchmark_runs_and_cleans_up_temp_file() {
        let dir = std::env::temp_dir().join(format!("ds_bench_test_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cancel = AtomicBool::new(false);
        let res = run_benchmark(&dir, 16, &cancel, |_| {}).unwrap();
        assert!(res.seq_write_mb_s > 0.0);
        assert!(res.seq_read_mb_s > 0.0);
        assert!(res.rnd4k_read_iops > 0.0);
        assert!(res.rnd4k_write_iops > 0.0);
        // Verify temp file was deleted by RAII guard
        let leftovers = fs::read_dir(&dir).unwrap().count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
