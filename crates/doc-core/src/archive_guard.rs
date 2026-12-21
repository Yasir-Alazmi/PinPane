use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::{Component, Path};

use zip::ZipArchive;

use crate::error::{DocError, DocResult};

/// Security thresholds enforced on untrusted ZIP/OOXML packages.
#[derive(Debug, Clone, Copy)]
pub struct ArchivePolicy {
    pub max_total_uncompressed_bytes: u64,
    pub max_entry_uncompressed_bytes: u64,
    pub max_entries: usize,
    pub max_compression_ratio: f64,
    pub ratio_check_min_uncompressed_bytes: u64,
}

impl Default for ArchivePolicy {
    fn default() -> Self {
        Self {
            max_total_uncompressed_bytes: 256 * 1024 * 1024,
            max_entry_uncompressed_bytes: 64 * 1024 * 1024,
            max_entries: 20_000,
            max_compression_ratio: 200.0,
            ratio_check_min_uncompressed_bytes: 1024 * 1024,
        }
    }
}

/// Summary returned after validating an untrusted ZIP/OOXML container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArchiveSummary {
    pub entry_count: usize,
    pub total_compressed_bytes: u64,
    pub total_uncompressed_bytes: u64,
}

/// Gatekeeper validating ZIP/OOXML files against Zip Bombs, symlinks, and path traversal.
#[derive(Debug, Clone, Copy, Default)]
pub struct SafeArchiveGuard {
    policy: ArchivePolicy,
}

impl SafeArchiveGuard {
    #[must_use]
    pub const fn new(policy: ArchivePolicy) -> Self {
        Self { policy }
    }

    /// Validate a file path on disk by streaming and metering every entry.
    pub fn validate_path(&self, path: &Path) -> DocResult<ArchiveSummary> {
        let file = File::open(path)?;
        self.validate_reader(file)
    }

    /// Validate any seekable ZIP stream against traversal, symlinks, and decompression bombs.
    pub fn validate_reader<R: Read + Seek>(&self, reader: R) -> DocResult<ArchiveSummary> {
        let mut archive = ZipArchive::new(reader).map_err(|err| DocError::CorruptedDocument {
            detail: format!("invalid zip archive: {err}"),
        })?;

        let entry_count = archive.len();
        if entry_count > self.policy.max_entries {
            return Err(DocError::ArchiveBomb {
                reason: format!(
                    "entry count {entry_count} exceeds limit {}",
                    self.policy.max_entries
                ),
            });
        }

        let mut total_compressed_bytes: u64 = 0;
        let mut total_uncompressed_bytes: u64 = 0;

        for idx in 0..entry_count {
            let mut entry = archive
                .by_index(idx)
                .map_err(|err| DocError::CorruptedDocument {
                    detail: format!("failed reading archive entry #{idx}: {err}"),
                })?;

            let entry_name = entry
                .name()
                .map_err(|err| DocError::CorruptedDocument {
                    detail: format!("invalid entry filename #{idx}: {err}"),
                })?
                .into_owned();
            validate_entry_name(&entry_name)?;

            if let Some(mode) = entry.unix_mode()
                && (mode & 0o170_000) == 0o120_000
            {
                return Err(DocError::SymlinkEntry { entry: entry_name });
            }

            let declared_uncompressed = entry.size();
            if declared_uncompressed > self.policy.max_entry_uncompressed_bytes {
                return Err(DocError::ArchiveBomb {
                    reason: format!(
                        "entry '{entry_name}' declared size {declared_uncompressed} B exceeds limit {} B",
                        self.policy.max_entry_uncompressed_bytes
                    ),
                });
            }

            let compressed_size = entry.compressed_size();
            total_compressed_bytes = total_compressed_bytes.saturating_add(compressed_size);

            // Stream actual inflated bytes with a hard +1 sentinel so spoofed headers cannot bypass limits.
            let read_cap = self
                .policy
                .max_entry_uncompressed_bytes
                .saturating_add(1);
            let mut bounded = (&mut entry).take(read_cap);
            let actual_uncompressed = io::copy(&mut bounded, &mut io::sink())?;

            if actual_uncompressed > self.policy.max_entry_uncompressed_bytes {
                return Err(DocError::ArchiveBomb {
                    reason: format!(
                        "entry '{entry_name}' inflated past {} B limit",
                        self.policy.max_entry_uncompressed_bytes
                    ),
                });
            }

            total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(actual_uncompressed);
            if total_uncompressed_bytes > self.policy.max_total_uncompressed_bytes {
                return Err(DocError::ArchiveBomb {
                    reason: format!(
                        "total inflated size {total_uncompressed_bytes} B exceeds {} B limit",
                        self.policy.max_total_uncompressed_bytes
                    ),
                });
            }

            if actual_uncompressed >= self.policy.ratio_check_min_uncompressed_bytes {
                let denom = compressed_size.max(1) as f64;
                let ratio = (actual_uncompressed as f64) / denom;
                if ratio > self.policy.max_compression_ratio {
                    return Err(DocError::ArchiveBomb {
                        reason: format!(
                            "entry '{entry_name}' compression ratio {ratio:.1}:1 exceeds {:.1}:1",
                            self.policy.max_compression_ratio
                        ),
                    });
                }
            }
        }

        Ok(ArchiveSummary {
            entry_count,
            total_compressed_bytes,
            total_uncompressed_bytes,
        })
    }
}

/// Reject absolute paths, drive prefixes, NUL bytes, and parent-directory segments (`..`).
pub fn validate_entry_name(name: &str) -> DocResult<()> {
    if name.is_empty() || name.contains('\0') {
        return Err(DocError::PathTraversal {
            entry: name.to_owned(),
        });
    }

    if name.starts_with('/') || name.starts_with('\\') {
        return Err(DocError::PathTraversal {
            entry: name.to_owned(),
        });
    }

    // Reject Windows drive-letter prefixes such as `C:\...` or `C:/...` on all OSes.
    let bytes = name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(DocError::PathTraversal {
            entry: name.to_owned(),
        });
    }

    // Normalize backslashes before component inspection so `..\evil` is caught on Unix too.
    let normalized = name.replace('\\', "/");
    for seg in normalized.split('/') {
        if seg == ".." {
            return Err(DocError::PathTraversal {
                entry: name.to_owned(),
            });
        }
    }

    for component in Path::new(&normalized).components() {
        if matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(DocError::PathTraversal {
                entry: name.to_owned(),
            });
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    fn build_zip(
        entries: &[(&str, &[u8], Option<u32>, CompressionMethod)],
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            for (name, content, unix_mode, method) in entries {
                let mut opts = SimpleFileOptions::default().compression_method(*method);
                if let Some(mode) = unix_mode {
                    opts = opts.unix_permissions(*mode);
                }
                writer.start_file(*name, opts)?;
                writer.write_all(content)?;
            }
            writer.finish()?;
        }
        Ok(cursor.into_inner())
    }

    #[test]
    fn accepts_valid_ooxml_like_archive() -> Result<(), Box<dyn std::error::Error>> {
        let bytes = build_zip(&[
            ("[Content_Types].xml", b"<Types/>", None, CompressionMethod::Deflated),
            ("word/document.xml", b"<w:document/>", None, CompressionMethod::Deflated),
        ])?;
        let summary = SafeArchiveGuard::default().validate_reader(Cursor::new(bytes))?;
        assert_eq!(summary.entry_count, 2);
        assert_eq!(summary.total_uncompressed_bytes, 21);
        Ok(())
    }

    #[test]
    fn rejects_zip_bomb_exceeding_total_limit() -> Result<(), Box<dyn std::error::Error>> {
        let payload = vec![b'A'; 4 * 1024 * 1024];
        let bytes = build_zip(&[(
            "xl/sharedStrings.xml",
            &payload,
            None,
            CompressionMethod::Deflated,
        )])?;

        let guard = SafeArchiveGuard::new(ArchivePolicy {
            max_total_uncompressed_bytes: 512 * 1024,
            max_entry_uncompressed_bytes: 512 * 1024,
            ..ArchivePolicy::default()
        });

        let result = guard.validate_reader(Cursor::new(bytes));
        assert!(matches!(result, Err(DocError::ArchiveBomb { .. })));
        Ok(())
    }

    #[test]
    fn rejects_zip_bomb_high_compression_ratio() -> Result<(), Box<dyn std::error::Error>> {
        let payload = vec![0u8; 2 * 1024 * 1024];
        let bytes = build_zip(&[("payload.bin", &payload, None, CompressionMethod::Deflated)])?;

        let guard = SafeArchiveGuard::new(ArchivePolicy {
            max_total_uncompressed_bytes: 64 * 1024 * 1024,
            max_entry_uncompressed_bytes: 64 * 1024 * 1024,
            max_compression_ratio: 100.0,
            ratio_check_min_uncompressed_bytes: 1024 * 1024,
            ..ArchivePolicy::default()
        });

        let result = guard.validate_reader(Cursor::new(bytes));
        assert!(matches!(result, Err(DocError::ArchiveBomb { .. })));
        Ok(())
    }

    #[test]
    fn rejects_path_traversal_variants() -> Result<(), Box<dyn std::error::Error>> {
        for bad_name in [
            "../../etc/passwd",
            "word\\..\\..\\evil.xml",
            "/etc/shadow",
            "C:\\Windows\\System32\\cmd.exe",
        ] {
            let bytes = build_zip(&[(bad_name, b"x", None, CompressionMethod::Stored)])?;
            let result = SafeArchiveGuard::default().validate_reader(Cursor::new(bytes));
            assert!(
                matches!(result, Err(DocError::PathTraversal { .. })),
                "expected PathTraversal for {bad_name}"
            );
        }
        Ok(())
    }

    #[test]
    fn rejects_symlink_entry() -> Result<(), Box<dyn std::error::Error>> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut cursor);
            writer.add_symlink(
                "word/link",
                "/etc/passwd",
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )?;
            writer.finish()?;
        }
        let bytes = cursor.into_inner();
        let result = SafeArchiveGuard::default().validate_reader(Cursor::new(bytes));
        assert!(matches!(result, Err(DocError::SymlinkEntry { .. })));
        Ok(())
    }
}
