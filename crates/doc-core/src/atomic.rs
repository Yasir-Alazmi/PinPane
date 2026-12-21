use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{DocError, DocResult};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

const FULL_HASH_CAP_BYTES: u64 = 16 * 1024 * 1024;
const SAMPLE_WINDOW_BYTES: usize = 64 * 1024;

/// Policy controlling `.bak` creation before replacing an existing file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupPolicy {
    Disabled,
    #[default]
    OriginalOnce,
    EverySave,
}

impl BackupPolicy {
    #[must_use]
    pub fn from_settings(enabled: bool, policy: &str) -> Self {
        if !enabled {
            return Self::Disabled;
        }
        match policy {
            "everySave" => Self::EverySave,
            _ => Self::OriginalOnce,
        }
    }
}

/// Fast external-modification detector combining file metadata with a bounded BLAKE3 digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileFingerprint {
    pub modified_ms: u64,
    pub modified_sub_nanos: u32,
    pub size_bytes: u64,
    pub blake3_hex: String,
}

impl FileFingerprint {
    /// Capture current file metadata and digest without reading huge multi-hundred-MB files into RAM.
    pub fn capture(path: &Path) -> DocResult<Self> {
        let meta = fs::metadata(path).map_err(|err| map_lock_error(err, path))?;
        let size_bytes = meta.len();
        let (modified_ms, modified_sub_nanos) = extract_mtime(&meta);
        let blake3_hex = compute_fast_digest(path, size_bytes)?;

        Ok(Self {
            modified_ms,
            modified_sub_nanos,
            size_bytes,
            blake3_hex,
        })
    }

    /// Returns `Ok(true)` if disk contents/metadata still match this baseline fingerprint.
    pub fn matches_disk(&self, path: &Path) -> DocResult<bool> {
        let current_meta = match fs::metadata(path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(map_lock_error(err, path)),
        };
        let (cur_ms, cur_ns) = extract_mtime(&current_meta);
        let cur_size = current_meta.len();

        if cur_ms == self.modified_ms
            && cur_ns == self.modified_sub_nanos
            && cur_size == self.size_bytes
        {
            return Ok(true);
        }

        if cur_size != self.size_bytes {
            return Ok(false);
        }

        let disk_digest = compute_fast_digest(path, cur_size)?;
        Ok(disk_digest == self.blake3_hex)
    }
}

fn extract_mtime(meta: &fs::Metadata) -> (u64, u32) {
    let Ok(mtime) = meta.modified() else {
        return (0, 0);
    };
    let Ok(since_epoch) = mtime.duration_since(UNIX_EPOCH) else {
        return (0, 0);
    };
    let ms = u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX);
    (ms, since_epoch.subsec_nanos() % 1_000_000)
}

fn compute_fast_digest(path: &Path, size_bytes: u64) -> DocResult<String> {
    let mut file = File::open(path).map_err(|err| map_lock_error(err, path))?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size_bytes.to_le_bytes());

    let mut buf = vec![0u8; SAMPLE_WINDOW_BYTES];
    if size_bytes <= FULL_HASH_CAP_BYTES {
        loop {
            let read = file.read(&mut buf).map_err(|err| map_lock_error(err, path))?;
            if read == 0 {
                break;
            }
            hasher.update(&buf[..read]);
        }
    } else {
        // Head + tail bounded sampling keeps multi-hundred-MB PDFs instantaneous.
        let head = file.read(&mut buf).map_err(|err| map_lock_error(err, path))?;
        hasher.update(&buf[..head]);
        if size_bytes > SAMPLE_WINDOW_BYTES as u64 {
            let tail_pos = size_bytes.saturating_sub(SAMPLE_WINDOW_BYTES as u64);
            file.seek(SeekFrom::Start(tail_pos))
                .map_err(|err| map_lock_error(err, path))?;
            let tail = file.read(&mut buf).map_err(|err| map_lock_error(err, path))?;
            hasher.update(&buf[..tail]);
        }
    }

    Ok(hasher.finalize().to_hex().to_string())
}

/// Crash-safe, atomic file writer preventing user document corruption on save.
#[derive(Debug, Clone, Copy, Default)]
pub struct AtomicFileWriter;

impl AtomicFileWriter {
    /// Atomically write `contents` to `target` via temp file -> `sync_all` -> rename.
    pub fn write_atomic(target: &Path, contents: &[u8], create_backup: bool) -> DocResult<()> {
        let policy = if create_backup {
            BackupPolicy::OriginalOnce
        } else {
            BackupPolicy::Disabled
        };
        let _ = Self::write_atomic_guarded(target, None, contents, policy, true)?;
        Ok(())
    }

    /// Atomically write `contents` after verifying `expected` baseline fingerprint on disk.
    pub fn write_atomic_guarded(
        target: &Path,
        expected: Option<&FileFingerprint>,
        contents: &[u8],
        backup_policy: BackupPolicy,
        force_overwrite: bool,
    ) -> DocResult<FileFingerprint> {
        Self::write_with_policy(target, expected, backup_policy, force_overwrite, |file| {
            file.write_all(contents)
        })
    }

    /// Atomically write using a closure; if the closure fails, the original file stays untouched.
    pub fn write_with<F>(target: &Path, create_backup: bool, writer_fn: F) -> DocResult<()>
    where
        F: FnOnce(&mut File) -> std::io::Result<()>,
    {
        let policy = if create_backup {
            BackupPolicy::OriginalOnce
        } else {
            BackupPolicy::Disabled
        };
        let _ = Self::write_with_policy(target, None, policy, true, writer_fn)?;
        Ok(())
    }

    /// Atomically write using a closure with conflict detection and configurable `.bak` policy.
    pub fn write_with_policy<F>(
        target: &Path,
        expected: Option<&FileFingerprint>,
        backup_policy: BackupPolicy,
        force_overwrite: bool,
        writer_fn: F,
    ) -> DocResult<FileFingerprint>
    where
        F: FnOnce(&mut File) -> std::io::Result<()>,
    {
        if !force_overwrite
            && let Some(baseline) = expected
            && target.exists()
            && !baseline.matches_disk(target)?
        {
            return Err(DocError::ExternalConflict {
                path: target.to_path_buf(),
            });
        }

        let parent = target.parent().unwrap_or_else(|| Path::new("."));
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }

        let tmp_path = temp_path_unique_for(target);
        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_path)
            .map_err(|err| map_lock_error(err, target))?;

        if let Err(err) = writer_fn(&mut tmp_file) {
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path);
            return Err(map_lock_error(err, target));
        }

        if let Err(err) = tmp_file.sync_all() {
            drop(tmp_file);
            let _ = fs::remove_file(&tmp_path);
            return Err(DocError::Io(err));
        }
        drop(tmp_file);

        if target.exists() {
            let bak_path = backup_path_for(target);
            match backup_policy {
                BackupPolicy::Disabled => {}
                BackupPolicy::OriginalOnce => {
                    if !bak_path.exists() {
                        fs::copy(target, &bak_path).map_err(|err| {
                            let _ = fs::remove_file(&tmp_path);
                            map_lock_error(err, target)
                        })?;
                    }
                }
                BackupPolicy::EverySave => {
                    fs::copy(target, &bak_path).map_err(|err| {
                        let _ = fs::remove_file(&tmp_path);
                        map_lock_error(err, target)
                    })?;
                }
            }
        }

        rename_with_transient_retry(&tmp_path, target).inspect_err(|_| {
            let _ = fs::remove_file(&tmp_path);
        })?;

        FileFingerprint::capture(target)
    }
}

fn rename_with_transient_retry(tmp_path: &Path, target: &Path) -> DocResult<()> {
    let mut attempt = 0u8;
    loop {
        match fs::rename(tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let mapped = map_lock_error(err, target);
                if matches!(mapped, DocError::FileLocked { .. }) && attempt < 2 {
                    attempt += 1;
                    std::thread::sleep(Duration::from_millis(25));
                    continue;
                }
                return Err(mapped);
            }
        }
    }
}

#[must_use]
pub fn temp_path_for(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".pinpane.tmp");
    PathBuf::from(os)
}

#[must_use]
pub fn temp_path_unique_for(target: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut os = target.as_os_str().to_os_string();
    os.push(format!(".{pid}.{seq}.pinpane.tmp"));
    PathBuf::from(os)
}

#[must_use]
pub fn backup_path_for(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

fn map_lock_error(err: std::io::Error, target: &Path) -> DocError {
    #[cfg(windows)]
    {
        // ERROR_SHARING_VIOLATION (32) or ERROR_LOCK_VIOLATION (33)
        if matches!(err.raw_os_error(), Some(32 | 33)) {
            return DocError::FileLocked {
                path: target.to_path_buf(),
            };
        }
    }
    if err.kind() == std::io::ErrorKind::PermissionDenied {
        return DocError::FileLocked {
            path: target.to_path_buf(),
        };
    }
    DocError::Io(err)
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    #[test]
    fn simulated_write_interruption_never_corrupts_original() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_atomic_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let target = dir.join("important.xlsx");
        fs::write(&target, b"ORIGINAL_DATA")?;

        let result = AtomicFileWriter::write_with(&target, true, |file| {
            file.write_all(b"PARTIAL")?;
            Err(std::io::Error::new(ErrorKind::Interrupted, "simulated crash"))
        });

        assert!(result.is_err());
        assert_eq!(fs::read(&target)?, b"ORIGINAL_DATA");
        assert!(!temp_path_for(&target).exists());
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn atomic_write_creates_backup_and_updates_target() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_atomic_ok_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let target = dir.join("notes.pdf");
        fs::write(&target, b"V1")?;

        AtomicFileWriter::write_atomic(&target, b"V2", true)?;
        assert_eq!(fs::read(&target)?, b"V2");
        assert_eq!(fs::read(backup_path_for(&target))?, b"V1");
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn guarded_write_detects_external_conflict_unless_forced() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_guard_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let target = dir.join("readme.md");
        fs::write(&target, b"initial")?;

        let baseline = FileFingerprint::capture(&target)?;
        fs::write(&target, b"changed externally!")?;

        let blocked = AtomicFileWriter::write_atomic_guarded(
            &target,
            Some(&baseline),
            b"my edit",
            BackupPolicy::OriginalOnce,
            false,
        );
        assert!(matches!(blocked, Err(DocError::ExternalConflict { .. })));

        let forced = AtomicFileWriter::write_atomic_guarded(
            &target,
            Some(&baseline),
            b"my forced edit",
            BackupPolicy::OriginalOnce,
            true,
        )?;
        assert_eq!(fs::read(&target)?, b"my forced edit");
        assert!(forced.matches_disk(&target)?);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
