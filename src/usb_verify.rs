// ============================================================================
// usb_verify.rs — Non-Destructive Fake / Failing USB Flash Verifier (F3-Style)
// ============================================================================

use anyhow::{Context, Result, bail};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const IO_BUF: usize = 2 * 1024 * 1024; // 2 MiB
const FILE_CHUNK_BYTES: u64 = 64 * 1024 * 1024; // 64 MiB per verify file
const RESERVE_FREE_BYTES: u64 = 32 * 1024 * 1024; // Leave 32 MiB breathing room

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyScope {
    Quick256Mb,
    Medium1Gb,
    FullFreeSpace,
}

impl VerifyScope {
    pub fn max_bytes(self) -> Option<u64> {
        match self {
            Self::Quick256Mb => Some(256 * 1024 * 1024),
            Self::Medium1Gb => Some(1024 * 1024 * 1024),
            Self::FullFreeSpace => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VerifyProgress {
    pub phase: String,
    pub fraction: f64,
    pub bytes_processed: u64,
    pub total_bytes: u64,
    pub speed_mb_s: f64,
    pub corrupted_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct VerifyReport {
    pub target_dir: String,
    pub total_tested_bytes: u64,
    pub verified_ok_bytes: u64,
    pub corrupted_bytes: u64,
    pub first_bad_offset: Option<u64>,
    pub avg_write_mb_s: f64,
    pub avg_read_mb_s: f64,
    pub passed: bool,
}

struct VerifyDirGuard {
    dir: PathBuf,
}

impl Drop for VerifyDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

const FORBIDDEN_ROOTS: &[&str] = &["/", "/boot", "/boot/efi", "/usr", "/var", "/etc"];

/// Runs a safe, non-destructive F3-style write-then-verify pass on `mount_dir`.
/// Never touches existing user files and always deletes all `.h2w` chunks via RAII guard.
pub fn verify_flash_capacity<F>(
    mount_dir: &Path,
    scope: VerifyScope,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<VerifyReport>
where
    F: FnMut(VerifyProgress),
{
    if !mount_dir.is_dir() {
        bail!("נתיב היעד אינו תיקייה קיימת: {}", mount_dir.display());
    }
    let canon = mount_dir
        .canonicalize()
        .unwrap_or_else(|_| mount_dir.to_path_buf());
    if let Some(s) = canon.to_str()
        && FORBIDDEN_ROOTS.contains(&s) {
            bail!("חסימת בטיחות: לא מריצים בדיקת Flash ישירות על תיקיית מערכת ({s})");
        }

    let (_, free_bytes) = crate::smart::statvfs_usage(&canon.to_string_lossy())
        .context("לא ניתן לקרוא שטח פנוי בתיקייה שנבחרה")?;
    let usable = free_bytes.saturating_sub(RESERVE_FREE_BYTES);
    if usable < 16 * 1024 * 1024 {
        bail!(
            "אין מספיק שטח פנוי לבדיקה (נדרש לפחות 48 MB פנויים, נמצאו {})",
            crate::smart::format_bytes(free_bytes)
        );
    }

    let target_bytes = match scope.max_bytes() {
        Some(limit) => usable.min(limit),
        None => usable,
    };
    verify_flash_exact_bytes(&canon, target_bytes, FILE_CHUNK_BYTES, cancel, &mut on_progress)
}

fn verify_flash_exact_bytes<F>(
    target_dir: &Path,
    total_bytes: u64,
    chunk_file_bytes: u64,
    cancel: &AtomicBool,
    on_progress: &mut F,
) -> Result<VerifyReport>
where
    F: FnMut(VerifyProgress),
{
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let run_seed = (nanos as u64) ^ ((std::process::id() as u64) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    let work_dir = target_dir.join(format!(".drivesense_verify_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&work_dir)
        .with_context(|| format!("לא ניתן ליצור תיקיית בדיקה בתוך {}", target_dir.display()))?;
    let _guard = VerifyDirGuard {
        dir: work_dir.clone(),
    };

    let mut files: Vec<(PathBuf, u64, u64)> = Vec::new();
    let mut write_buf = vec![0u8; IO_BUF];

    // ── Phase 1/2: Write uniquely seeded blocks ────────────────────────────
    let mut written_total = 0u64;
    let mut file_idx = 0u64;
    let write_start = Instant::now();
    let mut last_emit = Instant::now();

    while written_total < total_bytes {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבדיקה בוטלה על ידי המשתמש (קבצי הבדיקה נמחקו)");
        }
        let this_file_size = (total_bytes - written_total).min(chunk_file_bytes);
        let file_path = work_dir.join(format!("ds_{file_idx:04}.h2w"));
        let mut f = File::create(&file_path)
            .with_context(|| format!("שגיאה ביצירת קובץ בדיקה {}", file_path.display()))?;

        let file_start_offset = written_total;
        let mut in_file = 0u64;
        while in_file < this_file_size {
            if cancel.load(Ordering::Relaxed) {
                bail!("הבדיקה בוטלה על ידי המשתמש (קבצי הבדיקה נמחקו)");
            }
            let step = (this_file_size - in_file).min(write_buf.len() as u64) as usize;
            fill_expected_block(
                &mut write_buf[..step],
                run_seed,
                file_start_offset + in_file,
            );
            f.write_all(&write_buf[..step])?;
            in_file += step as u64;
            written_total += step as u64;

            if last_emit.elapsed() >= Duration::from_millis(120) || written_total == total_bytes {
                let secs = write_start.elapsed().as_secs_f64().max(0.001);
                on_progress(VerifyProgress {
                    phase: "שלב 1/2: כתיבת בלוקים ייחודיים...".into(),
                    fraction: 0.5 * (written_total as f64 / total_bytes.max(1) as f64),
                    bytes_processed: written_total,
                    total_bytes,
                    speed_mb_s: (written_total as f64 / (1024.0 * 1024.0)) / secs,
                    corrupted_bytes: 0,
                });
                last_emit = Instant::now();
            }
        }

        f.sync_all()?;
        unsafe {
            let _ = libc::posix_fadvise(
                f.as_raw_fd(),
                0,
                this_file_size as libc::off_t,
                libc::POSIX_FADV_DONTNEED,
            );
        }
        files.push((file_path, file_start_offset, this_file_size));
        file_idx += 1;
    }

    let avg_write_mb_s =
        (written_total as f64 / (1024.0 * 1024.0)) / write_start.elapsed().as_secs_f64().max(0.001);

    // ── Phase 2/2: Read back & bit-verify every block ──────────────────────
    let mut read_buf = vec![0u8; IO_BUF];
    let mut expected_buf = vec![0u8; IO_BUF];
    let mut verified_total = 0u64;
    let mut corrupted_bytes = 0u64;
    let mut first_bad_offset: Option<u64> = None;
    let read_start = Instant::now();
    last_emit = Instant::now();

    for (path, start_offset, expected_len) in &files {
        if cancel.load(Ordering::Relaxed) {
            bail!("הבדיקה בוטלה על ידי המשתמש (קבצי הבדיקה נמחקו)");
        }
        let mut f = File::open(path)?;
        unsafe {
            let _ = libc::posix_fadvise(
                f.as_raw_fd(),
                0,
                *expected_len as libc::off_t,
                libc::POSIX_FADV_DONTNEED,
            );
        }

        let mut in_file = 0u64;
        while in_file < *expected_len {
            if cancel.load(Ordering::Relaxed) {
                bail!("הבדיקה בוטלה על ידי המשתמש (קבצי הבדיקה נמחקו)");
            }
            let step = (*expected_len - in_file).min(read_buf.len() as u64) as usize;
            let got = read_full_or_eof(&mut f, &mut read_buf[..step])?;
            fill_expected_block(
                &mut expected_buf[..step],
                run_seed,
                *start_offset + in_file,
            );

            if got < step {
                let missing = (step - got) as u64;
                corrupted_bytes = corrupted_bytes.saturating_add(missing);
                if first_bad_offset.is_none() {
                    first_bad_offset = Some(*start_offset + in_file + got as u64);
                }
            }

            if read_buf[..got] != expected_buf[..got] {
                for j in 0..got {
                    if read_buf[j] != expected_buf[j] {
                        corrupted_bytes = corrupted_bytes.saturating_add(1);
                        if first_bad_offset.is_none() {
                            first_bad_offset = Some(*start_offset + in_file + j as u64);
                        }
                    }
                }
            }

            in_file += step as u64;
            verified_total += step as u64;

            if last_emit.elapsed() >= Duration::from_millis(120) || verified_total == total_bytes {
                let secs = read_start.elapsed().as_secs_f64().max(0.001);
                on_progress(VerifyProgress {
                    phase: "שלב 2/2: קריאה ואימות ביט-אחר-ביט...".into(),
                    fraction: 0.5 + 0.5 * (verified_total as f64 / total_bytes.max(1) as f64),
                    bytes_processed: verified_total,
                    total_bytes,
                    speed_mb_s: (verified_total as f64 / (1024.0 * 1024.0)) / secs,
                    corrupted_bytes,
                });
                last_emit = Instant::now();
            }
        }
    }

    let avg_read_mb_s =
        (verified_total as f64 / (1024.0 * 1024.0)) / read_start.elapsed().as_secs_f64().max(0.001);

    let verified_ok_bytes = verified_total.saturating_sub(corrupted_bytes);
    Ok(VerifyReport {
        target_dir: target_dir.display().to_string(),
        total_tested_bytes: verified_total,
        verified_ok_bytes,
        corrupted_bytes,
        first_bad_offset,
        avg_write_mb_s,
        avg_read_mb_s,
        passed: corrupted_bytes == 0,
    })
}

fn read_full_or_eof(file: &mut File, mut buf: &mut [u8]) -> Result<usize> {
    let mut total = 0;
    while !buf.is_empty() {
        let n = file.read(buf)?;
        if n == 0 {
            break;
        }
        total += n;
        buf = &mut buf[n..];
    }
    Ok(total)
}

/// Generates a unique deterministic byte stream keyed by `(run_seed, global_offset)`.
/// Two different offsets never share the same 8-byte pattern, so wrapped fake flash is caught immediately.
pub fn fill_expected_block(buf: &mut [u8], run_seed: u64, global_offset: u64) {
    let mut word_idx = global_offset / 8;
    let mut offset_in_word = (global_offset % 8) as usize;
    let mut pos = 0usize;

    while pos < buf.len() {
        let word = splitmix64(run_seed ^ word_idx.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let bytes = word.to_le_bytes();
        let take = (8 - offset_in_word).min(buf.len() - pos);
        buf[pos..pos + take].copy_from_slice(&bytes[offset_in_word..offset_in_word + take]);
        pos += take;
        word_idx += 1;
        offset_in_word = 0;
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_genuine_storage_and_cleans_all_files() {
        let dir = std::env::temp_dir().join(format!("ds_verify_ok_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cancel = AtomicBool::new(false);
        let report = verify_flash_exact_bytes(&dir, 4 * 1024 * 1024, 1024 * 1024, &cancel, &mut |_| {})
            .unwrap();
        assert!(report.passed);
        assert_eq!(report.corrupted_bytes, 0);
        assert_eq!(report.verified_ok_bytes, 4 * 1024 * 1024);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_pattern_differs_across_offsets() {
        let mut a = [0u8; 64];
        let mut b = [0u8; 64];
        fill_expected_block(&mut a, 42, 0);
        fill_expected_block(&mut b, 42, 64);
        assert_ne!(a, b);
    }
}
