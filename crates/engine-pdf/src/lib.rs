use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread;

use bytes::Bytes;
use doc_core::{
    AtomicFileWriter, ByteLruCache, DEFAULT_FRAME_CACHE_BYTES, DocError, DocResult, DocumentFormat,
    DocumentMeta, PageDimension, RenderedFrame,
};
use image::ImageEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

const MAX_IN_MEMORY_PDF_BYTES: u64 = 32 * 1024 * 1024;

/// Editable text block extracted either natively via PDFium or via OS OCR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfTextBlock {
    pub id: String,
    pub page_index: usize,
    pub source: String,
    pub text: String,
    /// Normalized top-left `[x, y, w, h]` in `0.0..=1.0`.
    pub rect: [f64; 4],
    pub font_size_pt: f64,
    /// Subset-stripped original PDF font name (e.g. `NimbusRomNo9L-Medi`, `SegoeUI-Bold`).
    pub orig_font_name: String,
    pub font_family: String,
    pub bold: bool,
    pub italic: bool,
    pub color: String,
    pub bg_color: String,
    pub is_rtl: bool,
    /// Exact top-level PDFium object indices associated with this span.
    pub object_indices: Vec<usize>,
    /// True when save should paint a sampled background cover over `orig_rect`.
    pub needs_background_patch: bool,
    /// Exact PDF user-space bounding box `[left, bottom, right, top]` in points.
    pub pdf_rect: [f64; 4],
    /// Exact PDF typographic baseline Y in points.
    pub baseline_y_pt: f64,
    /// Exact PDF left X in points.
    pub origin_x_pt: f64,
    /// Exact PDF right X in points (for RTL right-edge anchoring).
    pub right_x_pt: f64,
    /// Text baseline angle in degrees (`0.0` for normal horizontal text).
    pub angle_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageTextInspection {
    pub page_index: usize,
    pub page_width_pt: f64,
    pub page_height_pt: f64,
    pub is_scanned_hint: bool,
    pub blocks: Vec<PdfTextBlock>,
}

/// Normalized top-left point (`0.0..=1.0`) matching `pack-sdk::PdfPoint`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExistingPoint {
    pub x: f64,
    pub y: f64,
}

/// Existing PDF annotation loaded from a page's `/Annots` array for Read-Mode Sticky Note popovers
/// and Edit-Mode round-trip editing / deletion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExistingAnnotation {
    pub id: String,
    pub page_index: usize,
    pub orig_page_index: usize,
    pub existing_annot_index: usize,
    pub kind: String,
    pub color: String,
    pub opacity: f64,
    pub stroke_width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<[f64; 4]>,
    #[serde(default)]
    pub points: Vec<PdfExistingPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f64>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp_png_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageAnnotationInspection {
    pub page_index: usize,
    /// True when every annotation on the page is represented in `annotations` (no Form Widgets or
    /// external Stamps), so Edit Mode may safely hide PDFium's native `/Annots` layer while editing.
    pub all_supported: bool,
    pub annotations: Vec<PdfExistingAnnotation>,
}

/// Interactive AcroForm widget metadata discovered on a PDF page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFormFieldInfo {
    pub id: String,
    pub page_index: usize,
    pub annot_index: usize,
    pub field_name: String,
    /// `"text"` | `"checkbox"` | `"radio"` | `"choice"`
    pub kind: String,
    pub rect: [f64; 4],
    pub value: String,
    pub checked: bool,
    pub on_state: String,
    pub options: Vec<String>,
    pub multiline: bool,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_len: Option<usize>,
    pub font_size_pt: f64,
    pub align: String,
}

/// Exact text occurrence hit with display-normalized bounding box (used for Search & Redact All).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfTextMatchHit {
    pub page_index: usize,
    pub rect: [f64; 4],
    pub matched_text: String,
    pub snippet: String,
}

/// Character-level redaction strip or surviving unredacted sub-span planned via PDFium.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfRedactionEdit {
    pub id: String,
    pub page_index: usize,
    pub orig_rect: [f64; 4],
    pub new_rect: [f64; 4],
    pub new_text: String,
    pub font_size_pt: f64,
    pub orig_pdf_rect: [f64; 4],
    pub baseline_y_pt: f64,
    pub origin_x_pt: f64,
    pub right_x_pt: f64,
    pub orig_font_name: String,
    pub font_family: String,
    pub bold: bool,
    pub italic: bool,
    pub color: String,
    pub is_rtl: bool,
}

/// Raw RGBA rendered PDF page buffer used for zero-PNG-overhead OCR.
#[derive(Debug, Clone)]
pub struct RenderedRgbaFrame {
    pub width: u32,
    pub height: u32,
    pub page_width_pt: f64,
    pub page_height_pt: f64,
    pub rgba: Vec<u8>,
}

/// Summary of visual pixel differences across overlapping pages of two PDF documents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDocumentDiffSummary {
    pub left_page_count: usize,
    pub right_page_count: usize,
    pub compared_pages: usize,
    pub changed_pages: Vec<usize>,
    pub page_diff_percents: Vec<f64>,
}

/// Visual pixel diff overlay for a single compared page pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageDiffResult {
    pub page_index: usize,
    pub diff_percent: f64,
    pub changed_pixel_count: u64,
    pub total_pixel_count: u64,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff_png_base64: Option<String>,
}

#[must_use]
pub fn text_has_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x0590..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
        )
    })
}

fn format_hex_rgb(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn parse_hex_rgb(hex: &str) -> [u8; 3] {
    let trimmed = hex.trim().trim_start_matches('#');
    if trimmed.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        )
    {
        return [r, g, b];
    }
    [255, 255, 255]
}

fn read_rgba_pixel(rgba: &[u8], w: u32, h: u32, x: i64, y: i64) -> Option<[u8; 3]> {
    if w == 0 || h == 0 {
        return None;
    }
    let cx = x.clamp(0, i64::from(w) - 1) as usize;
    let cy = y.clamp(0, i64::from(h) - 1) as usize;
    let idx = (cy.saturating_mul(w as usize).saturating_add(cx)).saturating_mul(4);
    let r = *rgba.get(idx)?;
    let g = *rgba.get(idx + 1)?;
    let b = *rgba.get(idx + 2)?;
    Some([r, g, b])
}

/// Sample the median perimeter background RGB around a normalized top-left bounding box.
#[must_use]
pub fn sample_perimeter_bg_hex(rgba: &[u8], w: u32, h: u32, rect_norm: [f64; 4]) -> String {
    if w == 0 || h == 0 || rgba.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) {
        return "#ffffff".to_owned();
    }
    let fw = f64::from(w);
    let fh = f64::from(h);
    let x0 = (rect_norm[0] * fw).round() as i64;
    let y0 = (rect_norm[1] * fh).round() as i64;
    let x1 = ((rect_norm[0] + rect_norm[2]) * fw).round() as i64;
    let y1 = ((rect_norm[1] + rect_norm[3]) * fh).round() as i64;
    let mx = (x0 + x1) / 2;
    let my = (y0 + y1) / 2;

    let coords = [
        (x0 - 3, y0 - 3),
        (mx, y0 - 3),
        (x1 + 3, y0 - 3),
        (x0 - 3, my),
        (x1 + 3, my),
        (x0 - 3, y1 + 3),
        (mx, y1 + 3),
        (x1 + 3, y1 + 3),
    ];

    let mut samples: Vec<[u8; 3]> = coords
        .iter()
        .filter_map(|&(px, py)| read_rgba_pixel(rgba, w, h, px, py))
        .collect();
    if samples.is_empty() {
        return "#ffffff".to_owned();
    }
    // Sort by luminance and pick upper-median (avoids accidentally sampling adjacent dark glyph).
    samples.sort_by_key(|c| u32::from(c[0]) * 299 + u32::from(c[1]) * 587 + u32::from(c[2]) * 114);
    let pick = samples[(samples.len() * 2) / 3];
    format_hex_rgb(pick[0], pick[1], pick[2])
}

/// Sample the highest-contrast foreground text color inside a normalized bounding box.
#[must_use]
pub fn sample_foreground_fg_hex(
    rgba: &[u8],
    w: u32,
    h: u32,
    rect_norm: [f64; 4],
    bg_hex: &str,
) -> String {
    if w == 0 || h == 0 || rgba.len() < (w as usize).saturating_mul(h as usize).saturating_mul(4) {
        return "#111827".to_owned();
    }
    let bg = parse_hex_rgb(bg_hex);
    let fw = f64::from(w);
    let fh = f64::from(h);
    let x0 = ((rect_norm[0] * fw).floor() as i64).clamp(0, i64::from(w) - 1);
    let y0 = ((rect_norm[1] * fh).floor() as i64).clamp(0, i64::from(h) - 1);
    let x1 = (((rect_norm[0] + rect_norm[2]) * fw).ceil() as i64).clamp(x0 + 1, i64::from(w));
    let y1 = (((rect_norm[1] + rect_norm[3]) * fh).ceil() as i64).clamp(y0 + 1, i64::from(h));

    let step_x = ((x1 - x0) / 24).max(1);
    let step_y = ((y1 - y0) / 10).max(1);

    let mut best_rgb = [17u8, 24, 39];
    let mut best_dist = 0i32;

    let mut py = y0;
    while py < y1 {
        let mut px = x0;
        while px < x1 {
            if let Some(rgb) = read_rgba_pixel(rgba, w, h, px, py) {
                let dr = i32::from(rgb[0]) - i32::from(bg[0]);
                let dg = i32::from(rgb[1]) - i32::from(bg[1]);
                let db = i32::from(rgb[2]) - i32::from(bg[2]);
                let dist = dr * dr + dg * dg + db * db;
                if dist > best_dist {
                    best_dist = dist;
                    best_rgb = rgb;
                }
            }
            px += step_x;
        }
        py += step_y;
    }

    if best_dist < 1800 {
        return "#111827".to_owned();
    }
    format_hex_rgb(best_rgb[0], best_rgb[1], best_rgb[2])
}

#[derive(Debug, Clone)]
struct CachedPdfDoc {
    path: PathBuf,
    revision: u64,
    bytes: Option<Arc<Vec<u8>>>,
    password: Option<String>,
}

impl CachedPdfDoc {
    fn from_path(path: PathBuf, revision: u64, password: Option<String>) -> DocResult<Self> {
        let meta = std::fs::metadata(&path)?;
        let bytes = if meta.len() <= MAX_IN_MEMORY_PDF_BYTES {
            std::fs::read(&path).ok().map(Arc::new)
        } else {
            None
        };
        Ok(Self {
            path,
            revision,
            bytes,
            password,
        })
    }
}

fn load_pdf_readonly<'a>(
    pdfium: &'a Pdfium,
    cached: &'a CachedPdfDoc,
) -> Result<PdfDocument<'a>, PdfiumError> {
    let pw = cached.password.as_deref();
    match &cached.bytes {
        Some(buf) => pdfium.load_pdf_from_byte_slice(buf.as_slice(), pw),
        None => pdfium.load_pdf_from_file(&cached.path, pw),
    }
}

fn is_pdfium_password_error(err: &PdfiumError) -> bool {
    matches!(
        err,
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError)
    ) || err.to_string().to_ascii_lowercase().contains("password")
}

/// Locate the platform PDFium dynamic library (non-V8 build recommended for zero PDF JS).
#[derive(Debug, Clone, Default)]
pub struct PdfiumLocator {
    pub resource_dir: Option<PathBuf>,
}

impl PdfiumLocator {
    #[must_use]
    pub const fn library_filename() -> &'static str {
        if cfg!(target_os = "windows") {
            "pdfium.dll"
        } else if cfg!(target_os = "macos") {
            "libpdfium.dylib"
        } else {
            "libpdfium.so"
        }
    }

    #[must_use]
    pub fn candidate_paths(&self) -> Vec<PathBuf> {
        let name = Self::library_filename();
        let mut paths = Vec::new();

        if let Some(res_dir) = &self.resource_dir {
            paths.push(res_dir.join(name));
            paths.push(res_dir.join("resources").join(name));
        }

        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            paths.push(dir.join(name));
            paths.push(dir.join("resources").join(name));
        }

        if let Some(local_runtime) = local_runtime_dir() {
            paths.push(local_runtime.join(name));
        }

        paths
    }

    pub fn bind(&self) -> DocResult<Box<dyn PdfiumLibraryBindings>> {
        for candidate in self.candidate_paths() {
            if candidate.is_file()
                && let Ok(bindings) = Pdfium::bind_to_library(&candidate)
            {
                tracing::info!(path = %candidate.display(), "Loaded bundled PDFium library");
                return Ok(bindings);
            }
        }

        Pdfium::bind_to_system_library().map_err(|err| DocError::EngineFailure {
            detail: format!(
                "PDFium runtime '{}' not found in bundled resources or system path: {err}",
                Self::library_filename()
            ),
        })
    }
}

fn local_runtime_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("PinPane").join("runtime"))
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").map(|p| {
            PathBuf::from(p)
                .join("Library")
                .join("Application Support")
                .join("PinPane")
                .join("runtime")
        })
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share").into()))
            .map(|p| PathBuf::from(p).join("pinpane").join("runtime"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FrameCacheKey {
    doc_id: String,
    revision: u64,
    page_index: usize,
    target_width_px: u32,
    rotation_deg: u16,
    include_annotations: bool,
}

enum ActorJob {
    Register {
        doc_id: String,
        path: PathBuf,
        password: Option<String>,
        reply: mpsc::Sender<DocResult<DocumentMeta>>,
    },
    ReloadDocument {
        doc_id: String,
        path: PathBuf,
        password: Option<String>,
        reply: mpsc::Sender<DocResult<DocumentMeta>>,
    },
    ExportPageImage {
        doc_id: String,
        page_index: usize,
        dpi: u16,
        format: String,
        jpeg_quality: u8,
        reply: mpsc::Sender<DocResult<Vec<u8>>>,
    },
    CompareDocumentsSummary {
        left_doc_id: String,
        right_doc_id: String,
        reply: mpsc::Sender<DocResult<PdfDocumentDiffSummary>>,
    },
    RenderPageDiff {
        left_doc_id: String,
        right_doc_id: String,
        page_index: usize,
        target_width_px: u32,
        reply: mpsc::Sender<DocResult<PdfPageDiffResult>>,
    },
    RenderPage {
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
        rotation_deg: u16,
        generation: u64,
        include_annotations: bool,
        reply: mpsc::Sender<DocResult<RenderedFrame>>,
    },
    ExtractPageText {
        doc_id: String,
        page_index: usize,
        reply: mpsc::Sender<DocResult<String>>,
    },
    SearchAllPages {
        doc_id: String,
        query: String,
        reply: mpsc::Sender<DocResult<Vec<usize>>>,
    },
    InspectPageTextBlocks {
        doc_id: String,
        page_index: usize,
        reply: mpsc::Sender<DocResult<PdfPageTextInspection>>,
    },
    InspectPageAnnotations {
        doc_id: String,
        page_index: usize,
        reply: mpsc::Sender<DocResult<PdfPageAnnotationInspection>>,
    },
    InspectDocumentForms {
        doc_id: String,
        reply: mpsc::Sender<DocResult<Vec<PdfFormFieldInfo>>>,
    },
    FindTextOccurrences {
        doc_id: String,
        query: String,
        case_sensitive: bool,
        whole_word: bool,
        reply: mpsc::Sender<DocResult<Vec<PdfTextMatchHit>>>,
    },
    PlanRedactionSurvivors {
        doc_id: String,
        redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>>,
        reply: mpsc::Sender<DocResult<Vec<PdfRedactionEdit>>>,
    },
    RenderPageRgba {
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
        reply: mpsc::Sender<DocResult<RenderedRgbaFrame>>,
    },
    StripTextObjectsToTemp {
        doc_id: String,
        removals_by_page: HashMap<usize, Vec<usize>>,
        redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>>,
        temp_out_path: PathBuf,
        reply: mpsc::Sender<DocResult<usize>>,
    },
    Close {
        doc_id: String,
    },
}

/// Thread-safe handle communicating with the single-threaded PDFium Actor.
#[derive(Clone)]
pub struct PdfActorHandle {
    sender: SyncSender<ActorJob>,
    latest_generation: Arc<AtomicU64>,
}

impl PdfActorHandle {
    /// Spawn the dedicated PDFium actor thread with a bounded channel and 150 MiB LRU cache.
    pub fn spawn(locator: PdfiumLocator) -> DocResult<Self> {
        let (tx, rx) = mpsc::sync_channel::<ActorJob>(64);
        let latest_generation = Arc::new(AtomicU64::new(0));
        let gen_ref = Arc::clone(&latest_generation);

        thread::Builder::new()
            .name("pinpane-pdfium-actor".to_owned())
            .spawn(move || run_actor_loop(locator, rx, gen_ref))
            .map_err(|err| DocError::EngineFailure {
                detail: format!("failed spawning PDFium actor thread: {err}"),
            })?;

        Ok(Self {
            sender: tx,
            latest_generation,
        })
    }

    /// Advance the global render generation so older queued page renders are aborted immediately.
    #[must_use]
    pub fn next_generation(&self) -> u64 {
        self.latest_generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    #[must_use]
    pub fn current_generation(&self) -> u64 {
        self.latest_generation.load(Ordering::SeqCst)
    }

    pub fn open_document(&self, doc_id: String, path: PathBuf) -> DocResult<DocumentMeta> {
        self.open_document_with_password(doc_id, path, None)
    }

    pub fn open_document_with_password(
        &self,
        doc_id: String,
        path: PathBuf,
        password: Option<String>,
    ) -> DocResult<DocumentMeta> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::Register {
                doc_id,
                path,
                password,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped reply".to_owned(),
        })?
    }

    /// Evict cached frames and reload bytes/metadata after an atomic save or Office re-render.
    pub fn reload_document(&self, doc_id: String, path: PathBuf) -> DocResult<DocumentMeta> {
        self.reload_document_with_password(doc_id, path, None)
    }

    pub fn reload_document_with_password(
        &self,
        doc_id: String,
        path: PathBuf,
        password: Option<String>,
    ) -> DocResult<DocumentMeta> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ReloadDocument {
                doc_id,
                path,
                password,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped reload reply".to_owned(),
        })?
    }

    /// Render a single PDF page at `dpi` (72..=300) and encode as PNG or JPEG bytes.
    pub fn export_page_image(
        &self,
        doc_id: String,
        page_index: usize,
        dpi: u16,
        format: String,
        jpeg_quality: u8,
    ) -> DocResult<Vec<u8>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ExportPageImage {
                doc_id,
                page_index,
                dpi: dpi.clamp(72, 300),
                format,
                jpeg_quality: jpeg_quality.clamp(60, 100),
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped image export reply".to_owned(),
        })?
    }

    /// Compare all overlapping pages of two open PDFs and report which pages visually differ.
    pub fn compare_documents_summary(
        &self,
        left_doc_id: String,
        right_doc_id: String,
    ) -> DocResult<PdfDocumentDiffSummary> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::CompareDocumentsSummary {
                left_doc_id,
                right_doc_id,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped diff summary reply".to_owned(),
        })?
    }

    /// Render a transparent PNG pixel-diff overlay highlighting changes on `page_index`.
    pub fn render_page_diff(
        &self,
        left_doc_id: String,
        right_doc_id: String,
        page_index: usize,
        target_width_px: u32,
    ) -> DocResult<PdfPageDiffResult> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::RenderPageDiff {
                left_doc_id,
                right_doc_id,
                page_index,
                target_width_px: target_width_px.clamp(400, 1600),
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped page diff reply".to_owned(),
        })?
    }

    pub fn render_page(
        &self,
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
        rotation_deg: u16,
        generation: u64,
    ) -> DocResult<RenderedFrame> {
        self.render_page_with_options(
            doc_id,
            page_index,
            target_width_px,
            rotation_deg,
            generation,
            true,
        )
    }

    pub fn render_page_with_options(
        &self,
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
        rotation_deg: u16,
        generation: u64,
        include_annotations: bool,
    ) -> DocResult<RenderedFrame> {
        if generation < self.current_generation() {
            return Err(DocError::RenderCancelled);
        }

        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::RenderPage {
                doc_id,
                page_index,
                target_width_px: target_width_px.clamp(120, 3840),
                rotation_deg: normalize_rotation(rotation_deg),
                generation,
                include_annotations,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped render reply".to_owned(),
        })?
    }

    pub fn extract_page_text(&self, doc_id: String, page_index: usize) -> DocResult<String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ExtractPageText {
                doc_id,
                page_index,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped text reply".to_owned(),
        })?
    }

    /// Search across all pages of an open PDF document, returning 0-based matching page indices.
    pub fn search_document_pages(&self, doc_id: String, query: String) -> DocResult<Vec<usize>> {
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::SearchAllPages {
                doc_id,
                query,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped search reply".to_owned(),
        })?
    }

    pub fn inspect_page_text_blocks(
        &self,
        doc_id: String,
        page_index: usize,
    ) -> DocResult<PdfPageTextInspection> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::InspectPageTextBlocks {
                doc_id,
                page_index,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped text-block inspection reply".to_owned(),
        })?
    }

    pub fn inspect_page_annotations(
        &self,
        doc_id: String,
        page_index: usize,
    ) -> DocResult<PdfPageAnnotationInspection> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::InspectPageAnnotations {
                doc_id,
                page_index,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped annotation inspection reply".to_owned(),
        })?
    }

    pub fn inspect_document_forms(&self, doc_id: String) -> DocResult<Vec<PdfFormFieldInfo>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::InspectDocumentForms {
                doc_id,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped form inspection reply".to_owned(),
        })?
    }

    pub fn find_text_occurrences(
        &self,
        doc_id: String,
        query: String,
        case_sensitive: bool,
        whole_word: bool,
    ) -> DocResult<Vec<PdfTextMatchHit>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::FindTextOccurrences {
                doc_id,
                query,
                case_sensitive,
                whole_word,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped text occurrence search reply".to_owned(),
        })?
    }

    pub fn plan_redaction_survivors(
        &self,
        doc_id: String,
        redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>>,
    ) -> DocResult<Vec<PdfRedactionEdit>> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::PlanRedactionSurvivors {
                doc_id,
                redact_rects_by_page,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped redaction planner reply".to_owned(),
        })?
    }

    pub fn render_page_rgba(
        &self,
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
    ) -> DocResult<RenderedRgbaFrame> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::RenderPageRgba {
                doc_id,
                page_index,
                target_width_px: target_width_px.clamp(600, 2400),
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped RGBA render reply".to_owned(),
        })?
    }

    pub fn strip_text_objects_to_temp(
        &self,
        doc_id: String,
        removals_by_page: HashMap<usize, Vec<usize>>,
        redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>>,
        temp_out_path: PathBuf,
    ) -> DocResult<usize> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::StripTextObjectsToTemp {
                doc_id,
                removals_by_page,
                redact_rects_by_page,
                temp_out_path,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped text-strip reply".to_owned(),
        })?
    }

    pub fn close_document(&self, doc_id: String) {
        let _ = self.sender.send(ActorJob::Close { doc_id });
    }
}

#[must_use]
pub const fn normalize_rotation(deg: u16) -> u16 {
    match deg % 360 {
        90 => 90,
        180 => 180,
        270 => 270,
        _ => 0,
    }
}

const fn to_pdfium_rotation(deg: u16) -> PdfPageRenderRotation {
    match normalize_rotation(deg) {
        90 => PdfPageRenderRotation::Degrees90,
        180 => PdfPageRenderRotation::Degrees180,
        270 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

fn run_actor_loop(
    locator: PdfiumLocator,
    rx: mpsc::Receiver<ActorJob>,
    latest_generation: Arc<AtomicU64>,
) {
    let mut pdfium_opt: Option<Pdfium> = None;
    let mut docs: HashMap<String, CachedPdfDoc> = HashMap::new();
    let mut frame_cache: ByteLruCache<FrameCacheKey, RenderedFrame> =
        ByteLruCache::new(DEFAULT_FRAME_CACHE_BYTES);

    while let Ok(job) = rx.recv() {
        match job {
            ActorJob::Register {
                doc_id,
                path,
                password,
                reply,
            } => {
                let res = CachedPdfDoc::from_path(path, 1, password).and_then(|cached| {
                    ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        inspect_pdf(pdfium, &doc_id, &cached).inspect(|_| {
                            docs.insert(doc_id, cached);
                        })
                    })
                });
                let _ = reply.send(res);
            }
            ActorJob::ReloadDocument {
                doc_id,
                path,
                password,
                reply,
            } => {
                let prev_pw = docs.get(&doc_id).and_then(|d| d.password.clone());
                let eff_pw = password.or(prev_pw);
                let next_rev = docs.get(&doc_id).map_or(1, |d| d.revision.saturating_add(1));
                frame_cache.retain_by_key(|k| k.doc_id != doc_id);
                let res = CachedPdfDoc::from_path(path, next_rev, eff_pw).and_then(|cached| {
                    ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        inspect_pdf(pdfium, &doc_id, &cached).inspect(|_| {
                            docs.insert(doc_id, cached);
                        })
                    })
                });
                let _ = reply.send(res);
            }
            ActorJob::ExportPageImage {
                doc_id,
                page_index,
                dpi,
                format,
                jpeg_quality,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        export_pdf_page_image(
                            pdfium,
                            &cached_doc,
                            page_index,
                            dpi,
                            &format,
                            jpeg_quality,
                        )
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::CompareDocumentsSummary {
                left_doc_id,
                right_doc_id,
                reply,
            } => {
                let res = match (docs.get(&left_doc_id).cloned(), docs.get(&right_doc_id).cloned()) {
                    (None, _) => Err(DocError::NotFound { id: left_doc_id }),
                    (_, None) => Err(DocError::NotFound { id: right_doc_id }),
                    (Some(left_doc), Some(right_doc)) => {
                        ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                            compare_pdf_documents_summary_impl(pdfium, &left_doc, &right_doc)
                        })
                    }
                };
                let _ = reply.send(res);
            }
            ActorJob::RenderPageDiff {
                left_doc_id,
                right_doc_id,
                page_index,
                target_width_px,
                reply,
            } => {
                let res = match (docs.get(&left_doc_id).cloned(), docs.get(&right_doc_id).cloned()) {
                    (None, _) => Err(DocError::NotFound { id: left_doc_id }),
                    (_, None) => Err(DocError::NotFound { id: right_doc_id }),
                    (Some(left_doc), Some(right_doc)) => {
                        ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                            render_pdf_page_diff_impl(
                                pdfium,
                                &left_doc,
                                &right_doc,
                                page_index,
                                target_width_px,
                            )
                        })
                    }
                };
                let _ = reply.send(res);
            }
            ActorJob::RenderPage {
                doc_id,
                page_index,
                target_width_px,
                rotation_deg,
                generation,
                include_annotations,
                reply,
            } => {
                if generation < latest_generation.load(Ordering::SeqCst) {
                    let _ = reply.send(Err(DocError::RenderCancelled));
                    continue;
                }

                let cached_doc = docs.get(&doc_id).cloned();
                let Some(cached_doc) = cached_doc else {
                    let _ = reply.send(Err(DocError::NotFound { id: doc_id }));
                    continue;
                };

                let key = FrameCacheKey {
                    doc_id: doc_id.clone(),
                    revision: cached_doc.revision,
                    page_index,
                    target_width_px,
                    rotation_deg,
                    include_annotations,
                };
                if let Some(cached) = frame_cache.get(&key) {
                    let _ = reply.send(Ok(cached));
                    continue;
                }

                let res = ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                    let frame = render_pdf_page_png(
                        pdfium,
                        &cached_doc,
                        page_index,
                        target_width_px,
                        rotation_deg,
                        include_annotations,
                    )?;
                    let _ = frame_cache.insert(key, frame.clone());
                    // Keep adjacent pages hot during continuous scrolling (`viewport ± 8`).
                    frame_cache.retain_by_key(|k| {
                        k.doc_id != doc_id
                            || (k.revision == cached_doc.revision
                                && k.page_index.abs_diff(page_index) <= 8)
                    });
                    Ok(frame)
                });
                let _ = reply.send(res);
            }
            ActorJob::ExtractPageText {
                doc_id,
                page_index,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt)
                        .and_then(|pdfium| extract_pdf_page_text(pdfium, &cached_doc, page_index)),
                };
                let _ = reply.send(res);
            }
            ActorJob::SearchAllPages {
                doc_id,
                query,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt)
                        .and_then(|pdfium| search_all_pdf_pages(pdfium, &cached_doc, &query)),
                };
                let _ = reply.send(res);
            }
            ActorJob::InspectPageTextBlocks {
                doc_id,
                page_index,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        inspect_pdf_page_text_blocks(pdfium, &cached_doc, page_index)
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::InspectPageAnnotations {
                doc_id,
                page_index,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => inspect_pdf_page_annotations(&cached_doc, page_index),
                };
                let _ = reply.send(res);
            }
            ActorJob::InspectDocumentForms { doc_id, reply } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => inspect_pdf_document_forms(&cached_doc),
                };
                let _ = reply.send(res);
            }
            ActorJob::FindTextOccurrences {
                doc_id,
                query,
                case_sensitive,
                whole_word,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        find_pdf_text_occurrences(
                            pdfium,
                            &cached_doc,
                            &query,
                            case_sensitive,
                            whole_word,
                        )
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::PlanRedactionSurvivors {
                doc_id,
                redact_rects_by_page,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        plan_pdf_redaction_survivors(pdfium, &cached_doc, &redact_rects_by_page)
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::RenderPageRgba {
                doc_id,
                page_index,
                target_width_px,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        render_pdf_page_rgba(pdfium, &cached_doc, page_index, target_width_px)
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::StripTextObjectsToTemp {
                doc_id,
                removals_by_page,
                redact_rects_by_page,
                temp_out_path,
                reply,
            } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        strip_pdf_text_objects(
                            pdfium,
                            &cached_doc,
                            &removals_by_page,
                            &redact_rects_by_page,
                            &temp_out_path,
                        )
                    }),
                };
                let _ = reply.send(res);
            }
            ActorJob::Close { doc_id } => {
                docs.remove(&doc_id);
                frame_cache.retain_by_key(|k| k.doc_id != doc_id);
            }
        }
    }
}

fn ensure_pdfium<'a>(
    locator: &PdfiumLocator,
    slot: &'a mut Option<Pdfium>,
) -> DocResult<&'a Pdfium> {
    if slot.is_none() {
        let bindings = locator.bind()?;
        *slot = Some(Pdfium::new(bindings));
    }
    slot.as_ref().ok_or_else(|| DocError::EngineFailure {
        detail: "PDFium failed initialization".to_owned(),
    })
}

fn inspect_pdf(pdfium: &Pdfium, doc_id: &str, cached: &CachedPdfDoc) -> DocResult<DocumentMeta> {
    let meta = std::fs::metadata(&cached.path)?;
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| {
        if is_pdfium_password_error(&err) {
            DocError::CorruptedDocument {
                detail: "PDF_PASSWORD_REQUIRED".to_owned(),
            }
        } else {
            DocError::CorruptedDocument {
                detail: format!("failed opening PDF '{}': {err}", cached.path.display()),
            }
        }
    })?;

    let pages = doc.pages();
    let count_i32 = pages.len();
    let page_count = usize::try_from(count_i32).unwrap_or(0);
    let mut page_dimensions = Vec::with_capacity(page_count);
    for idx in 0..count_i32 {
        if let Ok(page) = pages.get(idx) {
            page_dimensions.push(PageDimension {
                page_index: usize::try_from(idx).unwrap_or(0),
                width_pt: page.width().value.max(1.0),
                height_pt: page.height().value.max(1.0),
            });
        }
    }

    let title = cached
        .path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Document.pdf")
        .to_owned();

    Ok(DocumentMeta {
        id: doc_id.to_owned(),
        path: cached.path.to_string_lossy().into_owned(),
        title,
        format: DocumentFormat::Pdf,
        page_count,
        sheet_names: Vec::new(),
        is_rtl_hint: false,
        file_size_bytes: meta.len(),
        page_dimensions,
    })
}

fn render_pdf_page_png(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
    target_width_px: u32,
    rotation_deg: u16,
    include_annotations: bool,
) -> DocResult<RenderedFrame> {
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF: {err}"),
    })?;

    let index_i32 = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;

    let page = doc
        .pages()
        .get(index_i32)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("page {page_index} unavailable: {err}"),
        })?;

    let width_i32 = i32::try_from(target_width_px).unwrap_or(1600);
    let config = PdfRenderConfig::new()
        .rotate(to_pdfium_rotation(rotation_deg), true)
        .set_target_width(width_i32)
        .render_annotations(include_annotations)
        .render_form_data(include_annotations);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("PDFium render failed on page {page_index}: {err}"),
        })?;

    let width = u32::try_from(bitmap.width()).unwrap_or(target_width_px);
    let height = u32::try_from(bitmap.height()).unwrap_or(target_width_px);
    let img = bitmap.as_image().map_err(|err| DocError::EngineFailure {
        detail: format!("failed converting PDF bitmap to image: {err}"),
    })?;

    // Fast PNG encoding cuts loopback IPC CPU cost ~3x-5x while keeping lossless quality.
    let rgba = img.to_rgba8();
    let mut png_bytes = Vec::with_capacity((width as usize).saturating_mul(height as usize) / 2);
    PngEncoder::new_with_quality(
        Cursor::new(&mut png_bytes),
        CompressionType::Fast,
        FilterType::NoFilter,
    )
    .write_image(rgba.as_raw(), width, height, image::ExtendedColorType::Rgba8)
    .map_err(|err| DocError::EngineFailure {
        detail: format!("failed encoding PNG frame: {err}"),
    })?;

    Ok(RenderedFrame {
        width,
        height,
        mime: "image/png".to_owned(),
        data: Bytes::from(png_bytes),
    })
}

fn extract_pdf_page_text(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
) -> DocResult<String> {
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for text: {err}"),
    })?;
    let index_i32 = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;
    let page = doc
        .pages()
        .get(index_i32)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("page {page_index} unavailable: {err}"),
        })?;
    let text = page.text().map_err(|err| DocError::EngineFailure {
        detail: format!("PDF text extraction failed: {err}"),
    })?;
    Ok(text.all())
}

fn search_all_pdf_pages(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    query: &str,
) -> DocResult<Vec<usize>> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(Vec::new());
    }

    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for search: {err}"),
    })?;

    let pages = doc.pages();
    let count = pages.len();
    let mut matches = Vec::new();
    for idx in 0..count {
        if let Ok(page) = pages.get(idx) {
            let page_text_hit = page
                .text()
                .ok()
                .is_some_and(|tp| tp.all().to_lowercase().contains(&needle));
            let annot_hit = if page_text_hit {
                true
            } else {
                page.annotations().iter().any(|ann| {
                    ann.contents()
                        .is_some_and(|c| c.to_lowercase().contains(&needle))
                })
            };
            if annot_hit {
                matches.push(usize::try_from(idx).unwrap_or(0));
            }
        }
    }
    Ok(matches)
}

fn page_crop_box(page: &PdfPage<'_>) -> [f64; 4] {
    if let Ok(b) = page.boundaries().crop() {
        let r = b.bounds;
        let x0 = f64::from(r.left().value.min(r.right().value));
        let y0 = f64::from(r.bottom().value.min(r.top().value));
        let x1 = f64::from(r.left().value.max(r.right().value));
        let y1 = f64::from(r.bottom().value.max(r.top().value));
        if (x1 - x0) > 1.0 && (y1 - y0) > 1.0 {
            return [x0, y0, x1, y1];
        }
    }
    if let Ok(b) = page.boundaries().media() {
        let r = b.bounds;
        let x0 = f64::from(r.left().value.min(r.right().value));
        let y0 = f64::from(r.bottom().value.min(r.top().value));
        let x1 = f64::from(r.left().value.max(r.right().value));
        let y1 = f64::from(r.bottom().value.max(r.top().value));
        if (x1 - x0) > 1.0 && (y1 - y0) > 1.0 {
            return [x0, y0, x1, y1];
        }
    }
    [
        0.0,
        0.0,
        f64::from(page.width().value.max(1.0)),
        f64::from(page.height().value.max(1.0)),
    ]
}

fn page_inherent_rot_deg(page: &PdfPage<'_>) -> u16 {
    match page.rotation() {
        Ok(PdfPageRenderRotation::Degrees90) => 90,
        Ok(PdfPageRenderRotation::Degrees180) => 180,
        Ok(PdfPageRenderRotation::Degrees270) => 270,
        _ => 0,
    }
}

/// Convert a PDF user-space bounding box (`left, bottom, right, top`) into display-normalized
/// top-left coordinates `[nx, ny, nw, nh]` in `0.0..=1.0`, accounting for `CropBox` & page `/Rotate`.
fn pdf_rect_to_display_norm(
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
    crop_box: [f64; 4],
    rot_deg: u16,
) -> [f64; 4] {
    let [bx0, by0, bx1, by1] = crop_box;
    let bw = (bx1 - bx0).max(1.0);
    let bh = (by1 - by0).max(1.0);

    // Unrotated top-left normalized coordinates
    let ux0 = ((left.min(right) - bx0) / bw).clamp(0.0, 1.0);
    let ux1 = ((left.max(right) - bx0) / bw).clamp(0.0, 1.0);
    let uy0 = ((by1 - top.max(bottom)) / bh).clamp(0.0, 1.0);
    let uy1 = ((by1 - top.min(bottom)) / bh).clamp(0.0, 1.0);

    let (dx0, dy0, dx1, dy1) = match rot_deg % 360 {
        90 => (1.0 - uy1, ux0, 1.0 - uy0, ux1),
        180 => (1.0 - ux1, 1.0 - uy1, 1.0 - ux0, 1.0 - uy0),
        270 => (uy0, 1.0 - ux1, uy1, 1.0 - ux0),
        _ => (ux0, uy0, ux1, uy1),
    };

    let x = dx0.min(dx1).clamp(0.0, 0.996);
    let y = dy0.min(dy1).clamp(0.0, 0.996);
    let w = (dx1 - dx0).abs().clamp(0.004, 1.0 - x);
    let h = (dy1 - dy0).abs().clamp(0.004, 1.0 - y);
    [x, y, w, h]
}

fn is_rtl_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0590..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
    )
}

fn strip_subset_prefix(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() > 7 && bytes[6] == b'+' && bytes[..6].iter().all(|b| b.is_ascii_uppercase()) {
        &name[7..]
    } else {
        name
    }
}

fn smart_font_family(
    raw_name: &str,
    raw_family: &str,
    is_serif: bool,
    is_mono: bool,
    _is_rtl: bool,
) -> String {
    let clean = strip_subset_prefix(raw_name);
    let combined = format!("{clean} {raw_family}").to_ascii_lowercase();
    if combined.contains("consola")
        || combined.contains("courier")
        || combined.contains("mono")
        || combined.contains("cmtt")
        || combined.contains("sftt")
        || combined.contains("lmtt")
        || combined.contains("firacode")
        || combined.contains("jetbrains")
        || is_mono
    {
        return "Consolas".to_owned();
    }
    if combined.contains("georgia") {
        return "Georgia".to_owned();
    }
    if combined.contains("cambria") || combined.contains("caladea") {
        return "Cambria".to_owned();
    }
    if combined.contains("nimbusrom")
        || combined.contains("times")
        || combined.contains("garamond")
        || combined.contains("palatino")
        || combined.contains("libertine")
        || combined.contains("ptserif")
        || combined.contains("liberationserif")
        || combined.contains("computer modern")
        || clean.to_ascii_lowercase().starts_with("cmr")
        || clean.to_ascii_lowercase().starts_with("cmbx")
        || clean.to_ascii_lowercase().starts_with("cmti")
        || clean.to_ascii_lowercase().starts_with("lmroman")
        || (is_serif && !combined.contains("sans"))
    {
        return "Times New Roman".to_owned();
    }
    if combined.contains("calibri") || combined.contains("carlito") {
        return "Calibri".to_owned();
    }
    if combined.contains("tahoma") {
        return "Tahoma".to_owned();
    }
    if combined.contains("amiri") {
        return "Amiri".to_owned();
    }
    if combined.contains("cairo") {
        return "Cairo".to_owned();
    }
    if combined.contains("tajawal") {
        return "Tajawal".to_owned();
    }
    if combined.contains("ibm plex") {
        return "IBM Plex Sans Arabic".to_owned();
    }
    if combined.contains("segoe") {
        return "Segoe UI".to_owned();
    }
    if combined.contains("arial")
        || combined.contains("helvetica")
        || combined.contains("nimbussan")
        || combined.contains("liberationsans")
    {
        return "Arial".to_owned();
    }
    "Segoe UI".to_owned()
}

#[derive(Clone)]
struct CharInfo {
    ch: char,
    object_index: usize,
    ox: f64,
    oy: f64,
    left: f64,
    bottom: f64,
    right: f64,
    top: f64,
    fs: f64,
    color: String,
    font_name: String,
    font_family_raw: String,
    mapped_family: String,
    bold: bool,
    italic: bool,
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED
    )
}

/// Reconstruct clean logical Unicode text from physically positioned characters on ONE baseline
/// span, solving Chromium/Skia visual-order Arabic without PDFium `inside_rect` reversals.
fn reconstruct_logical_line(chars: &[CharInfo]) -> String {
    if chars.is_empty() {
        return String::new();
    }
    let rtl_count = chars.iter().filter(|c| is_rtl_char(c.ch)).count();
    let ltr_count = chars.iter().filter(|c| c.ch.is_ascii_alphabetic()).count();
    let line_is_rtl = rtl_count > 0 && rtl_count * 2 >= ltr_count;

    if !line_is_rtl {
        let mut sorted = chars.to_vec();
        sorted.sort_by(|a, b| a.ox.total_cmp(&b.ox));
        let mut out = String::new();
        let mut prev_right: Option<f64> = None;
        for c in sorted {
            if let Some(pr) = prev_right {
                let gap = c.left - pr;
                if !is_combining_mark(c.ch) && gap > c.fs * 0.18 && !out.ends_with(' ') && c.ch != ' ' {
                    out.push(' ');
                }
            }
            if c.ch == ' ' && out.ends_with(' ') {
                continue;
            }
            out.push(c.ch);
            if !is_combining_mark(c.ch) {
                prev_right = Some(c.right.max(c.ox + c.fs * 0.22));
            }
        }
        if rtl_count == 0 {
            return out.trim().to_owned();
        }
        // Reverse any embedded physical RTL runs back into logical right-to-left order,
        // keeping combining marks immediately after their base character.
        let chars_vec: Vec<char> = out.trim().chars().collect();
        let mut fixed = String::with_capacity(out.len());
        let mut i = 0usize;
        while i < chars_vec.len() {
            if is_rtl_char(chars_vec[i]) {
                let start = i;
                let mut end = i + 1;
                while end < chars_vec.len() {
                    let c = chars_vec[end];
                    let is_internal_space = c == ' '
                        && chars_vec[end + 1..]
                            .iter()
                            .take_while(|x| **x == ' ' || is_rtl_char(**x))
                            .any(|x| is_rtl_char(*x));
                    if is_rtl_char(c) || is_combining_mark(c) || is_internal_space {
                        end += 1;
                    } else {
                        break;
                    }
                }
                let mut seg: Vec<char> = chars_vec[start..end].iter().rev().copied().collect();
                for k in 0..seg.len().saturating_sub(1) {
                    if is_combining_mark(seg[k]) && !is_combining_mark(seg[k + 1]) {
                        seg.swap(k, k + 1);
                    }
                }
                for ch in seg {
                    fixed.push(ch);
                }
                i = end;
            } else {
                fixed.push(chars_vec[i]);
                i += 1;
            }
        }
        return fixed;
    }

    // RTL span (may contain embedded LTR words/numbers like "PinPane 2026"):
    // Walk physically right-to-left by glyph center X descending.
    let mut sorted = chars.to_vec();
    sorted.sort_by(|a, b| {
        let ax = (a.left + a.right) * 0.5;
        let bx = (b.left + b.right) * 0.5;
        bx.total_cmp(&ax)
    });
    // Ensure combining marks (e.g. Arabic shadda) overlapping their base letter always follow
    // the base letter in logical order (`base` then `mark`).
    for k in 0..sorted.len().saturating_sub(1) {
        if is_combining_mark(sorted[k].ch) && !is_combining_mark(sorted[k + 1].ch) {
            let mark_cx = (sorted[k].left + sorted[k].right) * 0.5;
            let base = &sorted[k + 1];
            let tol = base.fs * 0.45;
            if mark_cx >= base.left - tol && mark_cx <= base.right + tol {
                sorted.swap(k, k + 1);
            }
        }
    }

    let mut tokens: Vec<(bool, String)> = Vec::new();
    let mut prev_left: Option<f64> = None;
    for c in sorted {
        let is_mark = is_combining_mark(c.ch);
        let need_space = !is_mark && prev_left.is_some_and(|pl| (pl - c.right) > c.fs * 0.18);
        let is_ltr_char = c.ch.is_ascii_alphanumeric()
            || matches!(c.ch, '.' | '/' | ':' | '_' | '@' | '-' | '+' | '%' | '(' | ')');
        if need_space
            && c.ch != ' '
            && let Some(last) = tokens.last_mut()
            && !last.1.ends_with(' ')
        {
            if last.0 && is_ltr_char {
                tokens.push((false, " ".to_owned()));
            } else {
                last.1.push(' ');
            }
        }
        if c.ch == ' ' {
            if tokens.last().is_some_and(|t| !t.1.ends_with(' ')) {
                tokens.push((false, " ".to_owned()));
            }
            prev_left = Some(c.left.min(c.ox));
            continue;
        }
        if is_ltr_char {
            if let Some(last) = tokens.last_mut()
                && last.0
            {
                last.1.push(c.ch);
            } else {
                tokens.push((true, c.ch.to_string()));
            }
        } else if let Some(last) = tokens.last_mut()
            && !last.0
        {
            last.1.push(c.ch);
        } else {
            tokens.push((false, c.ch.to_string()));
        }
        prev_left = Some(c.left.min(c.ox));
    }

    // Reverse embedded LTR tokens back into logical left-to-right order.
    let mut out = String::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].0 {
            let start = i;
            let mut end = i + 1;
            while end < tokens.len() {
                if tokens[end].0
                    || (tokens[end].1.trim().is_empty()
                        && end + 1 < tokens.len()
                        && tokens[end + 1].0)
                {
                    end += 1;
                } else {
                    break;
                }
            }
            for k in (start..end).rev() {
                if tokens[k].0 {
                    let rev: String = tokens[k].1.chars().rev().collect();
                    out.push_str(&rev);
                } else {
                    out.push_str(&tokens[k].1);
                }
            }
            i = end;
        } else {
            out.push_str(&tokens[i].1);
            i += 1;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn inspect_pdf_page_text_blocks(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
) -> DocResult<PdfPageTextInspection> {
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for text inspection: {err}"),
    })?;
    let index_i32 = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;
    let page = doc
        .pages()
        .get(index_i32)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("page {page_index} unavailable: {err}"),
        })?;

    let page_width_pt = f64::from(page.width().value.max(1.0));
    let page_height_pt = f64::from(page.height().value.max(1.0));
    let crop_box = page_crop_box(&page);
    let rot_deg = page_inherent_rot_deg(&page);

    // Lightweight 900px RGBA render for accurate background perimeter color sampling.
    let (rgba_buf, rgba_w, rgba_h) = page
        .render_with_config(&PdfRenderConfig::new().set_target_width(900))
        .ok()
        .and_then(|bmp| {
            let w = u32::try_from(bmp.width()).ok()?;
            let h = u32::try_from(bmp.height()).ok()?;
            let img = bmp.as_image().ok()?.to_rgba8();
            Some((img.into_raw(), w, h))
        })
        .unwrap_or_else(|| (Vec::new(), 0, 0));

    let page_text = page.text().map_err(|err| DocError::EngineFailure {
        detail: format!("PDF text page unavailable: {err}"),
    })?;

    let mut all_chars: Vec<CharInfo> = Vec::new();
    let mut image_area_ratio = 0.0f64;

    for (obj_idx, obj) in page.objects().iter().enumerate() {
        if obj.as_image_object().is_some()
            && let Ok(quad) = obj.bounds()
        {
            let norm = pdf_rect_to_display_norm(
                f64::from(quad.left().value),
                f64::from(quad.bottom().value),
                f64::from(quad.right().value),
                f64::from(quad.top().value),
                crop_box,
                rot_deg,
            );
            image_area_ratio += norm[2] * norm[3];
            continue;
        }

        let Some(text_obj) = obj.as_text_object() else {
            continue;
        };
        if !text_obj.is_visible() {
            continue;
        }

        let obj_font = text_obj.font();
        let obj_font_family_raw = obj_font.family();
        let obj_fill = obj
            .fill_color()
            .map(|c| format_hex_rgb(c.red(), c.green(), c.blue()))
            .unwrap_or_else(|_| "#111827".to_owned());

        let Ok(obj_chars) = page_text.chars_for_object(text_obj) else {
            continue;
        };
        for ch in obj_chars.iter() {
            let Some(c) = ch.unicode_char() else {
                continue;
            };
            // Skip whitespace & synthetic spaces during style clustering so bogus space colors
            // never split colored lines; reconstruct_logical_line re-inserts exact word spaces.
            if c.is_whitespace() || c.is_control() {
                continue;
            }
            let angle = f64::from(ch.angle_degrees().unwrap_or(0.0));
            if angle.abs() > 25.0 {
                continue;
            }
            let (ox, oy) = ch.origin().unwrap_or((PdfPoints::ZERO, PdfPoints::ZERO));
            let b = ch
                .loose_bounds()
                .or_else(|_| ch.tight_bounds())
                .unwrap_or(PdfRect::zero());
            let fs = f64::from(ch.scaled_font_size().value).clamp(5.0, 96.0);
            let color = ch
                .fill_color()
                .map(|col| format_hex_rgb(col.red(), col.green(), col.blue()))
                .unwrap_or_else(|_| obj_fill.clone());
            let font_name = ch.font_name();
            let nl = font_name.to_ascii_lowercase();
            let weight_bold = matches!(
                ch.font_weight(),
                Some(
                    PdfFontWeight::Weight600
                        | PdfFontWeight::Weight700Bold
                        | PdfFontWeight::Weight800
                        | PdfFontWeight::Weight900
                )
            ) || matches!(ch.font_weight(), Some(PdfFontWeight::Custom(w)) if w >= 600);
            let bold = weight_bold
                || ch.font_is_bold_reenforced()
                || nl.contains("bold")
                || nl.contains("medi")
                || nl.contains("semi")
                || nl.contains("demi")
                || nl.contains("black")
                || nl.contains("heavy")
                || nl.contains("bx");
            let italic = ch.font_is_italic()
                || nl.contains("ital")
                || nl.contains("obli")
                || nl.contains("slant")
                || nl.contains("cmti");
            let mapped_family = smart_font_family(
                &font_name,
                &obj_font_family_raw,
                ch.font_is_serif(),
                ch.font_is_fixed_pitch(),
                is_rtl_char(c),
            );

            all_chars.push(CharInfo {
                ch: c,
                object_index: obj_idx,
                ox: f64::from(ox.value),
                oy: f64::from(oy.value),
                left: f64::from(b.left().value),
                bottom: f64::from(b.bottom().value),
                right: f64::from(b.right().value),
                top: f64::from(b.top().value),
                fs,
                color,
                font_name,
                font_family_raw: obj_font_family_raw.clone(),
                mapped_family,
                bold,
                italic,
            });
        }
    }

    // Group characters by typographic baseline Y (`origin_y`), top-to-bottom.
    all_chars.sort_by(|a, b| b.oy.total_cmp(&a.oy).then_with(|| a.left.total_cmp(&b.left)));
    let mut rows: Vec<Vec<CharInfo>> = Vec::new();
    for c in all_chars {
        let tol = (c.fs * 0.22).clamp(1.5, 4.0);
        if let Some(row) = rows.iter_mut().find(|r| (r[0].oy - c.oy).abs() <= tol) {
            row.push(c);
        } else {
            rows.push(vec![c]);
        }
    }

    // Split each baseline row into homogeneous style & column spans.
    let mut spans: Vec<Vec<CharInfo>> = Vec::new();
    for mut row in rows {
        row.sort_by(|a, b| a.left.total_cmp(&b.left));
        let mut cur: Vec<CharInfo> = Vec::new();
        for c in row {
            if let Some(last) = cur.last() {
                let gap = c.left - last.right;
                let max_gap = (last.fs.max(c.fs) * 1.15).max(10.0);
                let same_obj = last.object_index == c.object_index;
                let same_style = last.color == c.color
                    && last.bold == c.bold
                    && last.italic == c.italic
                    && (last.fs - c.fs).abs() <= last.fs.max(c.fs) * 0.14
                    && last.mapped_family == c.mapped_family;
                if (gap <= max_gap && same_style) || (same_obj && gap <= max_gap * 1.5) {
                    cur.push(c);
                } else {
                    if !cur.is_empty() {
                        spans.push(cur);
                    }
                    cur = vec![c];
                }
            } else {
                cur.push(c);
            }
        }
        if !cur.is_empty() {
            spans.push(cur);
        }
    }

    let mut blocks: Vec<PdfTextBlock> = Vec::with_capacity(spans.len());
    let mut total_chars = 0usize;

    for (idx, sp) in spans.into_iter().enumerate() {
        let final_text = reconstruct_logical_line(&sp);
        if final_text.trim().is_empty() {
            continue;
        }
        total_chars += final_text.chars().filter(|c| !c.is_whitespace()).count();

        let mut pl = f64::INFINITY;
        let mut pb = f64::INFINITY;
        let mut pr = f64::NEG_INFINITY;
        let mut pt = f64::NEG_INFINITY;
        let mut fs_sum = 0.0;
        let mut oy_list: Vec<f64> = Vec::with_capacity(sp.len());
        let mut object_indices: Vec<usize> = Vec::new();

        for c in &sp {
            pl = pl.min(c.left);
            pb = pb.min(c.bottom);
            pr = pr.max(c.right);
            pt = pt.max(c.top);
            fs_sum += c.fs;
            oy_list.push(c.oy);
            object_indices.push(c.object_index);
        }
        object_indices.sort_unstable();
        object_indices.dedup();
        oy_list.sort_by(|a, b| a.total_cmp(b));
        let baseline_y_pt = oy_list[oy_list.len() / 2];

        let rect_norm = pdf_rect_to_display_norm(pl, pb, pr, pt, crop_box, rot_deg);
        let avg_fs = (fs_sum / (sp.len().max(1) as f64)).clamp(5.0, 96.0);
        let first = &sp[0];
        let is_rtl = text_has_rtl(&final_text);
        let orig_font_name = strip_subset_prefix(&first.font_name).to_owned();
        let font_family = smart_font_family(
            &first.font_name,
            &first.font_family_raw,
            false,
            false,
            is_rtl,
        );
        let bg_color = sample_perimeter_bg_hex(&rgba_buf, rgba_w, rgba_h, rect_norm);

        blocks.push(PdfTextBlock {
            id: format!("blk-p{page_index}-{idx}"),
            page_index,
            source: "pdfium".to_owned(),
            text: final_text,
            rect: rect_norm,
            font_size_pt: avg_fs,
            orig_font_name,
            font_family,
            bold: first.bold,
            italic: first.italic,
            color: first.color.clone(),
            bg_color,
            is_rtl,
            object_indices,
            needs_background_patch: false,
            pdf_rect: [pl, pb, pr, pt],
            baseline_y_pt,
            origin_x_pt: pl,
            right_x_pt: pr,
            angle_deg: 0.0,
        });
    }

    // Fallback for text nested inside Form XObjects when top-level objects yielded < 3 chars.
    if total_chars < 3 && page_text.all().trim().len() >= 3 {
        for (idx, seg) in page_text.segments().iter().enumerate() {
            let text = seg.text().trim().to_owned();
            if text.is_empty() {
                continue;
            }
            let r = seg.bounds();
            let pl = f64::from(r.left().value);
            let pb = f64::from(r.bottom().value);
            let pr = f64::from(r.right().value);
            let pt = f64::from(r.top().value);
            let norm = pdf_rect_to_display_norm(pl, pb, pr, pt, crop_box, rot_deg);
            let is_rtl = text_has_rtl(&text);
            let bg_color = sample_perimeter_bg_hex(&rgba_buf, rgba_w, rgba_h, norm);
            let color = sample_foreground_fg_hex(&rgba_buf, rgba_w, rgba_h, norm, &bg_color);
            let font_size_pt = (norm[3] * page_height_pt * 0.78).clamp(7.0, 72.0);
            let fam = if is_rtl {
                "IBM Plex Sans Arabic".to_owned()
            } else {
                "Segoe UI".to_owned()
            };
            total_chars += text.chars().filter(|c| !c.is_whitespace()).count();
            blocks.push(PdfTextBlock {
                id: format!("seg-p{page_index}-{idx}"),
                page_index,
                source: "pdfium".to_owned(),
                text,
                rect: norm,
                font_size_pt,
                orig_font_name: fam.clone(),
                font_family: fam,
                bold: false,
                italic: false,
                color,
                bg_color,
                is_rtl,
                object_indices: Vec::new(),
                needs_background_patch: true,
                pdf_rect: [pl, pb, pr, pt],
                baseline_y_pt: pb + (pt - pb) * 0.22,
                origin_x_pt: pl,
                right_x_pt: pr,
                angle_deg: 0.0,
            });
        }
    }

    let is_scanned_hint = (total_chars < 15 && image_area_ratio >= 0.40)
        || (blocks.is_empty() && image_area_ratio >= 0.30);

    Ok(PdfPageTextInspection {
        page_index,
        page_width_pt,
        page_height_pt,
        is_scanned_hint,
        blocks,
    })
}

fn render_pdf_page_rgba(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
    target_width_px: u32,
) -> DocResult<RenderedRgbaFrame> {
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for RGBA render: {err}"),
    })?;
    let index_i32 = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;
    let page = doc
        .pages()
        .get(index_i32)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("page {page_index} unavailable: {err}"),
        })?;

    let page_width_pt = f64::from(page.width().value.max(1.0));
    let page_height_pt = f64::from(page.height().value.max(1.0));
    let width_i32 = i32::try_from(target_width_px).unwrap_or(1800);
    let bitmap = page
        .render_with_config(&PdfRenderConfig::new().set_target_width(width_i32))
        .map_err(|err| DocError::EngineFailure {
            detail: format!("PDFium RGBA render failed on page {page_index}: {err}"),
        })?;

    let width = u32::try_from(bitmap.width()).unwrap_or(target_width_px);
    let height = u32::try_from(bitmap.height()).unwrap_or(target_width_px);
    let rgba = bitmap
        .as_image()
        .map_err(|err| DocError::EngineFailure {
            detail: format!("failed converting PDFium bitmap to RGBA: {err}"),
        })?
        .to_rgba8()
        .into_raw();

    Ok(RenderedRgbaFrame {
        width,
        height,
        page_width_pt,
        page_height_pt,
        rgba,
    })
}

fn rects_overlap_for_redaction(obj: [f64; 4], redact: [f64; 4]) -> bool {
    let ox0 = obj[0];
    let oy0 = obj[1];
    let ox1 = obj[0] + obj[2];
    let oy1 = obj[1] + obj[3];
    let rx0 = redact[0];
    let ry0 = redact[1];
    let rx1 = redact[0] + redact[2];
    let ry1 = redact[1] + redact[3];

    let cx = (ox0 + ox1) * 0.5;
    let cy = (oy0 + oy1) * 0.5;
    if cx >= rx0 && cx <= rx1 && cy >= ry0 && cy <= ry1 {
        return true;
    }

    let ix = (ox1.min(rx1) - ox0.max(rx0)).max(0.0);
    let iy = (oy1.min(ry1) - oy0.max(ry0)).max(0.0);
    let obj_area = (obj[2] * obj[3]).max(1e-6);
    (ix * iy) / obj_area >= 0.30
}

fn strip_pdf_text_objects(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    removals_by_page: &HashMap<usize, Vec<usize>>,
    redact_rects_by_page: &HashMap<usize, Vec<[f64; 4]>>,
    temp_out_path: &Path,
) -> DocResult<usize> {
    let doc =
        pdfium
            .load_pdf_from_file(&cached.path, None)
            .map_err(|err| DocError::CorruptedDocument {
                detail: format!("failed opening PDF for text stripping: {err}"),
            })?;

    let mut affected_pages: Vec<usize> = removals_by_page
        .keys()
        .chain(redact_rects_by_page.keys())
        .copied()
        .collect();
    affected_pages.sort_unstable();
    affected_pages.dedup();

    let mut total_removed = 0usize;
    for page_index in affected_pages {
        let Ok(index_i32) = i32::try_from(page_index) else {
            continue;
        };
        let Ok(mut page) = doc.pages().get(index_i32) else {
            continue;
        };

        let mut indices: Vec<usize> = removals_by_page
            .get(&page_index)
            .cloned()
            .unwrap_or_default();

        if let Some(redacts) = redact_rects_by_page.get(&page_index)
            && !redacts.is_empty()
        {
            let crop_box = page_crop_box(&page);
            let rot_deg = page_inherent_rot_deg(&page);
            for (obj_idx, obj) in page.objects().iter().enumerate() {
                if obj.as_text_object().is_some()
                    && let Ok(quad) = obj.bounds()
                {
                    let norm = pdf_rect_to_display_norm(
                        f64::from(quad.left().value),
                        f64::from(quad.bottom().value),
                        f64::from(quad.right().value),
                        f64::from(quad.top().value),
                        crop_box,
                        rot_deg,
                    );
                    if redacts.iter().any(|&r| rects_overlap_for_redaction(norm, r)) {
                        indices.push(obj_idx);
                    }
                }
            }
        }

        if indices.is_empty() {
            continue;
        }
        indices.sort_unstable();
        indices.dedup();
        indices.reverse();

        let obj_len = page.objects().len();
        let mut page_changed = false;
        for idx in indices {
            if idx < obj_len
                && page.objects_mut().remove_object_at_index(idx).is_ok()
            {
                total_removed += 1;
                page_changed = true;
            }
        }

        if page_changed {
            page.regenerate_content().map_err(|err| DocError::EngineFailure {
                detail: format!("PDFium regenerate_content failed on page {page_index}: {err}"),
            })?;
        }
    }

    doc.save_to_file(temp_out_path)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("PDFium save_to_file failed for stripped staging PDF: {err}"),
        })?;
    drop(doc);
    Ok(total_removed)
}

fn char_overlaps_any_redact(ch_norm: [f64; 4], redacts: &[[f64; 4]]) -> bool {
    let cx0 = ch_norm[0];
    let cy0 = ch_norm[1];
    let cx1 = cx0 + ch_norm[2];
    let cy1 = cy0 + ch_norm[3];
    let mid_x = (cx0 + cx1) * 0.5;
    let mid_y = (cy0 + cy1) * 0.5;
    for r in redacts {
        let rx0 = r[0];
        let ry0 = r[1];
        let rx1 = r[0] + r[2];
        let ry1 = r[1] + r[3];
        if mid_x >= rx0 && mid_x <= rx1 && mid_y >= ry0 && mid_y <= ry1 {
            return true;
        }
        let ix = (cx1.min(rx1) - cx0.max(rx0)).max(0.0);
        let iy = (cy1.min(ry1) - cy0.max(ry0)).max(0.0);
        let area = (ch_norm[2] * ch_norm[3]).max(1e-7);
        if (ix * iy) / area >= 0.20 {
            return true;
        }
    }
    false
}

/// Character-level permanent redaction planner: strips any baseline span overlapped by a redaction
/// box and re-emits ONLY the surviving unredacted characters as crisp vector text sub-spans so
/// zero redacted characters survive behind the black box and surrounding text stays intact.
fn plan_pdf_redaction_survivors(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    redact_rects_by_page: &HashMap<usize, Vec<[f64; 4]>>,
) -> DocResult<Vec<PdfRedactionEdit>> {
    if redact_rects_by_page.is_empty() {
        return Ok(Vec::new());
    }
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for redaction planning: {err}"),
    })?;

    let mut edits: Vec<PdfRedactionEdit> = Vec::new();
    let mut seq = 0usize;

    for (&page_index, redacts) in redact_rects_by_page {
        if redacts.is_empty() {
            continue;
        }
        let Ok(index_i32) = i32::try_from(page_index) else {
            continue;
        };
        let Ok(page) = doc.pages().get(index_i32) else {
            continue;
        };
        let Ok(page_text) = page.text() else {
            continue;
        };
        let crop_box = page_crop_box(&page);
        let rot_deg = page_inherent_rot_deg(&page);

        let mut all_chars: Vec<CharInfo> = Vec::new();
        for (obj_idx, obj) in page.objects().iter().enumerate() {
            let Some(text_obj) = obj.as_text_object() else {
                continue;
            };
            if !text_obj.is_visible() {
                continue;
            }
            let obj_font = text_obj.font();
            let obj_font_family_raw = obj_font.family();
            let obj_fill = obj
                .fill_color()
                .map(|c| format_hex_rgb(c.red(), c.green(), c.blue()))
                .unwrap_or_else(|_| "#111827".to_owned());
            let Ok(obj_chars) = page_text.chars_for_object(text_obj) else {
                continue;
            };
            for ch in obj_chars.iter() {
                let Some(c) = ch.unicode_char() else {
                    continue;
                };
                if c.is_whitespace() || c.is_control() {
                    continue;
                }
                let angle = f64::from(ch.angle_degrees().unwrap_or(0.0));
                if angle.abs() > 25.0 {
                    continue;
                }
                let (ox, oy) = ch.origin().unwrap_or((PdfPoints::ZERO, PdfPoints::ZERO));
                let b = ch
                    .loose_bounds()
                    .or_else(|_| ch.tight_bounds())
                    .unwrap_or(PdfRect::zero());
                let fs = f64::from(ch.scaled_font_size().value).clamp(5.0, 96.0);
                let color = ch
                    .fill_color()
                    .map(|col| format_hex_rgb(col.red(), col.green(), col.blue()))
                    .unwrap_or_else(|_| obj_fill.clone());
                let font_name = ch.font_name();
                let nl = font_name.to_ascii_lowercase();
                let weight_bold = matches!(
                    ch.font_weight(),
                    Some(
                        PdfFontWeight::Weight600
                            | PdfFontWeight::Weight700Bold
                            | PdfFontWeight::Weight800
                            | PdfFontWeight::Weight900
                    )
                ) || matches!(ch.font_weight(), Some(PdfFontWeight::Custom(w)) if w >= 600);
                let bold = weight_bold
                    || ch.font_is_bold_reenforced()
                    || nl.contains("bold")
                    || nl.contains("medi")
                    || nl.contains("semi")
                    || nl.contains("demi")
                    || nl.contains("black")
                    || nl.contains("heavy")
                    || nl.contains("bx");
                let italic = ch.font_is_italic()
                    || nl.contains("ital")
                    || nl.contains("obli")
                    || nl.contains("slant")
                    || nl.contains("cmti");
                let mapped_family = smart_font_family(
                    &font_name,
                    &obj_font_family_raw,
                    ch.font_is_serif(),
                    ch.font_is_fixed_pitch(),
                    is_rtl_char(c),
                );
                all_chars.push(CharInfo {
                    ch: c,
                    object_index: obj_idx,
                    ox: f64::from(ox.value),
                    oy: f64::from(oy.value),
                    left: f64::from(b.left().value),
                    bottom: f64::from(b.bottom().value),
                    right: f64::from(b.right().value),
                    top: f64::from(b.top().value),
                    fs,
                    color,
                    font_name,
                    font_family_raw: obj_font_family_raw.clone(),
                    mapped_family,
                    bold,
                    italic,
                });
            }
        }

        // Group into baseline rows & homogeneous spans (identical to inspect_pdf_page_text_blocks).
        all_chars.sort_by(|a, b| b.oy.total_cmp(&a.oy).then_with(|| a.left.total_cmp(&b.left)));
        let mut rows: Vec<Vec<CharInfo>> = Vec::new();
        for c in all_chars {
            let tol = (c.fs * 0.22).clamp(1.5, 4.0);
            if let Some(row) = rows.iter_mut().find(|r| (r[0].oy - c.oy).abs() <= tol) {
                row.push(c);
            } else {
                rows.push(vec![c]);
            }
        }

        let mut spans: Vec<Vec<CharInfo>> = Vec::new();
        for mut row in rows {
            row.sort_by(|a, b| a.left.total_cmp(&b.left));
            let mut cur: Vec<CharInfo> = Vec::new();
            for c in row {
                if let Some(last) = cur.last() {
                    let gap = c.left - last.right;
                    let max_gap = (last.fs.max(c.fs) * 1.15).max(10.0);
                    let same_obj = last.object_index == c.object_index;
                    let same_style = last.color == c.color
                        && last.bold == c.bold
                        && last.italic == c.italic
                        && (last.fs - c.fs).abs() <= last.fs.max(c.fs) * 0.14
                        && last.mapped_family == c.mapped_family;
                    if (gap <= max_gap && same_style) || (same_obj && gap <= max_gap * 1.5) {
                        cur.push(c);
                    } else {
                        if !cur.is_empty() {
                            spans.push(cur);
                        }
                        cur = vec![c];
                    }
                } else {
                    cur.push(c);
                }
            }
            if !cur.is_empty() {
                spans.push(cur);
            }
        }

        for sp in spans {
            let flags: Vec<bool> = sp
                .iter()
                .map(|c| {
                    let cn = pdf_rect_to_display_norm(
                        c.left, c.bottom, c.right, c.top, crop_box, rot_deg,
                    );
                    char_overlaps_any_redact(cn, redacts)
                })
                .collect();
            if !flags.iter().any(|&hit| hit) {
                continue;
            }

            let mut pl = f64::INFINITY;
            let mut pb = f64::INFINITY;
            let mut pr = f64::NEG_INFINITY;
            let mut pt = f64::NEG_INFINITY;
            let mut oy_list: Vec<f64> = Vec::with_capacity(sp.len());
            let mut fs_sum = 0.0;
            for c in &sp {
                pl = pl.min(c.left);
                pb = pb.min(c.bottom);
                pr = pr.max(c.right);
                pt = pt.max(c.top);
                oy_list.push(c.oy);
                fs_sum += c.fs;
            }
            oy_list.sort_by(|a, b| a.total_cmp(b));
            let baseline_y_pt = oy_list[oy_list.len() / 2];
            let avg_fs = (fs_sum / (sp.len().max(1) as f64)).clamp(5.0, 96.0);
            let span_norm = pdf_rect_to_display_norm(pl, pb, pr, pt, crop_box, rot_deg);
            let first = &sp[0];
            let orig_font_name = strip_subset_prefix(&first.font_name).to_owned();

            // 1. Emit strip-only entry removing the full overlapped span cleanly.
            seq += 1;
            edits.push(PdfRedactionEdit {
                id: format!("redact-strip-p{page_index}-{seq}"),
                page_index,
                orig_rect: span_norm,
                new_rect: span_norm,
                new_text: String::new(),
                font_size_pt: avg_fs,
                orig_pdf_rect: [pl, pb, pr, pt],
                baseline_y_pt,
                origin_x_pt: pl,
                right_x_pt: pr,
                orig_font_name: orig_font_name.clone(),
                font_family: first.mapped_family.clone(),
                bold: first.bold,
                italic: first.italic,
                color: first.color.clone(),
                is_rtl: false,
            });

            // 2. Partition remaining unredacted characters into surviving vector sub-spans.
            let mut idx = 0usize;
            while idx < sp.len() {
                if flags[idx] {
                    idx += 1;
                    continue;
                }
                let start = idx;
                while idx < sp.len() && !flags[idx] {
                    idx += 1;
                }
                let sub = &sp[start..idx];
                let sub_text = reconstruct_logical_line(sub);
                if sub_text.trim().is_empty() {
                    continue;
                }
                let mut spl = f64::INFINITY;
                let mut spb = f64::INFINITY;
                let mut spr = f64::NEG_INFINITY;
                let mut spt = f64::NEG_INFINITY;
                for c in sub {
                    spl = spl.min(c.left);
                    spb = spb.min(c.bottom);
                    spr = spr.max(c.right);
                    spt = spt.max(c.top);
                }
                let sub_norm = pdf_rect_to_display_norm(spl, spb, spr, spt, crop_box, rot_deg);
                let is_rtl = text_has_rtl(&sub_text);
                let font_family = smart_font_family(
                    &sub[0].font_name,
                    &sub[0].font_family_raw,
                    false,
                    false,
                    is_rtl,
                );
                seq += 1;
                edits.push(PdfRedactionEdit {
                    id: format!("redact-survivor-p{page_index}-{seq}"),
                    page_index,
                    orig_rect: sub_norm,
                    new_rect: sub_norm,
                    new_text: sub_text,
                    font_size_pt: avg_fs,
                    orig_pdf_rect: [spl, spb, spr, spt],
                    baseline_y_pt,
                    origin_x_pt: spl,
                    right_x_pt: spr,
                    orig_font_name: orig_font_name.clone(),
                    font_family,
                    bold: sub[0].bold,
                    italic: sub[0].italic,
                    color: sub[0].color.clone(),
                    is_rtl,
                });
            }
        }
    }

    Ok(edits)
}

fn pdf_point_to_display_norm(px: f64, py: f64, crop_box: [f64; 4], rot_deg: u16) -> (f64, f64) {
    let [bx0, by0, bx1, by1] = crop_box;
    let bw = (bx1 - bx0).max(1.0);
    let bh = (by1 - by0).max(1.0);
    let ux = ((px - bx0) / bw).clamp(0.0, 1.0);
    let uy = ((by1 - py) / bh).clamp(0.0, 1.0);
    match rot_deg % 360 {
        90 => (1.0 - uy, ux),
        180 => (1.0 - ux, 1.0 - uy),
        270 => (uy, 1.0 - ux),
        _ => (ux, uy),
    }
}

fn lopdf_num(obj: &lopdf::Object) -> Option<f64> {
    match obj {
        lopdf::Object::Real(v) => Some(f64::from(*v)),
        lopdf::Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn lopdf_color_hex(obj: &lopdf::Object) -> Option<String> {
    let arr = obj.as_array().ok()?;
    match arr.len() {
        3 => {
            let r = (lopdf_num(&arr[0])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            let g = (lopdf_num(&arr[1])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = (lopdf_num(&arr[2])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some(format_hex_rgb(r, g, b))
        }
        1 => {
            let g = (lopdf_num(&arr[0])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some(format_hex_rgb(g, g, g))
        }
        _ => None,
    }
}

fn decode_pdf_string_bytes(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8(bytes.to_vec())
        .unwrap_or_else(|_| bytes.iter().map(|&b| char::from(b)).collect())
}

fn lopdf_find_inherited_attr(
    doc: &lopdf::Document,
    page_id: lopdf::ObjectId,
    key: &[u8],
) -> Option<lopdf::Object> {
    let mut cur = page_id;
    for _ in 0..16 {
        let dict = doc.get_dictionary(cur).ok()?;
        if let Ok(val) = dict.get(key) {
            return Some(val.clone());
        }
        let parent_ref = dict.get(b"Parent").ok()?.as_reference().ok()?;
        cur = parent_ref;
    }
    None
}

fn inspect_pdf_page_annotations(
    cached: &CachedPdfDoc,
    page_index: usize,
) -> DocResult<PdfPageAnnotationInspection> {
    let doc = match cached.password.as_deref() {
        Some(pw) => lopdf::Document::load_with_password(&cached.path, pw),
        None => lopdf::Document::load(&cached.path),
    }
    .map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF annotations via lopdf: {err}"),
    })?;
    let pages: std::collections::BTreeMap<u32, lopdf::ObjectId> = doc.get_pages();
    let page_ids: Vec<lopdf::ObjectId> = pages.into_values().collect();
    let Some(&page_id) = page_ids.get(page_index) else {
        return Ok(PdfPageAnnotationInspection {
            page_index,
            all_supported: true,
            annotations: Vec::new(),
        });
    };

    let page_box = lopdf_find_inherited_attr(&doc, page_id, b"CropBox")
        .or_else(|| lopdf_find_inherited_attr(&doc, page_id, b"MediaBox"))
        .and_then(|o| o.as_array().ok().cloned())
        .filter(|a| a.len() == 4)
        .and_then(|a| {
            Some([
                lopdf_num(&a[0])?,
                lopdf_num(&a[1])?,
                lopdf_num(&a[2])?,
                lopdf_num(&a[3])?,
            ])
        })
        .unwrap_or([0.0, 0.0, 595.0, 842.0]);
    let rot_deg = lopdf_find_inherited_attr(&doc, page_id, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .map_or(0u16, |v| u16::try_from(v.rem_euclid(360)).unwrap_or(0));

    let Ok(page_dict) = doc.get_dictionary(page_id) else {
        return Ok(PdfPageAnnotationInspection {
            page_index,
            all_supported: true,
            annotations: Vec::new(),
        });
    };
    let annots_arr: Vec<lopdf::Object> = match page_dict.get(b"Annots").ok() {
        Some(lopdf::Object::Array(arr)) => arr.clone(),
        Some(lopdf::Object::Reference(r)) => doc
            .get_object(*r)
            .ok()
            .and_then(|o| o.as_array().ok().cloned())
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let mut out: Vec<PdfExistingAnnotation> = Vec::new();
    let mut all_supported = true;

    for (annot_idx, item) in annots_arr.iter().enumerate() {
        let dict = match item {
            lopdf::Object::Reference(r) => match doc.get_dictionary(*r) {
                Ok(d) => d,
                Err(_) => continue,
            },
            lopdf::Object::Dictionary(d) => d,
            _ => continue,
        };
        let subtype = dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
            .unwrap_or_default();

fn encode_base64_std(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn extract_stamp_ap_png_base64(
    doc: &lopdf::Document,
    annot_dict: &lopdf::Dictionary,
) -> Option<String> {
    let ap_dict = match annot_dict.get(b"AP").ok()? {
        lopdf::Object::Dictionary(d) => d,
        lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok()?,
        _ => return None,
    };
    let n_obj = match ap_dict.get(b"N").ok()? {
        lopdf::Object::Reference(r) => doc.get_object(*r).ok()?,
        other => other,
    };
    let lopdf::Object::Stream(form_stream) = n_obj else {
        return None;
    };
    let res_dict = match form_stream.dict.get(b"Resources").ok()? {
        lopdf::Object::Dictionary(d) => d,
        lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok()?,
        _ => return None,
    };
    let xobj_dict = match res_dict.get(b"XObject").ok()? {
        lopdf::Object::Dictionary(d) => d,
        lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok()?,
        _ => return None,
    };
    for (_, val) in xobj_dict {
        let img_obj = match val {
            lopdf::Object::Reference(r) => match doc.get_object(*r) {
                Ok(o) => o,
                Err(_) => continue,
            },
            other => other,
        };
        let lopdf::Object::Stream(img_stream) = img_obj else {
            continue;
        };
        let is_img = img_stream
            .dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| o.as_name().ok())
            .is_some_and(|n| n == b"Image");
        let is_rgb = img_stream
            .dict
            .get(b"ColorSpace")
            .ok()
            .and_then(|o| o.as_name().ok())
            .is_some_and(|n| n == b"DeviceRGB");
        let bpc = img_stream
            .dict
            .get(b"BitsPerComponent")
            .ok()
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0);
        if !is_img || !is_rgb || bpc != 8 {
            continue;
        }
        let w = u32::try_from(img_stream.dict.get(b"Width").ok()?.as_i64().ok()?).ok()?;
        let h = u32::try_from(img_stream.dict.get(b"Height").ok()?.as_i64().ok()?).ok()?;
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            continue;
        }
        let rgb = img_stream
            .decompressed_content()
            .unwrap_or_else(|_| img_stream.content.clone());
        let px_count = usize::try_from(w).ok()?.checked_mul(usize::try_from(h).ok()?)?;
        if rgb.len() != px_count.checked_mul(3)? {
            continue;
        }
        let alpha_opt: Option<Vec<u8>> = img_stream.dict.get(b"SMask").ok().and_then(|sm| {
            let sm_obj = match sm {
                lopdf::Object::Reference(r) => doc.get_object(*r).ok()?,
                other => other,
            };
            let lopdf::Object::Stream(sm_stream) = sm_obj else {
                return None;
            };
            let bytes = sm_stream
                .decompressed_content()
                .unwrap_or_else(|_| sm_stream.content.clone());
            if bytes.len() == px_count {
                Some(bytes)
            } else {
                None
            }
        });

        let mut rgba = Vec::with_capacity(px_count.saturating_mul(4));
        for i in 0..px_count {
            let base = i * 3;
            rgba.push(rgb[base]);
            rgba.push(rgb[base + 1]);
            rgba.push(rgb[base + 2]);
            rgba.push(alpha_opt.as_ref().map_or(255u8, |a| a[i]));
        }

        let mut png_bytes = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(&mut png_bytes);
        if image::ImageEncoder::write_image(
            encoder,
            &rgba,
            w,
            h,
            image::ExtendedColorType::Rgba8,
        )
        .is_ok()
        {
            return Some(encode_base64_std(&png_bytes));
        }
    }
    None
}

        let mut stamp_png_base64: Option<String> = None;
        let kind = match subtype.as_str() {
            "Highlight" => "highlight",
            "Underline" => "underline",
            "StrikeOut" => "strikeOut",
            "Square" => "rect",
            "Circle" => "ellipse",
            "Line" => "line",
            "Ink" => "ink",
            "FreeText" => "freeText",
            "Text" => "note",
            "Stamp" => {
                if let Some(b64) = extract_stamp_ap_png_base64(&doc, dict) {
                    stamp_png_base64 = Some(b64);
                    "image"
                } else {
                    all_supported = false;
                    continue;
                }
            }
            _ => {
                // Keep PDFium rendering for Form Widgets, Links, external Stamps, etc.
                all_supported = false;
                continue;
            }
        };

        let pdf_rect = dict
            .get(b"Rect")
            .ok()
            .and_then(|o| o.as_array().ok())
            .filter(|a| a.len() == 4)
            .and_then(|a| {
                Some([
                    lopdf_num(&a[0])?,
                    lopdf_num(&a[1])?,
                    lopdf_num(&a[2])?,
                    lopdf_num(&a[3])?,
                ])
            });
        let norm_rect = pdf_rect.map(|r| {
            pdf_rect_to_display_norm(r[0], r[1], r[2], r[3], page_box, rot_deg)
        });

        let color = dict
            .get(b"C")
            .ok()
            .and_then(lopdf_color_hex)
            .unwrap_or_else(|| {
                if kind == "highlight" || kind == "note" {
                    "#f59e0b".to_owned()
                } else {
                    "#111827".to_owned()
                }
            });
        let fill_color = dict.get(b"IC").ok().and_then(lopdf_color_hex);
        let opacity = dict
            .get(b"CA")
            .ok()
            .and_then(lopdf_num)
            .unwrap_or(if kind == "highlight" { 0.35 } else { 1.0 })
            .clamp(0.05, 1.0);
        let stroke_width = dict
            .get(b"BS")
            .ok()
            .and_then(|o| match o {
                lopdf::Object::Dictionary(d) => Some(d),
                lopdf::Object::Reference(r) => doc.get_dictionary(*r).ok(),
                _ => None,
            })
            .and_then(|bs| bs.get(b"W").ok().and_then(lopdf_num))
            .unwrap_or(2.0)
            .clamp(0.5, 16.0);

        let id = dict
            .get(b"NM")
            .ok()
            .and_then(|o| match o {
                lopdf::Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                _ => None,
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("existing-p{page_index}-a{annot_idx}"));

        let text = dict.get(b"Contents").ok().and_then(|o| match o {
            lopdf::Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
            _ => None,
        });

        let mut points: Vec<PdfExistingPoint> = Vec::new();
        let mut arrow_end: Option<bool> = None;
        if kind == "line" {
            if let Some(arr) = dict.get(b"L").ok().and_then(|o| o.as_array().ok())
                && arr.len() >= 4
                && let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                    lopdf_num(&arr[0]),
                    lopdf_num(&arr[1]),
                    lopdf_num(&arr[2]),
                    lopdf_num(&arr[3]),
                )
            {
                let p0 = pdf_point_to_display_norm(x0, y0, page_box, rot_deg);
                let p1 = pdf_point_to_display_norm(x1, y1, page_box, rot_deg);
                points.push(PdfExistingPoint { x: p0.0, y: p0.1 });
                points.push(PdfExistingPoint { x: p1.0, y: p1.1 });
            }
            if let Some(le) = dict.get(b"LE").ok().and_then(|o| o.as_array().ok())
                && le.len() >= 2
                && let Ok(name) = le[1].as_name()
            {
                arrow_end = Some(name != b"None");
            }
        } else if kind == "ink"
            && let Some(ink_list) = dict.get(b"InkList").ok().and_then(|o| o.as_array().ok())
            && let Some(first_stroke) = ink_list.first().and_then(|o| o.as_array().ok())
        {
            for pair in first_stroke.as_chunks::<2>().0 {
                if let (Some(px), Some(py)) = (lopdf_num(&pair[0]), lopdf_num(&pair[1])) {
                    let dp = pdf_point_to_display_norm(px, py, page_box, rot_deg);
                    points.push(PdfExistingPoint { x: dp.0, y: dp.1 });
                }
            }
        }

        // Parse optional lossless PinPaneMeta JSON if saved by PinPane v0.5.2+.
        let meta_obj: Option<serde_json::Map<String, serde_json::Value>> = dict
            .get(b"PinPaneMeta")
            .ok()
            .and_then(|o| match o {
                lopdf::Object::String(b, _) => serde_json::from_slice::<serde_json::Value>(b).ok(),
                _ => None,
            })
            .and_then(|v| v.as_object().cloned());

        let meta_str = |k: &str| -> Option<String> {
            meta_obj
                .as_ref()
                .and_then(|m| m.get(k))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        };
        let meta_f64 = |k: &str| -> Option<f64> {
            meta_obj
                .as_ref()
                .and_then(|m| m.get(k))
                .and_then(serde_json::Value::as_f64)
        };
        let meta_bool = |k: &str| -> Option<bool> {
            meta_obj
                .as_ref()
                .and_then(|m| m.get(k))
                .and_then(serde_json::Value::as_bool)
        };

        out.push(PdfExistingAnnotation {
            id,
            page_index,
            orig_page_index: page_index,
            existing_annot_index: annot_idx,
            kind: kind.to_owned(),
            color,
            opacity,
            stroke_width,
            rect: if kind == "line" || kind == "ink" {
                None
            } else {
                norm_rect
            },
            points,
            text,
            font_size: meta_f64("fontSize").or(if kind == "freeText" { Some(14.0) } else { None }),
            fill_color: meta_str("fillColor").or(fill_color),
            border_color: meta_str("borderColor"),
            font_family: meta_str("fontFamily"),
            bold: meta_bool("bold"),
            italic: meta_bool("italic"),
            underline: meta_bool("underline"),
            strikethrough: meta_bool("strikethrough"),
            align: meta_str("align"),
            direction: meta_str("direction"),
            line_height: meta_f64("lineHeight"),
            arrow_end: meta_bool("arrowEnd").or(arrow_end),
            stamp_png_base64,
        });
    }

    Ok(PdfPageAnnotationInspection {
        page_index,
        all_supported,
        annotations: out,
    })
}

fn resolve_field_attr<'a>(
    doc: &'a lopdf::Document,
    dict: &'a lopdf::Dictionary,
    key: &[u8],
) -> Option<&'a lopdf::Object> {
    let mut cur = dict;
    for _ in 0..8 {
        if let Ok(obj) = cur.get(key) {
            return Some(obj);
        }
        let parent_ref = cur.get(b"Parent").ok()?.as_reference().ok()?;
        cur = doc.get_dictionary(parent_ref).ok()?;
    }
    None
}

fn resolve_full_field_name(doc: &lopdf::Document, dict: &lopdf::Dictionary) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut cur = dict;
    for _ in 0..8 {
        if let Ok(lopdf::Object::String(bytes, _)) = cur.get(b"T") {
            let s = decode_pdf_string_bytes(bytes);
            if !s.trim().is_empty() {
                parts.push(s);
            }
        }
        let Ok(parent_ref) = cur.get(b"Parent").and_then(|o| o.as_reference()) else {
            break;
        };
        let Ok(parent_dict) = doc.get_dictionary(parent_ref) else {
            break;
        };
        cur = parent_dict;
    }
    parts.reverse();
    parts.join(".")
}

fn parse_da_font_size(da: &str) -> f64 {
    let tokens: Vec<&str> = da.split_whitespace().collect();
    for win in tokens.windows(2) {
        if win[1] == "Tf"
            && let Ok(sz) = win[0].parse::<f64>()
            && sz > 1.0
        {
            return sz.clamp(6.0, 48.0);
        }
    }
    11.0
}

fn detect_widget_on_state(doc: &lopdf::Document, dict: &lopdf::Dictionary) -> String {
    let ap_dict = match dict.get(b"AP").ok() {
        Some(lopdf::Object::Dictionary(d)) => Some(d),
        Some(lopdf::Object::Reference(r)) => doc.get_dictionary(*r).ok(),
        _ => None,
    };
    if let Some(ap) = ap_dict {
        let n_dict = match ap.get(b"N").ok() {
            Some(lopdf::Object::Dictionary(d)) => Some(d),
            Some(lopdf::Object::Reference(r)) => doc.get_dictionary(*r).ok(),
            _ => None,
        };
        if let Some(nd) = n_dict {
            for (k, _) in nd {
                let name = String::from_utf8_lossy(k);
                if name != "Off" {
                    return name.into_owned();
                }
            }
        }
    }
    "Yes".to_owned()
}

fn inspect_pdf_document_forms(cached: &CachedPdfDoc) -> DocResult<Vec<PdfFormFieldInfo>> {
    let doc = match cached.password.as_deref() {
        Some(pw) => lopdf::Document::load_with_password(&cached.path, pw),
        None => lopdf::Document::load(&cached.path),
    }
    .map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for form inspection: {err}"),
    })?;
    let pages = doc.get_pages();
    let mut out: Vec<PdfFormFieldInfo> = Vec::new();

    for (page_index, (_, &page_id)) in pages.iter().enumerate() {
        let page_box = lopdf_find_inherited_attr(&doc, page_id, b"CropBox")
            .or_else(|| lopdf_find_inherited_attr(&doc, page_id, b"MediaBox"))
            .and_then(|o| o.as_array().ok().cloned())
            .filter(|a| a.len() == 4)
            .and_then(|a| {
                Some([
                    lopdf_num(&a[0])?,
                    lopdf_num(&a[1])?,
                    lopdf_num(&a[2])?,
                    lopdf_num(&a[3])?,
                ])
            })
            .unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let rot_deg = lopdf_find_inherited_attr(&doc, page_id, b"Rotate")
            .and_then(|o| o.as_i64().ok())
            .map_or(0u16, |v| u16::try_from(v.rem_euclid(360)).unwrap_or(0));

        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let annots_arr: Vec<lopdf::Object> = match page_dict.get(b"Annots").ok() {
            Some(lopdf::Object::Array(arr)) => arr.clone(),
            Some(lopdf::Object::Reference(r)) => doc
                .get_object(*r)
                .ok()
                .and_then(|o| o.as_array().ok().cloned())
                .unwrap_or_default(),
            _ => Vec::new(),
        };

        for (annot_idx, item) in annots_arr.iter().enumerate() {
            let dict = match item {
                lopdf::Object::Reference(r) => match doc.get_dictionary(*r) {
                    Ok(d) => d,
                    Err(_) => continue,
                },
                lopdf::Object::Dictionary(d) => d,
                _ => continue,
            };
            let is_widget = dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                .is_some_and(|n| n == b"Widget");
            if !is_widget {
                continue;
            }
            let Some(ft_name) = resolve_field_attr(&doc, dict, b"FT")
                .and_then(|o| o.as_name().ok())
                .map(|n| String::from_utf8_lossy(n).into_owned())
            else {
                continue;
            };
            let Some(pdf_rect) = dict
                .get(b"Rect")
                .ok()
                .and_then(|o| o.as_array().ok())
                .filter(|a| a.len() == 4)
                .and_then(|a| {
                    Some([
                        lopdf_num(&a[0])?,
                        lopdf_num(&a[1])?,
                        lopdf_num(&a[2])?,
                        lopdf_num(&a[3])?,
                    ])
                })
            else {
                continue;
            };
            let norm_rect = pdf_rect_to_display_norm(
                pdf_rect[0],
                pdf_rect[1],
                pdf_rect[2],
                pdf_rect[3],
                page_box,
                rot_deg,
            );
            if norm_rect[2] < 0.004 || norm_rect[3] < 0.004 {
                continue;
            }

            let ff = resolve_field_attr(&doc, dict, b"Ff")
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0);
            let read_only = (ff & 1) != 0;
            let field_name = {
                let resolved = resolve_full_field_name(&doc, dict);
                if resolved.is_empty() {
                    format!("field_p{page_index}_a{annot_idx}")
                } else {
                    resolved
                }
            };
            let id = format!("form-p{page_index}-a{annot_idx}");

            let raw_val = resolve_field_attr(&doc, dict, b"V").and_then(|o| match o {
                lopdf::Object::String(b, _) => Some(decode_pdf_string_bytes(b)),
                lopdf::Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
                _ => None,
            });
            let da_str = resolve_field_attr(&doc, dict, b"DA").and_then(|o| match o {
                lopdf::Object::String(b, _) => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            });
            let font_size_pt = da_str.as_deref().map_or(11.0, parse_da_font_size);
            let align = match resolve_field_attr(&doc, dict, b"Q")
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0)
            {
                1 => "center",
                2 => "right",
                _ => "left",
            }
            .to_owned();

            match ft_name.as_str() {
                "Tx" => {
                    let multiline = (ff & (1 << 12)) != 0;
                    let max_len = resolve_field_attr(&doc, dict, b"MaxLen")
                        .and_then(|o| o.as_i64().ok())
                        .and_then(|v| usize::try_from(v).ok())
                        .filter(|&v| v > 0);
                    out.push(PdfFormFieldInfo {
                        id,
                        page_index,
                        annot_index: annot_idx,
                        field_name,
                        kind: "text".to_owned(),
                        rect: norm_rect,
                        value: raw_val.unwrap_or_default(),
                        checked: false,
                        on_state: String::new(),
                        options: Vec::new(),
                        multiline,
                        read_only,
                        max_len,
                        font_size_pt,
                        align,
                    });
                }
                "Btn" => {
                    let is_push = (ff & (1 << 16)) != 0;
                    if is_push {
                        continue;
                    }
                    let is_radio = (ff & (1 << 15)) != 0;
                    let on_state = detect_widget_on_state(&doc, dict);
                    let as_name = dict
                        .get(b"AS")
                        .ok()
                        .and_then(|o| o.as_name().ok())
                        .map(|n| String::from_utf8_lossy(n).into_owned());
                    let active_state = as_name.or(raw_val);
                    let checked = active_state
                        .as_deref()
                        .is_some_and(|s| !s.is_empty() && s != "Off" && s == on_state);
                    out.push(PdfFormFieldInfo {
                        id,
                        page_index,
                        annot_index: annot_idx,
                        field_name,
                        kind: if is_radio { "radio" } else { "checkbox" }.to_owned(),
                        rect: norm_rect,
                        value: if checked { on_state.clone() } else { String::new() },
                        checked,
                        on_state,
                        options: Vec::new(),
                        multiline: false,
                        read_only,
                        max_len: None,
                        font_size_pt,
                        align,
                    });
                }
                "Ch" => {
                    let mut options: Vec<String> = Vec::new();
                    if let Some(opt_obj) = resolve_field_attr(&doc, dict, b"Opt") {
                        let arr_opt = match opt_obj {
                            lopdf::Object::Array(a) => Some(a),
                            lopdf::Object::Reference(r) => {
                                doc.get_object(*r).ok().and_then(|o| o.as_array().ok())
                            }
                            _ => None,
                        };
                        if let Some(arr) = arr_opt {
                            for entry in arr {
                                match entry {
                                    lopdf::Object::String(b, _) => {
                                        options.push(decode_pdf_string_bytes(b));
                                    }
                                    lopdf::Object::Array(pair) => {
                                        if let Some(lopdf::Object::String(b, _)) =
                                            pair.get(1).or_else(|| pair.first())
                                        {
                                            options.push(decode_pdf_string_bytes(b));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    out.push(PdfFormFieldInfo {
                        id,
                        page_index,
                        annot_index: annot_idx,
                        field_name,
                        kind: "choice".to_owned(),
                        rect: norm_rect,
                        value: raw_val.unwrap_or_default(),
                        checked: false,
                        on_state: String::new(),
                        options,
                        multiline: false,
                        read_only,
                        max_len: None,
                        font_size_pt,
                        align,
                    });
                }
                _ => {}
            }
        }
    }

    Ok(out)
}

fn find_pdf_text_occurrences(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    query: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> DocResult<Vec<PdfTextMatchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let needle_chars: Vec<char> = if case_sensitive {
        trimmed.chars().collect()
    } else {
        trimmed.to_lowercase().chars().collect()
    };
    if needle_chars.is_empty() {
        return Ok(Vec::new());
    }

    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for occurrence search: {err}"),
    })?;
    let pages = doc.pages();
    let mut hits: Vec<PdfTextMatchHit> = Vec::new();

    for p_idx in 0..pages.len() {
        let Ok(page) = pages.get(p_idx) else {
            continue;
        };
        let Ok(page_text) = page.text() else {
            continue;
        };
        let crop_box = page_crop_box(&page);
        let rot_deg = page_inherent_rot_deg(&page);

        struct PageCharEntry {
            orig: char,
            norm: char,
            bounds: Option<[f64; 4]>,
        }
        let mut entries: Vec<PageCharEntry> = Vec::new();
        for ch in page_text.chars().iter() {
            let Some(c) = ch.unicode_char() else {
                continue;
            };
            if c == '\r' {
                continue;
            }
            let b_opt = ch
                .loose_bounds()
                .or_else(|_| ch.tight_bounds())
                .ok()
                .map(|r| {
                    [
                        f64::from(r.left().value),
                        f64::from(r.bottom().value),
                        f64::from(r.right().value),
                        f64::from(r.top().value),
                    ]
                })
                .filter(|b| b[2] > b[0] && b[3] > b[1]);

            if case_sensitive {
                entries.push(PageCharEntry {
                    orig: c,
                    norm: c,
                    bounds: b_opt,
                });
            } else {
                for lc in c.to_lowercase() {
                    entries.push(PageCharEntry {
                        orig: c,
                        norm: lc,
                        bounds: b_opt,
                    });
                }
            }
        }

        let n_len = needle_chars.len();
        if entries.len() < n_len {
            continue;
        }
        let page_index = usize::try_from(p_idx).unwrap_or(0);
        let mut i = 0usize;
        while i + n_len <= entries.len() {
            let matched = (0..n_len).all(|k| entries[i + k].norm == needle_chars[k]);
            if !matched {
                i += 1;
                continue;
            }
            if whole_word {
                let left_ok = i == 0 || !entries[i - 1].orig.is_alphanumeric();
                let right_ok =
                    i + n_len >= entries.len() || !entries[i + n_len].orig.is_alphanumeric();
                if !left_ok || !right_ok {
                    i += 1;
                    continue;
                }
            }

            let matched_text: String = entries[i..i + n_len].iter().map(|e| e.orig).collect();
            let snip_start = i.saturating_sub(26);
            let snip_end = (i + n_len + 26).min(entries.len());
            let snippet: String = entries[snip_start..snip_end]
                .iter()
                .map(|e| if e.orig == '\n' { ' ' } else { e.orig })
                .collect::<String>()
                .trim()
                .to_owned();

            // Group char boxes by visual line so matches wrapping across a line break emit clean rects.
            let mut line_boxes: Vec<[f64; 4]> = Vec::new();
            for entry in &entries[i..i + n_len] {
                let Some(b) = entry.bounds else {
                    continue;
                };
                if let Some(last) = line_boxes.last_mut() {
                    let cy_last = (last[1] + last[3]) * 0.5;
                    let cy_cur = (b[1] + b[3]) * 0.5;
                    let h_ref = (last[3] - last[1]).max(b[3] - b[1]).max(6.0);
                    if (cy_cur - cy_last).abs() <= h_ref * 0.65 {
                        last[0] = last[0].min(b[0]);
                        last[1] = last[1].min(b[1]);
                        last[2] = last[2].max(b[2]);
                        last[3] = last[3].max(b[3]);
                    } else {
                        line_boxes.push(b);
                    }
                } else {
                    line_boxes.push(b);
                }
            }

            for lb in line_boxes {
                let nr = pdf_rect_to_display_norm(lb[0], lb[1], lb[2], lb[3], crop_box, rot_deg);
                let pad_x = 0.0015;
                let pad_y = 0.001;
                let x = (nr[0] - pad_x).max(0.0);
                let y = (nr[1] - pad_y).max(0.0);
                let w = (nr[2] + pad_x * 2.0).min(1.0 - x);
                let h = (nr[3] + pad_y * 2.0).min(1.0 - y);
                hits.push(PdfTextMatchHit {
                    page_index,
                    rect: [x, y, w, h],
                    matched_text: matched_text.clone(),
                    snippet: snippet.clone(),
                });
            }

            i += n_len;
        }
    }

    Ok(hits)
}

/// Surgical PDF page deletion (M5) backed by `lopdf` and crash-safe `AtomicFileWriter`.
pub fn delete_pages_atomic(path: &Path, one_based_pages: &[u32], create_backup: bool) -> DocResult<()> {
    let mut doc = lopdf::Document::load(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF via lopdf: {err}"),
    })?;
    doc.delete_pages(one_based_pages);
    doc.prune_objects();

    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|err| DocError::EngineFailure {
        detail: format!("failed serializing modified PDF: {err}"),
    })?;
    AtomicFileWriter::write_atomic(path, &out, create_backup)
}

fn export_pdf_page_image(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
    dpi: u16,
    format: &str,
    jpeg_quality: u8,
) -> DocResult<Vec<u8>> {
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading PDF for image export: {err}"),
    })?;
    let index_i32 = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;
    let page = doc
        .pages()
        .get(index_i32)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("page {page_index} unavailable: {err}"),
        })?;

    let w_pt = f64::from(page.width().value.max(72.0));
    let target_w = ((w_pt / 72.0) * f64::from(dpi.clamp(72, 300)))
        .round()
        .clamp(300.0, 4096.0) as i32;
    let config = PdfRenderConfig::new()
        .set_target_width(target_w)
        .render_annotations(true)
        .render_form_data(true);
    let bitmap = page
        .render_with_config(&config)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("PDFium export render failed on page {page_index}: {err}"),
        })?;
    let width = u32::try_from(bitmap.width()).unwrap_or(1);
    let height = u32::try_from(bitmap.height()).unwrap_or(1);
    let img = bitmap.as_image().map_err(|err| DocError::EngineFailure {
        detail: format!("failed converting PDF bitmap to image: {err}"),
    })?;

    let mut out = Vec::new();
    if format.eq_ignore_ascii_case("jpeg") || format.eq_ignore_ascii_case("jpg") {
        let rgb = img.to_rgb8();
        JpegEncoder::new_with_quality(Cursor::new(&mut out), jpeg_quality.clamp(60, 100))
            .write_image(rgb.as_raw(), width, height, image::ExtendedColorType::Rgb8)
            .map_err(|err| DocError::EngineFailure {
                detail: format!("failed encoding JPEG image: {err}"),
            })?;
    } else {
        let rgba = img.to_rgba8();
        PngEncoder::new_with_quality(
            Cursor::new(&mut out),
            CompressionType::Default,
            FilterType::Adaptive,
        )
        .write_image(rgba.as_raw(), width, height, image::ExtendedColorType::Rgba8)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("failed encoding PNG image: {err}"),
        })?;
    }
    Ok(out)
}

fn encode_base64_standard(data: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(char::from(TABLE[usize::from(b0 >> 2)]));
        out.push(char::from(
            TABLE[usize::from(((b0 & 0x03) << 4) | (b1 >> 4))],
        ));
        if chunk.len() > 1 {
            out.push(char::from(
                TABLE[usize::from(((b1 & 0x0F) << 2) | (b2 >> 6))],
            ));
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[usize::from(b2 & 0x3F)]));
        } else {
            out.push('=');
        }
    }
    out
}

fn compare_rgba_frames(
    left: &RenderedRgbaFrame,
    right: &RenderedRgbaFrame,
    build_overlay: bool,
) -> (u64, u64, Option<Vec<u8>>) {
    let w = left.width.max(1);
    let h = left.height.max(1);
    let rw = right.width.max(1);
    let rh = right.height.max(1);
    let total = u64::from(w) * u64::from(h);
    let mut changed: u64 = 0;
    let mut overlay = if build_overlay {
        vec![0u8; (w as usize) * (h as usize) * 4]
    } else {
        Vec::new()
    };

    for y in 0..h {
        let ry = ((u64::from(y) * u64::from(rh)) / u64::from(h)).min(u64::from(rh - 1)) as u32;
        for x in 0..w {
            let rx = ((u64::from(x) * u64::from(rw)) / u64::from(w)).min(u64::from(rw - 1)) as u32;
            let li = ((y as usize) * (w as usize) + (x as usize)) * 4;
            let ri = ((ry as usize) * (rw as usize) + (rx as usize)) * 4;
            if li + 2 < left.rgba.len() && ri + 2 < right.rgba.len() {
                let dr = left.rgba[li].abs_diff(right.rgba[ri]);
                let dg = left.rgba[li + 1].abs_diff(right.rgba[ri + 1]);
                let db = left.rgba[li + 2].abs_diff(right.rgba[ri + 2]);
                if u16::from(dr) + u16::from(dg) + u16::from(db) > 36 {
                    changed += 1;
                    if build_overlay {
                        overlay[li] = 236;
                        overlay[li + 1] = 72;
                        overlay[li + 2] = 153;
                        overlay[li + 3] = 215;
                    }
                }
            }
        }
    }

    let overlay_opt = if build_overlay && changed > 0 {
        Some(overlay)
    } else {
        None
    };
    (changed, total, overlay_opt)
}

fn compare_pdf_documents_summary_impl(
    pdfium: &Pdfium,
    left_doc: &CachedPdfDoc,
    right_doc: &CachedPdfDoc,
) -> DocResult<PdfDocumentDiffSummary> {
    let ldoc = load_pdf_readonly(pdfium, left_doc).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading left PDF for diff: {err}"),
    })?;
    let rdoc = load_pdf_readonly(pdfium, right_doc).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed loading right PDF for diff: {err}"),
    })?;
    let left_page_count = usize::try_from(ldoc.pages().len()).unwrap_or(0);
    let right_page_count = usize::try_from(rdoc.pages().len()).unwrap_or(0);
    drop(ldoc);
    drop(rdoc);

    let compared_pages = left_page_count.min(right_page_count);
    let mut changed_pages = Vec::new();
    let mut page_diff_percents = Vec::with_capacity(compared_pages);

    for page_index in 0..compared_pages {
        let lf = render_pdf_page_rgba(pdfium, left_doc, page_index, 360)?;
        let rf = render_pdf_page_rgba(pdfium, right_doc, page_index, 360)?;
        let (changed, total, _) = compare_rgba_frames(&lf, &rf, false);
        let pct = if total > 0 {
            ((changed as f64) * 100.0 / (total as f64) * 100.0).round() / 100.0
        } else {
            0.0
        };
        if changed > 0 && pct >= 0.01 {
            changed_pages.push(page_index);
        }
        page_diff_percents.push(pct);
    }

    Ok(PdfDocumentDiffSummary {
        left_page_count,
        right_page_count,
        compared_pages,
        changed_pages,
        page_diff_percents,
    })
}

fn render_pdf_page_diff_impl(
    pdfium: &Pdfium,
    left_doc: &CachedPdfDoc,
    right_doc: &CachedPdfDoc,
    page_index: usize,
    target_width_px: u32,
) -> DocResult<PdfPageDiffResult> {
    let lf = render_pdf_page_rgba(pdfium, left_doc, page_index, target_width_px)?;
    let rf = render_pdf_page_rgba(pdfium, right_doc, page_index, target_width_px)?;
    let (changed, total, overlay_opt) = compare_rgba_frames(&lf, &rf, true);
    let diff_percent = if total > 0 {
        ((changed as f64) * 100.0 / (total as f64) * 100.0).round() / 100.0
    } else {
        0.0
    };

    let diff_png_base64 = if let Some(overlay) = overlay_opt {
        let mut png_bytes = Vec::new();
        PngEncoder::new_with_quality(
            Cursor::new(&mut png_bytes),
            CompressionType::Fast,
            FilterType::NoFilter,
        )
        .write_image(&overlay, lf.width, lf.height, image::ExtendedColorType::Rgba8)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("failed encoding diff PNG overlay: {err}"),
        })?;
        Some(encode_base64_standard(&png_bytes))
    } else {
        None
    };

    Ok(PdfPageDiffResult {
        page_index,
        diff_percent,
        changed_pixel_count: changed,
        total_pixel_count: total,
        width: lf.width,
        height: lf.height,
        diff_png_base64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn shared_test_actor() -> Result<Option<PdfActorHandle>, DocError> {
        static ACTOR: OnceLock<Option<PdfActorHandle>> = OnceLock::new();
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let res_dir = manifest_dir
            .join("..")
            .join("..")
            .join("src-tauri")
            .join("resources");
        let library = res_dir.join(PdfiumLocator::library_filename());
        if !library.is_file() {
            return Err(DocError::EngineFailure {
                detail: format!(
                    "PDFium is missing at {}; run scripts/fetch-pdfium first",
                    library.display()
                ),
            });
        }
        if let Some(existing) = ACTOR.get() {
            return Ok(existing.clone());
        }
        let spawned = PdfActorHandle::spawn(PdfiumLocator {
            resource_dir: Some(res_dir),
        })?;
        Ok(ACTOR.get_or_init(|| Some(spawned)).clone())
    }

    #[test]
    fn locator_lists_expected_platform_filename() {
        let name = PdfiumLocator::library_filename();
        assert!(!name.is_empty());
        assert!(name.contains("pdfium"));
    }

    #[test]
    fn normalizes_rotations_to_right_angles() {
        assert_eq!(normalize_rotation(0), 0);
        assert_eq!(normalize_rotation(90), 90);
        assert_eq!(normalize_rotation(180), 180);
        assert_eq!(normalize_rotation(270), 270);
        assert_eq!(normalize_rotation(360), 0);
        assert_eq!(normalize_rotation(45), 0);
    }

    #[test]
    fn stale_generation_is_rejected_before_rendering() -> Result<(), Box<dyn std::error::Error>> {
        let handle = PdfActorHandle::spawn(PdfiumLocator::default())?;
        let gen1 = handle.next_generation();
        let gen2 = handle.next_generation();
        assert!(gen2 > gen1);

        let res = handle.render_page("missing".to_owned(), 0, 800, 0, gen1);
        assert!(matches!(res, Err(DocError::RenderCancelled)));
        Ok(())
    }

    #[test]
    fn lopdf_deletes_page_atomically_and_pdfium_inspects_dims_rotates_and_searches()
    -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, content::Content, dictionary};

        let dir = std::env::temp_dir().join(format!("pinpane_pdf_e2e_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let pdf_path = dir.join("sample.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::new();
        for _ in 0..2 {
            let content_id = doc.add_object(Stream::new(
                Dictionary::new(),
                Content { operations: vec![] }.encode()?,
            ));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Contents" => content_id,
            });
            kids.push(Object::Reference(page_id));
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 2,
                "Kids" => kids,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(&pdf_path)?;

        if let Some(actor) = shared_test_actor()? {
            let meta = actor.open_document("test-pdf".to_owned(), pdf_path.clone())?;
            assert_eq!(meta.page_count, 2);
            assert_eq!(meta.page_dimensions.len(), 2);
            assert!((meta.page_dimensions[0].width_pt - 612.0).abs() < 1.0);
            assert!((meta.page_dimensions[0].height_pt - 792.0).abs() < 1.0);

            let generation = actor.next_generation();
            let frame = actor.render_page("test-pdf".to_owned(), 0, 600, 0, generation)?;
            assert!(frame.data.starts_with(b"\x89PNG\r\n\x1a\n"));

            let rotated = actor.render_page("test-pdf".to_owned(), 0, 600, 90, generation)?;
            assert!(rotated.width > rotated.height);

            let hits = actor.search_document_pages("test-pdf".to_owned(), "nonexistent".to_owned())?;
            assert!(hits.is_empty());

            delete_pages_atomic(&pdf_path, &[2], true)?;
            let reloaded_meta = actor.reload_document("test-pdf".to_owned(), pdf_path.clone())?;
            assert_eq!(reloaded_meta.page_count, 1);

            actor.close_document("test-pdf".to_owned());
        } else {
            delete_pages_atomic(&pdf_path, &[2], true)?;
        }

        let reloaded = Document::load(&pdf_path)?;
        assert_eq!(reloaded.get_pages().len(), 1);
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn inspect_text_blocks_and_strip_text_objects_via_pdfium()
    -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, dictionary};

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };

        let dir = std::env::temp_dir().join(format!("pinpane_pdf_strip_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let pdf_path = dir.join("two_lines.pdf");
        let stripped_path = dir.join("stripped.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let content_bytes = b"BT /F1 16 Tf 0 0 0 rg 72 700 Td (Original First Line) Tj ET\nBT /F1 16 Tf 0 0 0 rg 72 600 Td (Keep Second Line) Tj ET\n".to_vec();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), content_bytes));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => resources_id,
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![Object::Reference(page_id)],
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(&pdf_path)?;

        let _meta = actor.open_document("strip-test".to_owned(), pdf_path)?;
        let inspection = actor.inspect_page_text_blocks("strip-test".to_owned(), 0)?;
        assert!(!inspection.is_scanned_hint);
        assert_eq!(inspection.blocks.len(), 2);
        let first_block = inspection
            .blocks
            .iter()
            .find(|b| b.text.contains("Original First Line"))
            .ok_or("missing Original First Line block")?;
        assert!(!first_block.object_indices.is_empty());
        assert_eq!(first_block.bg_color, "#ffffff");

        let mut removals = HashMap::new();
        removals.insert(0usize, first_block.object_indices.clone());
        let removed = actor.strip_text_objects_to_temp(
            "strip-test".to_owned(),
            removals,
            HashMap::new(),
            stripped_path.clone(),
        )?;
        assert!(removed >= 1);

        let _ = actor.open_document("stripped-doc".to_owned(), stripped_path)?;
        let remaining_text = actor.extract_page_text("stripped-doc".to_owned(), 0)?;
        assert!(
            !remaining_text.contains("Original First Line"),
            "stripped text must not remain in PDF: {remaining_text}"
        );
        assert!(
            remaining_text.contains("Keep Second Line"),
            "untouched text must remain in PDF: {remaining_text}"
        );

        actor.close_document("strip-test".to_owned());
        actor.close_document("stripped-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn pdfium_extracts_arabic_and_english_from_invisible_type0_tounicode_layer()
    -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, StringFormat, dictionary};

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };

        let dir = std::env::temp_dir().join(format!("pinpane_pdf_tounicode_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let pdf_path = dir.join("unicode_3tr.pdf");

        let sample = "تقرير مالي PinPane 2026";
        // Match pack-pdf's visual-order RTL encoding so PDFium BiDi extraction returns logical Arabic.
        let visual_sample = format!(
            "{} PinPane 2026",
            "تقرير مالي".chars().rev().collect::<String>()
        );
        let mut units: Vec<u16> = sample.encode_utf16().collect();
        units.sort_unstable();
        units.dedup();

        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /PinPane-Identity-UCS def\n/CMapType 2 def\n\
             1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        cmap.push_str(&format!("{} beginbfchar\n", units.len()));
        for u in &units {
            cmap.push_str(&format!("<{u:04X}> <{u:04X}>\n"));
        }
        cmap.push_str("endbfchar\nendcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let cmap_id = doc.add_object(Object::Stream(Stream::new(Dictionary::new(), cmap.into_bytes())));
        let fd_id = doc.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => "PinPaneUnicode",
            "Flags" => 32,
            "FontBBox" => vec![0.into(), (-200).into(), 1000.into(), 900.into()],
            "ItalicAngle" => 0,
            "Ascent" => 800,
            "Descent" => -200,
            "CapHeight" => 700,
            "StemV" => 80,
        });
        let cid_sys = dictionary! {
            "Registry" => Object::String(b"Adobe".to_vec(), StringFormat::Literal),
            "Ordering" => Object::String(b"Identity".to_vec(), StringFormat::Literal),
            "Supplement" => 0,
        };
        let cid_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "CIDFontType2",
            "BaseFont" => "PinPaneUnicode",
            "CIDSystemInfo" => cid_sys,
            "FontDescriptor" => fd_id,
            "DW" => 500,
        });
        let type0_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => "PinPaneUnicode",
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![Object::Reference(cid_id)],
            "ToUnicode" => cmap_id,
        });

        let mut hex = String::new();
        for u in visual_sample.encode_utf16() {
            hex.push_str(&format!("{u:04X}"));
        }
        let stream_ops = format!("q BT /PinUniF0 14.00 Tf 3 Tr 72.00 700.00 Td <{hex}> Tj ET Q\n");
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream_ops.into_bytes()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "PinUniF0" => type0_id } },
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![Object::Reference(page_id)],
            }),
        );
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        doc.save(&pdf_path)?;

        let _ = actor.open_document("uni-doc".to_owned(), pdf_path)?;
        let extracted = actor.extract_page_text("uni-doc".to_owned(), 0)?;
        assert!(
            extracted.contains("PinPane"),
            "English text must be extracted from 3 Tr layer: {extracted}"
        );
        assert!(
            extracted.contains("تقرير"),
            "Arabic text must be extracted from 3 Tr layer: {extracted}"
        );
        let hits = actor.search_document_pages("uni-doc".to_owned(), "تقرير".to_owned())?;
        assert_eq!(hits, vec![0]);

        actor.close_document("uni-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v052_annot_search_inspect_and_redaction_survivors() -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, StringFormat, dictionary};

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };
        let dir = std::env::temp_dir().join(format!(
            "pinpane-engine-pdf-v052-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let pdf_path = dir.join("v052_test.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 72 700 Td (Alpha SECRET Omega) Tj ET\n".to_vec(),
        ));

        let hl_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Highlight",
            "Rect" => vec![72.into(), 695.into(), 200.into(), 715.into()],
            "C" => vec![Object::Real(1.0), Object::Real(0.88), Object::Real(0.28)],
            "CA" => Object::Real(0.42),
        });
        let ft_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "FreeText",
            "Rect" => vec![72.into(), 580.into(), 280.into(), 640.into()],
            "Contents" => Object::String(b"UniqueFreeTextNeedle42".to_vec(), StringFormat::Literal),
            "PinPaneMeta" => Object::String(
                br##"{"fontFamily":"sans","fontSize":13,"borderColor":"#f59e0b","fillColor":"#fef3c7"}"##.to_vec(),
                StringFormat::Literal,
            ),
        });
        let mut utf16_note = vec![0xFEu8, 0xFFu8];
        for u in "ملاحظة لاصقة PinNote99".encode_utf16() {
            utf16_note.extend_from_slice(&u.to_be_bytes());
        }
        let note_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Text",
            "Rect" => vec![300.into(), 580.into(), 320.into(), 600.into()],
            "Contents" => Object::String(utf16_note, StringFormat::Literal),
        });
        let ink_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Ink",
            "Rect" => vec![72.into(), 480.into(), 200.into(), 520.into()],
            "InkList" => vec![Object::Array(vec![
                Object::Real(80.0),
                Object::Real(490.0),
                Object::Real(140.0),
                Object::Real(510.0),
                Object::Real(190.0),
                Object::Real(495.0),
            ])],
        });
        let smask_id = doc.add_object(Object::Stream(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            vec![255, 200, 150, 100],
        )));
        let img_xobj_id = doc.add_object(Object::Stream(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => 2,
                "Height" => 2,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "SMask" => Object::Reference(smask_id),
            },
            vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0],
        )));
        let stamp_ap_id = doc.add_object(Object::Stream(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "FormType" => 1,
                "BBox" => vec![0.into(), 0.into(), 40.into(), 20.into()],
                "Resources" => dictionary! {
                    "XObject" => dictionary! { "Im1" => Object::Reference(img_xobj_id) },
                },
            },
            b"q 40 0 0 20 0 0 cm /Im1 Do Q\n".to_vec(),
        )));
        let stamp_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Stamp",
            "Rect" => vec![72.into(), 420.into(), 112.into(), 440.into()],
            "AP" => dictionary! { "N" => Object::Reference(stamp_ap_id) },
        });

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
            "Contents" => content_id,
            "Annots" => vec![
                Object::Reference(hl_id),
                Object::Reference(ft_id),
                Object::Reference(note_id),
                Object::Reference(ink_id),
                Object::Reference(stamp_id),
            ],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![Object::Reference(page_id)],
            }),
        );
        let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog_id);
        doc.save(&pdf_path)?;

        let _ = actor.open_document("v052-doc".to_owned(), pdf_path)?;

        // 1. Ctrl+F searches /Annots /Contents (both ASCII FreeText & UTF-16BE Arabic/English Note)
        assert_eq!(
            actor.search_document_pages("v052-doc".to_owned(), "uniquefreetextneedle42".to_owned())?,
            vec![0]
        );
        assert_eq!(
            actor.search_document_pages("v052-doc".to_owned(), "ملاحظة لاصقة".to_owned())?,
            vec![0]
        );

        // 2. inspect_page_annotations round-trips Highlight, FreeText (+ /PinPaneMeta), Note, Ink, Stamp
        let inspected = actor.inspect_page_annotations("v052-doc".to_owned(), 0)?;
        assert!(inspected.all_supported);
        assert_eq!(inspected.annotations.len(), 5);
        assert_eq!(inspected.annotations[0].kind, "highlight");
        assert_eq!(inspected.annotations[1].kind, "freeText");
        assert_eq!(
            inspected.annotations[1].border_color.as_deref(),
            Some("#f59e0b")
        );
        assert_eq!(
            inspected.annotations[1].text.as_deref(),
            Some("UniqueFreeTextNeedle42")
        );
        assert_eq!(inspected.annotations[2].kind, "note");
        assert_eq!(
            inspected.annotations[2].text.as_deref(),
            Some("ملاحظة لاصقة PinNote99")
        );
        assert_eq!(inspected.annotations[3].kind, "ink");
        assert_eq!(inspected.annotations[3].points.len(), 3);
        assert_eq!(inspected.annotations[4].kind, "image");
        assert!(
            inspected.annotations[4]
                .stamp_png_base64
                .as_deref()
                .is_some_and(|s| s.starts_with("iVBORw0KGgo")),
            "Stamp /AP /N RGB+SMask must round-trip as base64 PNG"
        );

        // 3. plan_redaction_survivors strips middle "SECRET" while keeping "Alpha" and "Omega"
        let blocks = actor.inspect_page_text_blocks("v052-doc".to_owned(), 0)?;
        let blk = blocks.blocks.first().ok_or("expected text block")?;
        let mid_rect = [
            blk.rect[0] + blk.rect[2] * 0.30,
            blk.rect[1] - 0.004,
            blk.rect[2] * 0.36,
            blk.rect[3] + 0.008,
        ];
        let mut redact_map = HashMap::new();
        redact_map.insert(0usize, vec![mid_rect]);
        let edits = actor.plan_redaction_survivors("v052-doc".to_owned(), redact_map)?;
        assert!(
            edits.iter().any(|e| e.id.starts_with("redact-strip-") && e.new_text.is_empty()),
            "Expected strip-only edit for overlapped span: {edits:?}"
        );
        let survivors: String = edits
            .iter()
            .filter(|e| e.id.starts_with("redact-survivor-"))
            .map(|e| e.new_text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            survivors.contains("Alpha") && survivors.contains("Omega"),
            "Expected surviving unredacted words Alpha & Omega, got: {survivors:?}"
        );
        assert!(
            !survivors.contains("SECRET"),
            "Redacted word SECRET must NOT appear in survivors: {survivors:?}"
        );

        actor.close_document("v052-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v060_inspect_forms_and_find_text_occurrences() -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, StringFormat, dictionary};

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };
        let dir = std::env::temp_dir().join(format!(
            "pinpane-engine-pdf-v060-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let pdf_path = dir.join("v060_forms.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let content_id = doc.add_object(Stream::new(
            Dictionary::new(),
            b"BT /F1 12 Tf 72 720 Td (Confidential token: AlphaBeta and alphabetaX) Tj ET\n".to_vec(),
        ));

        let tx_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Tx",
            "T" => Object::String(b"fullName".to_vec(), StringFormat::Literal),
            "V" => Object::String(b"Yasir".to_vec(), StringFormat::Literal),
            "DA" => Object::String(b"/Helv 12 Tf 0 g".to_vec(), StringFormat::Literal),
            "Rect" => vec![72.into(), 650.into(), 260.into(), 674.into()],
        });
        let cb_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Btn",
            "T" => Object::String(b"agreeTerms".to_vec(), StringFormat::Literal),
            "V" => "Yes",
            "AS" => "Yes",
            "AP" => dictionary! { "N" => dictionary! { "Yes" => 0, "Off" => 0 } },
            "Rect" => vec![72.into(), 610.into(), 90.into(), 628.into()],
        });
        let ch_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Ch",
            "T" => Object::String(b"country".to_vec(), StringFormat::Literal),
            "V" => Object::String(b"KSA".to_vec(), StringFormat::Literal),
            "Opt" => vec![
                Object::String(b"KSA".to_vec(), StringFormat::Literal),
                Object::String(b"UAE".to_vec(), StringFormat::Literal),
            ],
            "Rect" => vec![72.into(), 560.into(), 220.into(), 584.into()],
        });

        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
            "Contents" => content_id,
            "Annots" => vec![
                Object::Reference(tx_id),
                Object::Reference(cb_id),
                Object::Reference(ch_id),
            ],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![Object::Reference(page_id)],
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "AcroForm" => dictionary! {
                "Fields" => vec![
                    Object::Reference(tx_id),
                    Object::Reference(cb_id),
                    Object::Reference(ch_id),
                ],
            },
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(&pdf_path)?;

        let _ = actor.open_document("v060-doc".to_owned(), pdf_path)?;

        let forms = actor.inspect_document_forms("v060-doc".to_owned())?;
        assert_eq!(forms.len(), 3);
        assert_eq!(forms[0].kind, "text");
        assert_eq!(forms[0].field_name, "fullName");
        assert_eq!(forms[0].value, "Yasir");
        assert_eq!(forms[1].kind, "checkbox");
        assert!(forms[1].checked);
        assert_eq!(forms[1].on_state, "Yes");
        assert_eq!(forms[2].kind, "choice");
        assert_eq!(forms[2].options, vec!["KSA".to_owned(), "UAE".to_owned()]);

        // Case-insensitive substring finds both "AlphaBeta" and "alphabeta" inside "alphabetaX"
        let all_hits = actor.find_text_occurrences(
            "v060-doc".to_owned(),
            "alphabeta".to_owned(),
            false,
            false,
        )?;
        assert_eq!(all_hits.len(), 2);

        // Whole-word search finds ONLY "AlphaBeta" (not "alphabetaX")
        let word_hits = actor.find_text_occurrences(
            "v060-doc".to_owned(),
            "alphabeta".to_owned(),
            false,
            true,
        )?;
        assert_eq!(word_hits.len(), 1);
        assert_eq!(word_hits[0].matched_text, "AlphaBeta");
        assert!(word_hits[0].rect[2] > 0.02 && word_hits[0].rect[3] > 0.005);

        actor.close_document("v060-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v062_password_protected_pdf_export_image_and_visual_diff()
    -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
        use lopdf::{
            Dictionary, Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream,
            dictionary,
        };
        use std::collections::BTreeMap;

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };
        let dir = std::env::temp_dir().join(format!(
            "pinpane-engine-pdf-v062-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let pdf_a = dir.join("doc_a.pdf");
        let pdf_b = dir.join("doc_b.pdf");
        let pdf_locked = dir.join("doc_locked.pdf");

        let make_doc = |label: &str| -> Document {
            let mut doc = Document::with_version("2.0");
            let pages_id = doc.new_object_id();
            let font_id = doc.add_object(dictionary! {
                "Type" => "Font",
                "Subtype" => "Type1",
                "BaseFont" => "Helvetica",
            });
            let stream_str = format!("BT /F1 24 Tf 72 680 Td ({label}) Tj ET\n");
            let content_id = doc.add_object(Stream::new(Dictionary::new(), stream_str.into_bytes()));
            let page_id = doc.add_object(dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
                "Contents" => content_id,
            });
            doc.objects.insert(
                pages_id,
                Object::Dictionary(dictionary! {
                    "Type" => "Pages",
                    "Count" => 1,
                    "Kids" => vec![Object::Reference(page_id)],
                }),
            );
            let cat_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
            doc.trailer.set("Root", cat_id);
            doc
        };

        let mut d_a = make_doc("PinPane Original Text");
        d_a.save(&pdf_a)?;
        let mut d_b = make_doc("PinPane Modified Version 2");
        d_b.save(&pdf_b)?;

        let mut d_enc = make_doc("PinPane Secret AES-256");
        let fek = [0x42u8; 32];
        let aes256: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), aes256)]),
            file_encryption_key: &fek,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "owner-pw",
            user_password: "user-pw-123",
            permissions: Permissions::all(),
        })?;
        d_enc.encrypt(&state)?;
        d_enc.save(&pdf_locked)?;

        // 1. Opening encrypted PDF without password must fail with PDF_PASSWORD_REQUIRED
        let no_pw = actor.open_document("v062-locked-fail".to_owned(), pdf_locked.clone());
        assert!(
            no_pw
                .as_ref()
                .is_err_and(|e| e.to_string().contains("PDF_PASSWORD_REQUIRED")),
            "expected PDF_PASSWORD_REQUIRED, got: {no_pw:?}"
        );

        // 2. Opening with correct password succeeds & exports crisp PNG and JPEG
        let meta = actor.open_document_with_password(
            "v062-locked-ok".to_owned(),
            pdf_locked,
            Some("user-pw-123".to_owned()),
        )?;
        assert_eq!(meta.page_count, 1);

        let png_bytes = actor.export_page_image(
            "v062-locked-ok".to_owned(),
            0,
            150,
            "png".to_owned(),
            90,
        )?;
        assert!(png_bytes.starts_with(&[0x89, b'P', b'N', b'G']));

        let jpg_bytes = actor.export_page_image(
            "v062-locked-ok".to_owned(),
            0,
            150,
            "jpeg".to_owned(),
            85,
        )?;
        assert!(jpg_bytes.starts_with(&[0xFF, 0xD8, 0xFF]));

        // 3. Visual PDF Diff detects 0% diff on identical docs and > 0% with PNG overlay on modified docs
        let _ = actor.open_document("v062-a".to_owned(), pdf_a)?;
        let _ = actor.open_document("v062-b".to_owned(), pdf_b)?;

        let same_summary =
            actor.compare_documents_summary("v062-a".to_owned(), "v062-a".to_owned())?;
        assert!(same_summary.changed_pages.is_empty());

        let diff_summary =
            actor.compare_documents_summary("v062-a".to_owned(), "v062-b".to_owned())?;
        assert_eq!(diff_summary.changed_pages, vec![0]);

        let page_diff = actor.render_page_diff("v062-a".to_owned(), "v062-b".to_owned(), 0, 800)?;
        assert!(page_diff.diff_percent > 0.0);
        assert!(
            page_diff
                .diff_png_base64
                .as_deref()
                .is_some_and(|s| s.starts_with("iVBORw0KGgo"))
        );

        actor.close_document("v062-locked-ok".to_owned());
        actor.close_document("v062-a".to_owned());
        actor.close_document("v062-b".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
