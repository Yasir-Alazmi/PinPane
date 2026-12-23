#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use doc_core::{DocResult, FileFingerprint};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Shared protocol version between Core PackManager and external sidecar binaries.
pub const PROTOCOL_VERSION: u32 = 1;

/// Built-in / on-demand / upcoming pack identifiers matching frontend & manifest contracts.
pub const TEXT_EDITOR_PACK_ID: &str = "text-editor";
pub const OFFICE_PACK_ID: &str = "office-engine";
pub const PDF_STUDIO_PACK_ID: &str = "pdf-studio";
pub const SHEET_EDITOR_PACK_ID: &str = "sheet-editor";
pub const IMAGE_STUDIO_PACK_ID: &str = "image-studio";
pub const FORMAT_CONVERTER_PACK_ID: &str = "format-converter";

#[derive(Debug, Error)]
pub enum PackSdkError {
    #[error("I/O error while processing pack data: {0}")]
    Io(#[from] std::io::Error),
    #[error("SHA-256 verification failed: expected {expected}, actual {actual}")]
    Sha256Mismatch { expected: String, actual: String },
    #[error("Invalid SHA-256 digest format: {0}")]
    InvalidDigest(String),
}

/// Office-to-PDF conversion options shared between Core cache lookup and `pack-office`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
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

/// Compute the deterministic cache key `(BLAKE3(content) + size + mtime + options)` for an Office file.
pub fn office_cache_key_for_path(path: &Path, cfg: &OfficeConvertConfig) -> DocResult<String> {
    let meta = fs::metadata(path)?;
    let size = meta.len();
    let mtime = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    let mut hasher = blake3::Hasher::new();
    let mut file = File::open(path)?;
    std::io::copy(&mut file, &mut hasher)?;
    hasher.update(&size.to_le_bytes());
    hasher.update(&mtime.to_le_bytes());
    hasher.update(&[u8::from(cfg.include_hidden_slides)]);
    hasher.update(cfg.xlsx_ui_script.as_bytes());
    Ok(hasher.finalize().to_hex().to_string())
}

/// Expected on-disk cached PDF path inside `cache_dir` for `cache_key`.
#[must_use]
pub fn office_cached_pdf_path(cache_dir: &Path, cache_key: &str) -> PathBuf {
    cache_dir.join(format!("{cache_key}.pdf"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackKind {
    SidecarBinary,
    BuiltinLazy,
    ComingSoon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackRuntimeState {
    NotInstalled,
    Downloading,
    InstalledIdle,
    Running,
    Disabled,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackStatusInfo {
    pub id: String,
    pub kind: PackKind,
    pub version: Option<String>,
    pub remote_version: Option<String>,
    pub installed: bool,
    pub enabled: bool,
    pub state: PackRuntimeState,
    pub pid: Option<u32>,
    pub installed_bytes: u64,
    pub download_bytes: Option<u64>,
    pub supported_extensions: Vec<String>,
    pub capabilities: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PackProgressPhase {
    Downloading,
    Verifying,
    Extracting,
    Ready,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackProgressEvent {
    pub pack_id: String,
    pub phase: PackProgressPhase,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePackArtifact {
    pub url: String,
    pub sha256: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub binary_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePackEntry {
    pub id: String,
    pub version: String,
    pub protocol_version: u32,
    #[serde(default)]
    pub supported_extensions: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    pub platforms: BTreeMap<String, RemotePackArtifact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PacksManifest {
    pub schema_version: u32,
    pub generated_at: String,
    pub packs: Vec<RemotePackEntry>,
}

impl PacksManifest {
    #[must_use]
    pub fn find_pack(&self, pack_id: &str) -> Option<&RemotePackEntry> {
        self.packs.iter().find(|p| p.id == pack_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackHandshake {
    pub pack_id: String,
    pub pack_version: String,
    pub protocol_version: u32,
    pub capabilities: Vec<String>,
    pub supported_extensions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfAnnotationKind {
    Highlight,
    Underline,
    StrikeOut,
    FreeText,
    Note,
    Rect,
    Ellipse,
    Line,
    Ink,
    Image,
    Redact,
}

/// Normalized top-left page coordinate (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAnnotation {
    pub id: String,
    pub page_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orig_page_index: Option<usize>,
    pub kind: PdfAnnotationKind,
    pub color: String,
    pub opacity: f64,
    pub stroke_width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f64; 4]>,
    #[serde(default)]
    pub points: Vec<PdfPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp_png_base64: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow_end: Option<bool>,
}

/// True in-place replacement or deletion of an existing PDF digital text block or OCR line.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfTextReplacement {
    pub id: String,
    /// Final post-page-ops 0-based page index.
    pub page_index: usize,
    /// Original pre-page-ops 0-based page index.
    pub orig_page_index: usize,
    /// Original normalized top-left bounding box `[x, y, w, h]`.
    pub orig_rect: [f64; 4],
    /// Target normalized top-left bounding box `[x, y, w, h]` (may be moved/resized).
    pub new_rect: [f64; 4],
    /// Original PDFium top-level object indices (kept for protocol compatibility).
    #[serde(default)]
    pub remove_object_indices: Vec<usize>,
    /// Paint an opaque cover over `orig_rect` (used for scanned OCR lines or fallback).
    #[serde(default)]
    pub paint_cover: bool,
    /// Hex RGB color for `orig_rect` cover patch (sampled from page background).
    #[serde(default)]
    pub cover_color: String,
    /// Replacement Unicode text (empty string means delete the original block).
    pub new_text: String,
    /// Optional PNG fallback when vector system fonts are unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendered_png_base64: Option<String>,
    /// Nominal font size in PDF points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size_pt: Option<f64>,
    /// Exact original PDF user-space bounding box `[left, bottom, right, top]` in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orig_pdf_rect: Option<[f64; 4]>,
    /// Exact original PDF baseline Y coordinate in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_y_pt: Option<f64>,
    /// Exact original PDF left X coordinate in points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_x_pt: Option<f64>,
    /// Exact original PDF right X coordinate in points (for exact RTL right-edge anchoring).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right_x_pt: Option<f64>,
    /// Subset-stripped original PDF font name (e.g. `NimbusRomNo9L-Medi`, `SegoeUI-Bold`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orig_font_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f64>,
    /// False = anchor to exact original baseline `(origin_x_pt / right_x_pt, baseline_y_pt)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_or_resized: Option<bool>,
}

/// Invisible searchable Unicode text line burned into a scanned PDF page (`3 Tr`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSearchableOcrLine {
    pub page_index: usize,
    pub rect: [f64; 4],
    pub text: String,
    pub font_size_pt: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PdfPageOp {
    Rotate {
        page_index: usize,
        delta_deg: i32,
    },
    Delete {
        page_index: usize,
    },
    Reorder {
        order: Vec<usize>,
    },
    MergeFile {
        source_path: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insert_at: Option<usize>,
    },
    Duplicate {
        page_index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insert_at: Option<usize>,
    },
    InsertBlank {
        insert_at: usize,
        width_pt: f64,
        height_pt: f64,
    },
}

/// Document-wide vector TrueType watermark burned into target page content streams.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfWatermarkSpec {
    pub text: String,
    pub font_size_pt: f64,
    pub color: String,
    pub opacity: f64,
    /// Visual clockwise angle in degrees (`-45` = `/` diagonal, `0` = horizontal, `45` = `\`).
    pub angle_deg: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Empty = apply to all pages; otherwise 0-based final page indices.
    #[serde(default)]
    pub page_indices: Vec<usize>,
}

/// Document-wide vector TrueType header/footer & page numbering spec (`{page}`, `{total}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfHeaderFooterSpec {
    #[serde(default)]
    pub header_left: String,
    #[serde(default)]
    pub header_center: String,
    #[serde(default)]
    pub header_right: String,
    #[serde(default)]
    pub footer_left: String,
    #[serde(default)]
    pub footer_center: String,
    #[serde(default)]
    pub footer_right: String,
    pub font_size_pt: f64,
    pub color: String,
    pub margin_pt: f64,
    pub start_page_number: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// Empty = apply to all pages; otherwise 0-based final page indices.
    #[serde(default)]
    pub page_indices: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfAnnotRemoval {
    pub page_index: usize,
    pub annot_index: usize,
}

/// Interactive AcroForm field update applied by `pinpane-pack-pdf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFormFieldUpdate {
    pub page_index: usize,
    pub annot_index: usize,
    pub field_name: String,
    /// Text/choice string, `"true"`/`"false"` for checkbox, or on-state name / `""` for radio.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfEditPlan {
    pub source_path: PathBuf,
    pub target_path: PathBuf,
    #[serde(default)]
    pub page_ops: Vec<PdfPageOp>,
    #[serde(default)]
    pub annotations: Vec<PdfAnnotation>,
    #[serde(default)]
    pub remove_annot_indices: Vec<PdfAnnotRemoval>,
    #[serde(default)]
    pub text_replacements: Vec<PdfTextReplacement>,
    #[serde(default)]
    pub ocr_text_layers: Vec<PdfSearchableOcrLine>,
    #[serde(default)]
    pub form_field_updates: Vec<PdfFormFieldUpdate>,
    #[serde(default)]
    pub flatten_forms: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watermark: Option<PdfWatermarkSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_footer: Option<PdfHeaderFooterSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_baseline: Option<FileFingerprint>,
    #[serde(default)]
    pub create_backup: bool,
    #[serde(default)]
    pub backup_policy: String,
    #[serde(default)]
    pub force_overwrite: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfApplyStatus {
    Saved,
    ExternalConflict,
    ReadOnly,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfApplyResult {
    pub status: PdfApplyStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<FileFingerprint>,
    #[serde(default)]
    pub backup_created: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfCompressPreset {
    Lossless,
    Balanced,
    Compact,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfCompressResult {
    pub status: PdfApplyStatus,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub saved_bytes: u64,
    pub recompressed_images: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<FileFingerprint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "camelCase")]
pub enum PackMethod {
    Handshake,
    OfficeInspect {
        #[serde(rename = "docId")]
        doc_id: String,
        path: PathBuf,
    },
    OfficeConvertToPdf {
        path: PathBuf,
        #[serde(rename = "cacheDir")]
        cache_dir: PathBuf,
        config: OfficeConvertConfig,
    },
    OfficeExtractText {
        path: PathBuf,
    },
    PdfApplyEdits {
        plan: Box<PdfEditPlan>,
    },
    PdfExtractPages {
        #[serde(rename = "sourcePath")]
        source_path: PathBuf,
        #[serde(rename = "targetPath")]
        target_path: PathBuf,
        #[serde(rename = "pageIndices")]
        page_indices: Vec<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    PdfCompress {
        #[serde(rename = "sourcePath")]
        source_path: PathBuf,
        #[serde(rename = "targetPath")]
        target_path: PathBuf,
        preset: PdfCompressPreset,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        password: Option<String>,
    },
    PdfProtect {
        #[serde(rename = "sourcePath")]
        source_path: PathBuf,
        #[serde(rename = "targetPath")]
        target_path: PathBuf,
        #[serde(rename = "currentPassword", default, skip_serializing_if = "Option::is_none")]
        current_password: Option<String>,
        #[serde(rename = "userPassword")]
        user_password: String,
        #[serde(rename = "ownerPassword", default, skip_serializing_if = "Option::is_none")]
        owner_password: Option<String>,
        #[serde(rename = "allowPrint")]
        allow_print: bool,
        #[serde(rename = "allowCopy")]
        allow_copy: bool,
        #[serde(rename = "allowModify")]
        allow_modify: bool,
    },
    PdfUnlock {
        #[serde(rename = "sourcePath")]
        source_path: PathBuf,
        #[serde(rename = "targetPath")]
        target_path: PathBuf,
        password: String,
    },
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRequest {
    pub id: u64,
    #[serde(flatten)]
    pub method: PackMethod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeConvertResult {
    pub pdf_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeExtractTextResult {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRpcError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PackRpcError>,
}

impl PackResponse {
    #[must_use]
    pub fn success(id: u64, result: serde_json::Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    #[must_use]
    pub fn err(id: u64, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(PackRpcError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// Platform target key matching PinPane release manifest naming (`windows-x86_64`, `darwin-aarch64`, etc.).
#[must_use]
pub const fn current_platform_key() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "darwin-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-aarch64"
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        "unknown"
    }
}

/// Compute lowercase SHA-256 hex digest of a file on disk using streaming 64 KiB reads.
pub fn compute_sha256_hex(file_path: &Path) -> Result<String, PackSdkError> {
    let mut file = File::open(file_path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let read = file.read(&mut buf)?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Verify a file's SHA-256 digest matches `expected_hex` (case-insensitive 64 hex chars).
pub fn verify_sha256_hex(file_path: &Path, expected_hex: &str) -> Result<String, PackSdkError> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(PackSdkError::InvalidDigest(expected_hex.to_owned()));
    }
    let actual = compute_sha256_hex(file_path)?;
    if actual != expected {
        return Err(PackSdkError::Sha256Mismatch { expected, actual });
    }
    Ok(actual)
}

/// Resolve platform binary filename for a pack executable base name.
#[must_use]
pub fn platform_binary_name(base_name: &str) -> String {
    #[cfg(windows)]
    {
        if base_name.ends_with(".exe") {
            base_name.to_owned()
        } else {
            format!("{base_name}.exe")
        }
    }
    #[cfg(not(windows))]
    {
        base_name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_cache_key_changes_when_content_or_options_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_packsdk_key_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let f = dir.join("sample.docx");
        fs::write(&f, b"v1")?;

        let cfg1 = OfficeConvertConfig::default();
        let cfg2 = OfficeConvertConfig {
            include_hidden_slides: true,
            xlsx_ui_script: "latin".to_owned(),
        };
        let k1 = office_cache_key_for_path(&f, &cfg1)?;
        let k_opt = office_cache_key_for_path(&f, &cfg2)?;
        assert_ne!(k1, k_opt);

        fs::write(&f, b"v2-longer")?;
        let k2 = office_cache_key_for_path(&f, &cfg1)?;
        assert_ne!(k1, k2);
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn verify_sha256_hex_accepts_match_and_rejects_mismatch()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_packsdk_sha_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let f = dir.join("payload.bin");
        fs::write(&f, b"pinpane-pack-test")?;

        let expected = compute_sha256_hex(&f)?;
        assert_eq!(verify_sha256_hex(&f, &expected.to_ascii_uppercase())?, expected);

        let bad = "0".repeat(64);
        assert!(matches!(
            verify_sha256_hex(&f, &bad),
            Err(PackSdkError::Sha256Mismatch { .. })
        ));
        assert!(matches!(
            verify_sha256_hex(&f, "not-a-sha"),
            Err(PackSdkError::InvalidDigest(_))
        ));

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn pack_rpc_roundtrip_serializes_cleanly() -> Result<(), Box<dyn std::error::Error>> {
        let req = PackRequest {
            id: 7,
            method: PackMethod::OfficeConvertToPdf {
                path: PathBuf::from("deck.pptx"),
                cache_dir: PathBuf::from("cache"),
                config: OfficeConvertConfig {
                    include_hidden_slides: true,
                    xlsx_ui_script: "hangul".to_owned(),
                },
            },
        };
        let encoded = serde_json::to_string(&req)?;
        let decoded: PackRequest = serde_json::from_str(&encoded)?;
        assert_eq!(decoded, req);
        assert!(encoded.contains("\"method\":\"officeConvertToPdf\""));

        let resp = PackResponse::success(7, serde_json::json!({ "pdfPath": "cache/abc.pdf" }));
        let resp_json = serde_json::to_string(&resp)?;
        let resp_dec: PackResponse = serde_json::from_str(&resp_json)?;
        assert_eq!(resp_dec, resp);
        Ok(())
    }

    #[test]
    fn current_platform_key_is_known() {
        assert_ne!(current_platform_key(), "unknown");
    }

    /// Locks the exact JSON shape emitted by `.github/workflows/release.yml` (`publish-release`).
    #[test]
    fn packs_manifest_parses_release_workflow_shape() -> Result<(), Box<dyn std::error::Error>> {
        let raw = r#"{
          "schemaVersion": 1,
          "generatedAt": "2026-12-21T00:00:00.000Z",
          "packs": [{
            "id": "office-engine",
            "version": "0.3.0",
            "protocolVersion": 1,
            "supportedExtensions": ["docx", "pptx", "doc", "ppt"],
            "capabilities": ["inspect", "convertToPdf", "extractText"],
            "platforms": {
              "windows-x86_64": {
                "url": "https://example.invalid/pinpane-pack-office-0.3.0-windows-x86_64.zip",
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "downloadBytes": 8,
                "installedBytes": 123,
                "binaryName": "pinpane-pack-office.exe"
              }
            }
          }]
        }"#;
        let manifest: PacksManifest = serde_json::from_str(raw)?;
        assert_eq!(manifest.schema_version, 1);
        let entry = manifest
            .find_pack(OFFICE_PACK_ID)
            .ok_or("office-engine entry missing")?;
        assert_eq!(entry.protocol_version, PROTOCOL_VERSION);
        let artifact = entry
            .platforms
            .get("windows-x86_64")
            .ok_or("windows-x86_64 artifact missing")?;
        assert_eq!(artifact.download_bytes, 8);
        assert_eq!(artifact.installed_bytes, 123);
        assert_eq!(artifact.binary_name, "pinpane-pack-office.exe");
        Ok(())
    }

    #[test]
    fn pdf_studio_dtos_roundtrip_camel_case() -> Result<(), Box<dyn std::error::Error>> {
        let plan = PdfEditPlan {
            source_path: PathBuf::from("in.pdf"),
            target_path: PathBuf::from("out.pdf"),
            page_ops: vec![
                PdfPageOp::Rotate {
                    page_index: 0,
                    delta_deg: 90,
                },
                PdfPageOp::Delete { page_index: 2 },
                PdfPageOp::Reorder {
                    order: vec![1, 0],
                },
                PdfPageOp::MergeFile {
                    source_path: PathBuf::from("extra.pdf"),
                    insert_at: Some(1),
                },
                PdfPageOp::Duplicate {
                    page_index: 0,
                    insert_at: Some(2),
                },
                PdfPageOp::InsertBlank {
                    insert_at: 1,
                    width_pt: 595.28,
                    height_pt: 841.89,
                },
            ],
            annotations: vec![
                PdfAnnotation {
                    id: "a1".to_owned(),
                    page_index: 0,
                    orig_page_index: Some(0),
                    kind: PdfAnnotationKind::Highlight,
                    color: "#fde047".to_owned(),
                    opacity: 0.35,
                    stroke_width: 2.0,
                    rect: Some([0.1, 0.2, 0.4, 0.05]),
                    points: Vec::new(),
                    text: None,
                    font_size: None,
                    stamp_png_base64: None,
                    fill_color: None,
                    border_color: None,
                    font_family: None,
                    bold: None,
                    italic: None,
                    underline: None,
                    strikethrough: None,
                    align: None,
                    direction: None,
                    line_height: None,
                    arrow_end: None,
                },
                PdfAnnotation {
                    id: "a2".to_owned(),
                    page_index: 0,
                    orig_page_index: Some(0),
                    kind: PdfAnnotationKind::FreeText,
                    color: "#111827".to_owned(),
                    opacity: 1.0,
                    stroke_width: 1.0,
                    rect: Some([0.2, 0.3, 0.3, 0.1]),
                    points: Vec::new(),
                    text: Some("مرحبا".to_owned()),
                    font_size: Some(16.0),
                    stamp_png_base64: Some("AAAA".to_owned()),
                    fill_color: Some("#ffffff".to_owned()),
                    border_color: Some("#2563eb".to_owned()),
                    font_family: Some("IBM Plex Sans Arabic".to_owned()),
                    bold: Some(true),
                    italic: Some(false),
                    underline: Some(true),
                    strikethrough: Some(false),
                    align: Some("right".to_owned()),
                    direction: Some("rtl".to_owned()),
                    line_height: Some(1.35),
                    arrow_end: None,
                },
                PdfAnnotation {
                    id: "a3".to_owned(),
                    page_index: 0,
                    orig_page_index: Some(0),
                    kind: PdfAnnotationKind::Line,
                    color: "#ef4444".to_owned(),
                    opacity: 1.0,
                    stroke_width: 3.0,
                    rect: None,
                    points: vec![PdfPoint { x: 0.1, y: 0.1 }, PdfPoint { x: 0.5, y: 0.4 }],
                    text: None,
                    font_size: None,
                    stamp_png_base64: None,
                    fill_color: None,
                    border_color: None,
                    font_family: None,
                    bold: None,
                    italic: None,
                    underline: None,
                    strikethrough: None,
                    align: None,
                    direction: None,
                    line_height: None,
                    arrow_end: Some(true),
                },
            ],
            remove_annot_indices: vec![PdfAnnotRemoval {
                page_index: 0,
                annot_index: 2,
            }],
            text_replacements: vec![PdfTextReplacement {
                id: "tr-1".to_owned(),
                page_index: 0,
                orig_page_index: 0,
                orig_rect: [0.1, 0.1, 0.4, 0.04],
                new_rect: [0.1, 0.1, 0.42, 0.045],
                remove_object_indices: vec![3, 4],
                paint_cover: false,
                cover_color: "#ffffff".to_owned(),
                new_text: "نص محرر".to_owned(),
                rendered_png_base64: None,
                font_size_pt: Some(14.0),
                orig_pdf_rect: Some([72.0, 700.0, 320.0, 720.0]),
                baseline_y_pt: Some(704.0),
                origin_x_pt: Some(72.0),
                right_x_pt: Some(320.0),
                orig_font_name: Some("SegoeUI-Bold".to_owned()),
                font_family: Some("Segoe UI".to_owned()),
                bold: Some(true),
                italic: Some(false),
                underline: Some(false),
                strikethrough: Some(false),
                color: Some("#111827".to_owned()),
                fill_color: None,
                align: Some("right".to_owned()),
                direction: Some("rtl".to_owned()),
                line_height: Some(1.25),
                opacity: Some(1.0),
                moved_or_resized: Some(false),
            }],
            ocr_text_layers: vec![PdfSearchableOcrLine {
                page_index: 0,
                rect: [0.1, 0.5, 0.5, 0.04],
                text: "سطر OCR قابل للبحث".to_owned(),
                font_size_pt: 12.0,
            }],
            form_field_updates: vec![PdfFormFieldUpdate {
                page_index: 0,
                annot_index: 0,
                field_name: "fullName".to_owned(),
                value: "ياسر".to_owned(),
            }],
            flatten_forms: true,
            watermark: Some(PdfWatermarkSpec {
                text: "سري — CONFIDENTIAL".to_owned(),
                font_size_pt: 56.0,
                color: "#dc2626".to_owned(),
                opacity: 0.25,
                angle_deg: -45.0,
                font_family: Some("Segoe UI".to_owned()),
                page_indices: vec![],
            }),
            header_footer: Some(PdfHeaderFooterSpec {
                header_left: String::new(),
                header_center: "PinPane Report".to_owned(),
                header_right: String::new(),
                footer_left: String::new(),
                footer_center: "صفحة {page} من {total}".to_owned(),
                footer_right: String::new(),
                font_size_pt: 10.0,
                color: "#475569".to_owned(),
                margin_pt: 24.0,
                start_page_number: 1,
                font_family: None,
                page_indices: vec![],
            }),
            source_password: Some("open-pw".to_owned()),
            expected_baseline: None,
            create_backup: true,
            backup_policy: "original_once".to_owned(),
            force_overwrite: false,
        };

        let req = PackRequest {
            id: 42,
            method: PackMethod::PdfApplyEdits {
                plan: Box::new(plan.clone()),
            },
        };
        let json = serde_json::to_string(&req)?;
        assert!(json.contains("\"method\":\"pdfApplyEdits\""));
        assert!(json.contains("\"op\":\"rotate\""));
        assert!(json.contains("\"pageIndex\":0"));
        assert!(json.contains("\"deltaDeg\":90"));
        assert!(json.contains("\"op\":\"mergeFile\""));
        assert!(json.contains("\"insertAt\":1"));
        assert!(json.contains("\"kind\":\"freeText\""));
        assert!(json.contains("\"stampPngBase64\":\"AAAA\""));
        assert!(json.contains("\"textReplacements\":["));
        assert!(json.contains("\"removeAnnotIndices\":["));
        assert!(json.contains("\"ocrTextLayers\":["));
        assert!(json.contains("\"formFieldUpdates\":["));
        assert!(json.contains("\"flattenForms\":true"));
        assert!(json.contains("\"op\":\"duplicate\""));
        assert!(json.contains("\"op\":\"insertBlank\""));
        assert!(json.contains("\"watermark\":{"));
        assert!(json.contains("\"headerFooter\":{"));

        let decoded: PackRequest = serde_json::from_str(&json)?;
        assert_eq!(decoded, req);

        let extract_req = PackRequest {
            id: 43,
            method: PackMethod::PdfExtractPages {
                source_path: PathBuf::from("in.pdf"),
                target_path: PathBuf::from("part.pdf"),
                page_indices: vec![0, 2],
                password: None,
            },
        };
        let extract_json = serde_json::to_string(&extract_req)?;
        assert!(extract_json.contains("\"method\":\"pdfExtractPages\""));
        assert!(extract_json.contains("\"sourcePath\":\"in.pdf\""));
        assert!(extract_json.contains("\"pageIndices\":[0,2]"));
        let extract_dec: PackRequest = serde_json::from_str(&extract_json)?;
        assert_eq!(extract_dec, extract_req);

        let compress_req = PackRequest {
            id: 44,
            method: PackMethod::PdfCompress {
                source_path: PathBuf::from("in.pdf"),
                target_path: PathBuf::from("small.pdf"),
                preset: PdfCompressPreset::Balanced,
                password: Some("pw".to_owned()),
            },
        };
        let compress_json = serde_json::to_string(&compress_req)?;
        assert!(compress_json.contains("\"method\":\"pdfCompress\""));
        assert!(compress_json.contains("\"preset\":\"balanced\""));
        assert_eq!(serde_json::from_str::<PackRequest>(&compress_json)?, compress_req);

        let protect_req = PackRequest {
            id: 45,
            method: PackMethod::PdfProtect {
                source_path: PathBuf::from("in.pdf"),
                target_path: PathBuf::from("locked.pdf"),
                current_password: None,
                user_password: "secret".to_owned(),
                owner_password: Some("owner".to_owned()),
                allow_print: true,
                allow_copy: false,
                allow_modify: false,
            },
        };
        let protect_json = serde_json::to_string(&protect_req)?;
        assert!(protect_json.contains("\"method\":\"pdfProtect\""));
        assert!(protect_json.contains("\"userPassword\":\"secret\""));
        assert_eq!(serde_json::from_str::<PackRequest>(&protect_json)?, protect_req);

        let unlock_req = PackRequest {
            id: 46,
            method: PackMethod::PdfUnlock {
                source_path: PathBuf::from("locked.pdf"),
                target_path: PathBuf::from("unlocked.pdf"),
                password: "secret".to_owned(),
            },
        };
        let unlock_json = serde_json::to_string(&unlock_req)?;
        assert!(unlock_json.contains("\"method\":\"pdfUnlock\""));
        assert_eq!(serde_json::from_str::<PackRequest>(&unlock_json)?, unlock_req);

        // Verify backwards-compatible deserialization of minimal v0.4.0 PdfEditPlan JSON.
        let legacy_json = r##"{
          "sourcePath": "in.pdf",
          "targetPath": "out.pdf",
          "pageOps": [],
          "annotations": [{
            "id": "old-1",
            "pageIndex": 0,
            "kind": "highlight",
            "color": "#fde047",
            "opacity": 0.35,
            "strokeWidth": 2.0,
            "rect": [0.1, 0.1, 0.3, 0.05]
          }]
        }"##;
        let legacy_plan: PdfEditPlan = serde_json::from_str(legacy_json)?;
        assert_eq!(legacy_plan.annotations.len(), 1);
        assert!(legacy_plan.text_replacements.is_empty());
        assert!(legacy_plan.ocr_text_layers.is_empty());
        assert!(legacy_plan.annotations[0].fill_color.is_none());

        let res = PdfApplyResult {
            status: PdfApplyStatus::Saved,
            file_size_bytes: Some(1024),
            page_count: Some(3),
            baseline: None,
            backup_created: true,
            detail: None,
        };
        let res_json = serde_json::to_string(&res)?;
        let res_dec: PdfApplyResult = serde_json::from_str(&res_json)?;
        assert_eq!(res_dec, res);
        Ok(())
    }
}
