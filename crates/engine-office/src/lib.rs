use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use doc_core::{DocError, DocResult, DocumentFormat, DocumentMeta, SafeArchiveGuard};
use office2pdf::config::{ConvertOptions, XlsxUiScript};

/// Default disk cache ceiling for converted Office PDFs: 500 MiB.
pub const DEFAULT_OFFICE_DISK_CACHE_BYTES: u64 = 500 * 1024 * 1024;

/// Office-to-PDF conversion options controlled by user settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficeConvertConfig {
    pub include_hidden_slides: bool,
    pub xlsx_ui_script: String,
}

impl Default for OfficeConvertConfig {
    fn default() -> Self {
        Self {
            include_hidden_slides: false,
            xlsx_ui_script: "latin".to_owned(),
        }
    }
}

/// Bounded BLAKE3 disk cache converting DOCX/PPTX/XLSX to PDF via `office2pdf`
/// and extracting fallback/legacy text via `office_oxide`.
#[derive(Debug, Clone)]
pub struct OfficeEngine {
    cache_dir: PathBuf,
    max_cache_bytes: u64,
}

impl OfficeEngine {
    #[must_use]
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            max_cache_bytes: DEFAULT_OFFICE_DISK_CACHE_BYTES,
        }
    }

    #[must_use]
    pub fn with_max_cache_bytes(mut self, max_bytes: u64) -> Self {
        self.max_cache_bytes = max_bytes;
        self
    }

    /// Inspect an Office document after checking ZIP/OOXML security gates.
    pub fn inspect(&self, doc_id: &str, path: &Path) -> DocResult<DocumentMeta> {
        let format = DocumentFormat::from_path(path).ok_or_else(|| DocError::UnsupportedFormat {
            extension: path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_owned(),
        })?;

        if format.is_ooxml_archive() {
            SafeArchiveGuard::default().validate_path(path)?;
        }

        let file_size_bytes = fs::metadata(path)?.len();
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Document")
            .to_owned();

        let text_preview = self.extract_text_fallback(path).unwrap_or_default();
        let is_rtl_hint = text_preview
            .chars()
            .take(500)
            .any(|c| ('\u{0590}'..='\u{06FF}').contains(&c));

        Ok(DocumentMeta {
            id: doc_id.to_owned(),
            path: path.to_string_lossy().into_owned(),
            title,
            format,
            page_count: 1,
            sheet_names: Vec::new(),
            is_rtl_hint,
            file_size_bytes,
            page_dimensions: Vec::new(),
        })
    }

    /// Convert DOCX/PPTX/XLSX to a cached PDF file using default options.
    pub fn convert_to_cached_pdf(&self, path: &Path) -> DocResult<PathBuf> {
        self.convert_to_cached_pdf_with_options(path, &OfficeConvertConfig::default())
    }

    /// Convert DOCX/PPTX/XLSX to a cached PDF file keyed by `(BLAKE3 + size + mtime + options)`.
    pub fn convert_to_cached_pdf_with_options(
        &self,
        path: &Path,
        cfg: &OfficeConvertConfig,
    ) -> DocResult<PathBuf> {
        let format = DocumentFormat::from_path(path).ok_or_else(|| DocError::UnsupportedFormat {
            extension: path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_owned(),
        })?;

        if !format.is_ooxml_archive() {
            return Err(DocError::UnsupportedFormat {
                extension: format!("{format:?}"),
            });
        }

        SafeArchiveGuard::default().validate_path(path)?;
        fs::create_dir_all(&self.cache_dir)?;

        let cache_key = compute_cache_key(path, cfg)?;
        let cached_pdf = self.cache_dir.join(format!("{cache_key}.pdf"));
        if cached_pdf.is_file() {
            return Ok(cached_pdf);
        }

        let xlsx_ui_script = if cfg.xlsx_ui_script.eq_ignore_ascii_case("hangul") {
            XlsxUiScript::Hangul
        } else {
            XlsxUiScript::Latin
        };

        let options = ConvertOptions {
            xlsx_ui_script,
            include_hidden_slides: cfg.include_hidden_slides,
            ..Default::default()
        };

        let result = office2pdf::convert_with_options(path, &options).map_err(|err| {
            DocError::EngineFailure {
                detail: format!("office2pdf conversion failed: {err}"),
            }
        })?;

        doc_core::AtomicFileWriter::write_atomic(&cached_pdf, &result.pdf, false)?;
        self.prune_cache_if_needed()?;
        Ok(cached_pdf)
    }

    /// Extract plain text via `office_oxide` (supports DOCX/XLSX/PPTX and legacy DOC/XLS/PPT).
    pub fn extract_text_fallback(&self, path: &Path) -> DocResult<String> {
        let doc = office_oxide::Document::open(path).map_err(|err| {
            DocError::CorruptedDocument {
                detail: format!("office_oxide failed reading document: {err}"),
            }
        })?;
        Ok(doc.plain_text())
    }

    /// Clear all cached Office PDFs and return the total bytes freed.
    pub fn clear_cache(&self) -> DocResult<u64> {
        if !self.cache_dir.exists() {
            return Ok(0);
        }

        let mut freed: u64 = 0;
        for entry in fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_file() && fs::remove_file(entry.path()).is_ok() {
                freed = freed.saturating_add(meta.len());
            }
        }
        Ok(freed)
    }

    fn prune_cache_if_needed(&self) -> DocResult<()> {
        let mut files = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in fs::read_dir(&self.cache_dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_file() {
                let len = meta.len();
                let modified = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                total_bytes = total_bytes.saturating_add(len);
                files.push((entry.path(), len, modified));
            }
        }

        if total_bytes <= self.max_cache_bytes {
            return Ok(());
        }

        // Oldest modified files first (approximate LRU eviction).
        files.sort_by_key(|(_, _, modified)| *modified);
        for (path, len, _) in files {
            if total_bytes <= self.max_cache_bytes {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
        Ok(())
    }
}

fn compute_cache_key(path: &Path, cfg: &OfficeConvertConfig) -> DocResult<String> {
    let meta = fs::metadata(path)?;
    let size = meta.len();
    let mtime = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    let mut hasher = blake3::Hasher::new();
    let mut file = fs::File::open(path)?;
    std::io::copy(&mut file, &mut hasher)?;
    hasher.update(&size.to_le_bytes());
    hasher.update(&mtime.to_le_bytes());
    hasher.update(&[u8::from(cfg.include_hidden_slides)]);
    hasher.update(cfg.xlsx_ui_script.as_bytes());
    Ok(hasher.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_cache_key_changes_when_content_or_options_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_office_key_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let f = dir.join("sample.docx");
        fs::write(&f, b"v1")?;

        let cfg1 = OfficeConvertConfig::default();
        let cfg2 = OfficeConvertConfig {
            include_hidden_slides: true,
            xlsx_ui_script: "latin".to_owned(),
        };
        let k1 = compute_cache_key(&f, &cfg1)?;
        let k_opt = compute_cache_key(&f, &cfg2)?;
        assert_ne!(k1, k_opt);

        fs::write(&f, b"v2-longer")?;
        let k2 = compute_cache_key(&f, &cfg1)?;
        assert_ne!(k1, k2);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn clear_cache_removes_files_and_reports_freed_bytes() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = std::env::temp_dir().join(format!("pinpane_office_clr_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("a.pdf"), vec![0u8; 512])?;
        fs::write(dir.join("b.pdf"), vec![0u8; 256])?;

        let engine = OfficeEngine::new(dir.clone());
        let freed = engine.clear_cache()?;
        assert_eq!(freed, 768);
        assert_eq!(engine.clear_cache()?, 0);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
