#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// Shared protocol version between Core PackManager and external sidecar binaries.
pub const PROTOCOL_VERSION: u32 = 1;

/// Built-in / on-demand / upcoming pack identifiers matching frontend & manifest contracts.
pub const TEXT_EDITOR_PACK_ID: &str = "text-editor";
pub const OFFICE_PACK_ID: &str = "office-engine";
pub const PDF_EDITOR_PACK_ID: &str = "pdf-editor";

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
pub fn office_cache_key_for_path(
    path: &Path,
    cfg: &OfficeConvertConfig,
) -> std::io::Result<String> {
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
    pub update_available: bool,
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
    #[serde(default)]
    pub guide: RemotePackGuide,
}

/// What the add-on's page shows, by locale: one picture per step, and a file to try it on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemotePackGuide {
    pub images: BTreeMap<String, Vec<RemotePackFile>>,
    pub samples: BTreeMap<String, RemotePackFile>,
}

/// The entry for `locale`, or the English one for a language that has none yet.
pub fn for_locale<'a, T>(by_locale: &'a BTreeMap<String, T>, locale: &str) -> Option<&'a T> {
    by_locale.get(locale).or_else(|| by_locale.get("en"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePackFile {
    pub url: String,
    pub sha256: String,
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

/// Colour channels from 0 to 1.
pub type PdfRgb = [f64; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfMarkupKind {
    Highlight,
    Underline,
    StrikeOut,
}

/// One change to a PDF. Pages count from 0 in the document as the earlier changes left it. Places
/// and sizes on a page are fractions of the page as it is displayed, from its top-left corner;
/// `size` and `width` are points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PdfEditOp {
    /// `rects` are `[x, y, width, height]`, one per line of text.
    Markup {
        page: usize,
        kind: PdfMarkupKind,
        rects: Vec<[f64; 4]>,
        color: PdfRgb,
    },
    Note {
        page: usize,
        at: [f64; 2],
        text: String,
        color: PdfRgb,
    },
    Draw {
        page: usize,
        strokes: Vec<Vec<[f64; 2]>>,
        width: f64,
        color: PdfRgb,
    },
    TextBox {
        page: usize,
        rect: [f64; 4],
        text: String,
        size: f64,
        color: PdfRgb,
    },
    /// Writes `text` over one piece of a line of the page's own text. `old` is what the app reads
    /// there, in reading order; the add-on checks that it finds the same letters.
    ReplaceText {
        page: usize,
        rect: [f64; 4],
        old: String,
        text: String,
    },
    /// `from` is the picture's place as the app shows it.
    PlaceImage {
        page: usize,
        from: [f64; 4],
        to: [f64; 4],
    },
    /// A picture on top of the page's own content, as a PNG in base64.
    AddImage {
        page: usize,
        rect: [f64; 4],
        png: String,
    },
    DeleteImage {
        page: usize,
        rect: [f64; 4],
    },
    /// `index` counts the page's `/Annots` entries.
    DeleteComment {
        page: usize,
        index: usize,
    },
    /// `to` is the place among the pages that stay.
    MovePages {
        pages: Vec<usize>,
        to: usize,
    },
    /// Clockwise, in quarter turns.
    RotatePages {
        pages: Vec<usize>,
        degrees: i64,
    },
    DeletePages {
        pages: Vec<usize>,
    },
    /// Adds every page of the PDF at `source` before page `at`. Its bookmarks go under `title`.
    InsertFile {
        source: PathBuf,
        title: String,
        at: usize,
    },
    /// Takes everything under `rects` out of the file for good and leaves black boxes there.
    Redact {
        page: usize,
        rects: Vec<[f64; 4]>,
    },
    /// Fills the form field called `name`.
    SetField {
        name: String,
        value: PdfFieldValue,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfFieldValue {
    Text(String),
    /// Options by their place in the field's list.
    Choice(Vec<usize>),
    /// Turns on a check box or a radio button: `at` and `state` as its [`PdfFieldBox`] has them.
    Press {
        state: String,
        at: usize,
    },
    /// Turns a check box or a radio group off.
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PdfFieldKind {
    Text,
    Check,
    Radio,
    Combo,
    List,
}

/// A form field that can be filled, and what it holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct PdfField {
    pub name: String,
    pub kind: PdfFieldKind,
    /// What the form's author calls it.
    pub label: Option<String>,
    /// What a text field or a drop-down list shows.
    pub text: String,
    pub options: Vec<String>,
    /// Places in `options`.
    pub selected: Vec<usize>,
    pub max_len: Option<usize>,
    pub is_required: bool,
    pub is_multiline: bool,
    pub is_password: bool,
    /// More than one option can be chosen.
    pub takes_many: bool,
    /// Words that are not in `options` can be written too.
    pub takes_other: bool,
    pub boxes: Vec<PdfFieldBox>,
}

/// A place on a page where a field is shown.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFieldBox {
    pub page: usize,
    /// `[x, y, width, height]`, as in [`PdfEditOp`].
    pub rect: [f64; 4],
    /// Its number among the field's boxes, also those left out here.
    pub at: usize,
    /// What a check box or radio button stands for.
    pub state: Option<String>,
    pub is_on: bool,
}

/// A new file made of some pages of another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPart {
    pub pages: Vec<usize>,
    pub target: PathBuf,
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
    /// Write `source` with every change in `ops`, in order, to `target`. `source` is never changed.
    PdfEdit {
        source: PathBuf,
        target: PathBuf,
        ops: Vec<PdfEditOp>,
    },
    /// Write each part of `source` to its own new file.
    PdfExtract {
        source: PathBuf,
        parts: Vec<PdfPart>,
    },
    /// Write `source` to `target` as a Word document.
    PdfToWord {
        source: PathBuf,
        target: PathBuf,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfEditResult {
    pub page_count: usize,
    /// Fonts of edited text that another font had to stand in for.
    #[serde(default)]
    pub stand_in_fonts: Vec<String>,
    /// The form fields that can be filled, as they are now.
    #[serde(default)]
    pub fields: Vec<PdfField>,
    /// The form works out some fields with a program that is not run here.
    #[serde(default)]
    pub has_form_programs: bool,
    /// Text taken out by [`PdfEditOp::Redact`] may still be in a bookmark, a comment, a link
    /// or an attached file.
    #[serde(default)]
    pub redacted_text_elsewhere: bool,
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
        assert_eq!(
            verify_sha256_hex(&f, &expected.to_ascii_uppercase())?,
            expected
        );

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
            },
            "guide": {
              "images": { "ar": [{ "url": "https://example.invalid/office-engine-ar-1.webp", "sha256": "bb" }] },
              "samples": { "en": { "url": "https://example.invalid/office-engine-sample-en.docx", "sha256": "cc" } }
            }
          }]
        }"#;
        let manifest: PacksManifest = serde_json::from_str(raw)?;
        assert_eq!(manifest.schema_version, 1);
        let entry = manifest
            .find_pack(OFFICE_PACK_ID)
            .ok_or("office-engine entry missing")?;
        assert_eq!(entry.protocol_version, PROTOCOL_VERSION);
        assert_eq!(entry.guide.images["ar"].len(), 1);
        let samples = &entry.guide.samples;
        assert_eq!(
            for_locale(samples, "en").map(|f| f.sha256.as_str()),
            Some("cc")
        );
        assert_eq!(for_locale(samples, "fr"), for_locale(samples, "en"));
        assert_eq!(for_locale(&entry.guide.images, "ar").map(Vec::len), Some(1));
        assert_eq!(for_locale(&entry.guide.images, "en"), None);
        let artifact = entry
            .platforms
            .get("windows-x86_64")
            .ok_or("windows-x86_64 artifact missing")?;
        assert_eq!(artifact.download_bytes, 8);
        assert_eq!(artifact.installed_bytes, 123);
        assert_eq!(artifact.binary_name, "pinpane-pack-office.exe");
        Ok(())
    }
}
