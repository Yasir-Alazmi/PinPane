use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::thread;

use bytes::Bytes;
use doc_core::{
    ByteLruCache, DEFAULT_FRAME_CACHE_BYTES, DocError, DocResult, DocumentFormat, DocumentMeta,
    PageDimension, RenderedFrame,
};
use image::ImageEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

const MAX_IN_MEMORY_PDF_BYTES: u64 = 32 * 1024 * 1024;

/// Editable text block extracted natively via PDFium.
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

/// Raw RGBA rendered PDF page buffer used by the visual diff.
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
fn text_has_rtl(text: &str) -> bool {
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
fn sample_perimeter_bg_hex(rgba: &[u8], w: u32, h: u32, rect_norm: [f64; 4]) -> String {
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
fn sample_foreground_fg_hex(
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
                // The folder may hold the name of the user.
                tracing::info!(file = Self::library_filename(), "Loaded bundled PDFium library");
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
    ExtractPageContent {
        doc_id: String,
        page_index: usize,
        reply: mpsc::Sender<DocResult<PdfPageContent>>,
    },
    ExtractPageLines {
        doc_id: String,
        page_index: usize,
        reply: mpsc::Sender<DocResult<PdfPageLines>>,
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

    /// What can be edited on a page.
    pub fn extract_page_content(
        &self,
        doc_id: String,
        page_index: usize,
    ) -> DocResult<PdfPageContent> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ExtractPageContent { doc_id, page_index, reply: reply_tx })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;
        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped content reply".to_owned(),
        })?
    }

    /// The words of [`Self::extract_page_text`] with their places and looks. Draws nothing.
    pub fn extract_page_lines(&self, doc_id: String, page_index: usize) -> DocResult<PdfPageLines> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ExtractPageLines { doc_id, page_index, reply: reply_tx })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;
        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped lines reply".to_owned(),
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
                            // The same id can now mean another file: an edited copy.
                            frame_cache.retain_by_key(|k| k.doc_id != doc_id);
                            docs.insert(doc_id, cached);
                        })
                    })
                });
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
            ActorJob::ExtractPageContent { doc_id, page_index, reply } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt)
                        .and_then(|pdfium| extract_pdf_page_content(pdfium, &cached_doc, page_index)),
                };
                let _ = reply.send(res);
            }
            ActorJob::ExtractPageLines { doc_id, page_index, reply } => {
                let res = match docs.get(&doc_id).cloned() {
                    None => Err(DocError::NotFound { id: doc_id }),
                    Some(cached_doc) => ensure_pdfium(&locator, &mut pdfium_opt)
                        .and_then(|pdfium| extract_pdf_page_lines(pdfium, &cached_doc, page_index)),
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
    Ok(page_lines_text(&text.chars()))
}

fn page_lines_text(chars: &PdfPageTextChars<'_>) -> String {
    let lines: Vec<String> = glyph_lines(chars)
        .iter()
        .map(|line| line.iter().map(|g| g.c).filter(|c| *c != WORD_CUT).collect())
        .collect();
    lines.join("\r\n")
}

/// One letter in the page's own space.
#[derive(Debug, Clone, Copy)]
struct Glyph {
    c: char,
    at: Option<(f32, f32)>,
    left: f32,
    right: f32,
    size: f32,
    /// Its place in PDFium's list.
    index: usize,
}

impl Glyph {
    const fn baseline(&self) -> f32 {
        match self.at {
            Some((_, y)) => y,
            None => 0.0,
        }
    }
}

fn page_glyphs(chars: &PdfPageTextChars<'_>) -> Vec<Glyph> {
    chars
        .iter()
        .map(|ch| {
            let area = ch.loose_bounds().ok();
            Glyph {
                c: ch.unicode_char().unwrap_or(char::REPLACEMENT_CHARACTER),
                at: ch.origin().ok().map(|(x, y)| (x.value, y.value)),
                left: area.map_or(0.0, |a| a.left().value),
                right: area.map_or(0.0, |a| a.right().value),
                size: ch.scaled_font_size().value.max(1.0),
                index: ch.index(),
            }
        })
        .collect()
}

fn glyph_lines(chars: &PdfPageTextChars<'_>) -> Vec<Vec<Glyph>> {
    reading_lines(page_glyphs(chars))
}

/// The words PDFium hands over with a joined shape backwards, each with its right spelling.
fn turned_words(chars: &PdfPageTextChars<'_>) -> HashMap<String, String> {
    let mut glyphs = page_glyphs(chars);
    let raw: Vec<char> = glyphs.iter().map(|g| g.c).collect();
    turn_shapes(&mut glyphs);
    let turned = glyphs.split(|g| g.c.is_whitespace());
    raw.split(|c| c.is_whitespace())
        .zip(turned)
        .map(|(raw, turned)| (raw.iter().collect(), turned.iter().map(|g| g.c).collect()))
        .filter(|(raw, turned): &(String, String)| raw != turned)
        .collect()
}

/// The page's lines in reading order, with what PDFium gets wrong in Arabic put right.
fn reading_lines(mut glyphs: Vec<Glyph>) -> Vec<Vec<Glyph>> {
    turn_shapes(&mut glyphs);
    let has_arabic = glyphs.iter().any(|g| is_arabic_letter(g.c));
    let mut lines: Vec<Vec<Glyph>> = Vec::new();
    for line in glyphs.split(|g| g.c == '\n') {
        // A cut word keeps its mark; every other sign without a shape goes.
        let line = line.iter().filter(|g| g.c == WORD_CUT || !(g.c == '\r' || is_noise(g.c)));
        let line: Vec<Glyph> = line.copied().collect();
        let is_joined = has_arabic && lines.last_mut().is_some_and(|last| joins(last, &line));
        if !is_joined {
            lines.push(line);
        }
    }
    for line in &mut lines {
        turn_words(line);
        settle_marks(line);
        // Also on a page of English alone, when the file as a whole reads from the right.
        straighten_latin(line);
        if has_arabic {
            let mended = mend_brackets(&line.iter().map(|g| g.c).collect::<String>());
            for (glyph, c) in line.iter_mut().zip(mended.chars()) {
                glyph.c = c;
            }
        }
    }
    lines
}

fn extent(line: &[Glyph]) -> Option<(f32, f32)> {
    let mut seen = line.iter().filter(|g| !g.c.is_whitespace() && g.c != WORD_CUT);
    let first = seen.next()?;
    Some(seen.fold((first.left, first.right), |(l, r), g| (l.min(g.left), r.max(g.right))))
}

/// PDFium breaks a line where the font changes and may hand over its left half first. Adds `next`
/// to `line` on the side it belongs to when it is such a half.
fn joins(line: &mut Vec<Glyph>, next: &[Glyph]) -> bool {
    let (Some((left, right)), Some((from, to))) = (extent(line), extent(next)) else { return false };
    let (Some(a), Some(b)) = (line.iter().find(|g| is_arabic_letter(g.c)).or(line.first()), next.first())
    else {
        return false;
    };
    let size = a.size.max(b.size);
    let gap = (from - right).max(left - to);
    if (a.baseline() - b.baseline()).abs() > size * 0.1 || !(-size * 0.3..size).contains(&gap) {
        return false;
    }
    let arabic = line.iter().chain(next).filter(|g| is_arabic_letter(g.c)).count();
    let latin = line.iter().chain(next).filter(|g| g.c.is_ascii_alphabetic()).count();
    let is_after = (from >= left) == (arabic < latin);
    let space = Glyph { c: ' ', ..*b };
    let between = (gap > size * SPACE).then_some(space);
    if is_after {
        line.extend(between.into_iter().chain(next.iter().copied()));
    } else {
        line.splice(0..0, next.iter().copied().chain(between));
    }
    true
}

/// Less than this between two letters, in letter heights, is no space.
const SPACE: f32 = 0.12;

const fn is_arabic_mark(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{0655}' | '\u{0670}')
}

/// PDFium does not see that a word reads from the right when its leftmost letter is stored as a
/// joined shape, as in every file that Chrome prints. Such a word comes out backwards, or a part of
/// it does: its letters go back to where they stand.
fn turn_words(line: &mut [Glyph]) {
    let is_part = |g: &Glyph| is_arabic_letter(g.c) || is_arabic_mark(g.c);
    for word in line.chunk_by_mut(|a, b| is_part(a) && is_part(b)) {
        let letters = || word.iter().filter(|g| is_arabic_letter(g.c));
        let is_backwards = |(a, b): (&Glyph, &Glyph)| b.left - a.left > a.size * SPACE;
        if !letters().zip(letters().skip(1)).any(is_backwards)
            || !letters().all(|g| g.at.is_some() && is_level(&word[0], g))
        {
            continue;
        }
        let (mut out, marks): (Vec<Glyph>, Vec<Glyph>) =
            word.iter().partition(|g| is_arabic_letter(g.c));
        let middle = |g: &Glyph| f32::midpoint(g.left, g.right);
        out.sort_by(|a, b| middle(b).total_cmp(&middle(a)));
        for mark in marks {
            let from = |g: &Glyph| (middle(g) - middle(&mark)).abs();
            let letter = (0..out.len())
                .filter(|&i| is_arabic_letter(out[i].c))
                .min_by(|&a, &b| from(&out[a]).total_cmp(&from(&out[b])));
            let place = letter.map_or(0, |i| {
                i + 1 + out[i + 1..].iter().take_while(|g| is_arabic_mark(g.c)).count()
            });
            out.insert(place, mark);
        }
        word.copy_from_slice(&out);
    }
}

/// Files that draw vowel signs on their own leave them loose between words. Each one goes back
/// to the letter it stands on, and the space it tore open closes.
fn settle_marks(line: &mut Vec<Glyph>) {
    let mut loose = Vec::new();
    let mut at = 0;
    while at < line.len() {
        if !is_arabic_mark(line[at].c) || (at > 0 && !line[at - 1].c.is_whitespace()) {
            at += 1;
            continue;
        }
        loose.push(line.remove(at));
        while line.get(at).is_some_and(|g| g.c.is_whitespace()) {
            line.remove(at);
        }
        if at > 1
            && let (before, Some(after)) = (line[at - 2], line.get(at))
            && !is_arabic_mark(after.c)
            && before.left - after.right < before.size * SPACE
            && before.left > after.left
        {
            line.remove(at - 1);
            at -= 1;
        }
    }
    for mark in loose {
        let middle = f32::midpoint(mark.left, mark.right);
        let from = |g: &Glyph| (f32::midpoint(g.left, g.right) - middle).abs();
        let letter = (0..line.len())
            .filter(|&i| is_arabic_letter(line[i].c))
            .min_by(|&a, &b| from(&line[a]).total_cmp(&from(&line[b])));
        let place = letter.map_or(0, |i| {
            i + 1 + line[i + 1..].iter().take_while(|g| is_arabic_mark(g.c)).count()
        });
        line.insert(place, mark);
    }
}

/// In Arabic files PDFium also turns whole English lines around, word by word.
fn straighten_latin(line: &mut Vec<Glyph>) {
    if !line.iter().any(|g| is_arabic_letter(g.c)) {
        // A cut word made one line of two, and turning it around put the lower one first.
        let is_letter = |g: &&Glyph| g.c != WORD_CUT;
        let mut parts: Vec<Vec<Glyph>> = Vec::new();
        for glyph in line.iter().filter(is_letter) {
            match parts.last_mut() {
                Some(part) if glyph.c.is_whitespace() || is_level(&part[0], glyph) => part.push(*glyph),
                _ => parts.push(vec![*glyph]),
            }
        }
        let straight: Vec<_> = parts.iter().map(|part| straightened(part)).collect();
        if straight.iter().all(Option::is_none) {
            return;
        }
        let mut parts: Vec<_> =
            parts.into_iter().zip(straight).map(|(part, turned)| turned.unwrap_or(part)).collect();
        parts.sort_by(|a, b| b[0].baseline().total_cmp(&a[0].baseline()));
        *line = parts.join(&Glyph { c: WORD_CUT, ..line[0] });
        return;
    }
    if line.iter().any(|g| g.c.is_alphanumeric() && !is_arabic_letter(g.c)) {
        *line = mixed_order(line);
    }
}

/// An Arabic word with its signs, or one other letter, digit or sign.
#[derive(Debug, Clone, Copy)]
struct Piece<'a> {
    glyphs: &'a [Glyph],
    left: f32,
    right: f32,
    /// Its place in the line as PDFium gave it, and how many spaces came before it there.
    place: usize,
    word: usize,
}

impl Piece<'_> {
    fn c(&self) -> char {
        self.glyphs.first().map_or(' ', |g| g.c)
    }
    fn is_arabic(&self) -> bool {
        is_arabic_letter(self.c()) || self.c() == 'ـ'
    }
    fn is_latin(&self) -> bool {
        self.c().is_alphabetic() && !self.is_arabic()
    }
    fn is_digit(&self) -> bool {
        self.c().is_numeric()
    }
}

/// The reading order of a line that mixes Arabic with English or numbers, from where its pieces
/// stand: the text that, written again, puts each of them back in its place.
fn mixed_order(line: &[Glyph]) -> Vec<Glyph> {
    let mut pieces: Vec<Piece<'_>> = Vec::new();
    let mut word = 0;
    let is_one = |a: &Glyph, b: &Glyph| {
        is_arabic_mark(b.c) || (is_arabic_letter(b.c) && (is_arabic_letter(a.c) || is_arabic_mark(a.c)))
    };
    for glyphs in line.chunk_by(is_one) {
        if glyphs[0].c.is_whitespace() || glyphs[0].c == WORD_CUT {
            word += 1;
            continue;
        }
        let left = glyphs.iter().map(|g| g.left).fold(f32::MAX, f32::min);
        let right = glyphs.iter().map(|g| g.right).fold(f32::MIN, f32::max);
        pieces.push(Piece { glyphs, left, right, place: pieces.len(), word });
    }
    let Some(first) = pieces.first().map(|p| p.glyphs[0]) else { return line.to_vec() };
    if line.iter().any(|g| g.at.is_none() || !is_level(&first, g)) {
        return line.to_vec();
    }
    pieces.sort_by(|a, b| (a.left + a.right).total_cmp(&(b.left + b.right)));
    let size = pieces.iter().flat_map(|p| p.glyphs).map(|g| g.size).fold(0.0, f32::max);
    let is_near = |a: &Piece<'_>, b: &Piece<'_>| b.left - a.right < size * CELL_GAP;
    let mut cells: Vec<_> = pieces.chunk_by(is_near).collect();
    if reads_from_right(&pieces) {
        cells.reverse();
    }
    let mut out: Vec<Glyph> = Vec::with_capacity(line.len());
    let mut last: Option<Piece<'_>> = None;
    for piece in cells.into_iter().flat_map(cell_order) {
        if let Some(last) = last {
            let gap = (piece.left - last.right).max(last.left - piece.right);
            // Pieces that were side by side keep the space they had, or had not.
            if piece.word != last.word && (gap > size * SPACE || piece.place.abs_diff(last.place) == 1) {
                out.push(Glyph { c: ' ', ..piece.glyphs[0] });
            }
        }
        out.extend(piece.glyphs);
        last = Some(piece);
    }
    out.extend(line.last().filter(|g| g.c == WORD_CUT));
    out
}

/// Whether a line of these pieces starts at the right.
fn reads_from_right(line: &[Piece<'_>]) -> bool {
    // Arabic at both ends is an Arabic line, however long the English in it is.
    let mut words = line.iter().filter(|p| p.is_arabic() || p.is_latin());
    if words.next().is_some_and(Piece::is_arabic) && words.next_back().is_some_and(Piece::is_arabic) {
        return true;
    }
    let count = |n: i32, g: &Glyph| n + i32::from(is_arabic_letter(g.c)) - i32::from(g.c.is_ascii_alphabetic());
    line.iter().flat_map(|p| p.glyphs).fold(0, count) >= 0
}

/// Undoes what the Unicode rules for two directions do to a line when it is drawn. `cell` goes
/// from left to right.
fn cell_order<'a>(cell: &[Piece<'a>]) -> Vec<Piece<'a>> {
    if !reads_from_right(cell) {
        // English with Arabic words in it: each group of them goes from right to left.
        let mut out = cell.to_vec();
        for run in out.chunk_by_mut(|a, b| a.is_latin() == b.is_latin()) {
            let Some(start) = run.iter().position(Piece::is_arabic) else { continue };
            let end = run.iter().rposition(Piece::is_arabic).map_or(start, |i| i + 1);
            run[start..end].reverse();
            straighten_numbers(&mut run[start..end], true);
        }
        return out;
    }
    let mut out: Vec<Piece<'a>> = cell.iter().rev().copied().collect();
    let mut after_arabic = false;
    for run in out.chunk_by_mut(|a, b| a.is_arabic() == b.is_arabic()) {
        if run[0].is_arabic() {
            after_arabic = true;
        } else if run.iter().any(Piece::is_latin) {
            // The signs around the English words belong to the Arabic.
            let is_inner = |p: &Piece<'_>| p.is_latin() || p.is_digit();
            let start = run.iter().position(is_inner).unwrap_or(0);
            let end = run.iter().rposition(is_inner).map_or(start, |i| i + 1);
            run[start..end].reverse();
        } else {
            straighten_numbers(run, after_arabic);
        }
    }
    out
}

/// Numbers go from left to right on their own. After an Arabic word a dash or a percent sign is
/// not a part of them.
fn straighten_numbers(run: &mut [Piece<'_>], after_arabic: bool) {
    let mut start = 0;
    while start < run.len() {
        let is_part = |i: usize| {
            let Some(piece) = run.get(i) else { return false };
            let is_between = |signs: &str| {
                signs.contains(piece.c()) && i > start && run[i - 1].is_digit() && run.get(i + 1).is_some_and(Piece::is_digit)
            };
            let is_split = i > start && run[i - 1].left - piece.right > piece.glyphs[0].size * SPACE;
            !is_split
                && (piece.is_digit()
                    || is_between(".,:/")
                    || (!after_arabic && (is_between("+-") || "%$€#°".contains(piece.c()))))
        };
        let end = (start..run.len()).find(|&i| !is_part(i)).unwrap_or(run.len());
        run[start..end].reverse();
        start = end.max(start + 1);
    }
}

fn is_level(a: &Glyph, b: &Glyph) -> bool {
    (a.baseline() - b.baseline()).abs() < a.size.max(b.size) * 0.6
}

/// The English words from left to right, if they came in the other order.
fn straightened(words: &[Glyph]) -> Option<Vec<Glyph>> {
    let starts: Vec<&Glyph> =
        words.split(|g| !g.c.is_alphanumeric()).filter_map(<[Glyph]>::first).collect();
    let back = starts.windows(2).filter(|w| w[1].left < w[0].left).count();
    // Letters that run backwards too are a line standing on its head.
    let is_upright = words
        .windows(2)
        .filter(|w| w.iter().all(|g| g.c.is_ascii_alphabetic()))
        .map(|w| if w[1].left > w[0].left { 1 } else { -1 })
        .sum::<i32>()
        > 0;
    let mut sorted: Vec<Glyph> = words.iter().filter(|g| !g.c.is_whitespace()).copied().collect();
    let is_one_line = sorted.first().is_some_and(|first| sorted.iter().all(|g| is_level(first, g)));
    if back * 2 <= starts.len().saturating_sub(1) || !is_upright || !is_one_line {
        return None;
    }
    sorted.sort_by(|a, b| a.left.total_cmp(&b.left));
    let mut out: Vec<Glyph> = Vec::with_capacity(words.len());
    for glyph in sorted {
        if out.last().is_some_and(|last| glyph.left - last.right > glyph.size * SPACE) {
            out.push(Glyph { c: ' ', ..glyph });
        }
        out.push(glyph);
    }
    Some(out)
}

/// PDFium turns each right-to-left run around letter by letter, so the letters of one joined shape,
/// such as lam-alef, come out backwards. They are the ones drawn at the very same point. Files that
/// already store lam-alef backwards come out right, and alef never joins a lam after it.
/// One word as the page shows it. Points, from the top left corner of the page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfWord {
    pub text: String,
    pub left: f32,
    pub right: f32,
    pub baseline: f32,
    pub size: f32,
    pub bold: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfLine {
    pub words: Vec<PdfWord>,
    /// The last word goes on in the next line.
    pub is_cut: bool,
    pub font: String,
    /// `#rrggbb` of most of its words.
    pub color: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfPageLines {
    pub width_pt: f32,
    pub height_pt: f32,
    pub lines: Vec<PdfLine>,
}

/// Text that is edited as one: a line, or one cell of a table's row.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfTextPiece {
    /// `[x, y, width, height]` as parts of the page as displayed.
    pub rect: [f32; 4],
    pub text: String,
    /// Points.
    pub size: f32,
}

/// The text and the pictures of a page that can be edited.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct PdfPageContent {
    pub texts: Vec<PdfTextPiece>,
    /// Places as in [`PdfTextPiece::rect`], cut at the edges of the page. The upper of two pictures
    /// comes last.
    pub images: Vec<[f64; 4]>,
}

impl PdfPageLines {
    #[must_use]
    pub fn pieces(&self) -> Vec<PdfTextPiece> {
        let mut pieces = Vec::new();
        for line in &self.lines {
            // Cells are told apart by where words stand: English inside Arabic is not read in the
            // order it stands.
            let mut words: Vec<&PdfWord> = line.words.iter().collect();
            words.sort_by(|a, b| a.left.total_cmp(&b.left));
            let mut cells: Vec<(f32, f32)> = Vec::new();
            for word in words {
                match cells.last_mut() {
                    Some((_, right)) if word.left - *right < word.size * CELL_GAP => *right = right.max(word.right),
                    _ => cells.push((word.left, word.right)),
                }
            }
            for (left, right) in cells {
                let piece: Vec<_> = line.words.iter().filter(|w| (left..=right).contains(&w.left)).collect();
                let size = piece.iter().map(|w| w.size).fold(0.0, f32::max);
                let bottom = piece.iter().map(|w| w.baseline).fold(f32::MIN, f32::max);
                let words: Vec<&str> = piece.iter().map(|w| w.text.as_str()).collect();
                pieces.push(PdfTextPiece {
                    rect: [
                        left / self.width_pt,
                        (bottom - size * 0.85) / self.height_pt,
                        (right - left) / self.width_pt,
                        size * 1.15 / self.height_pt,
                    ],
                    text: words.join(" "),
                    size,
                });
            }
        }
        pieces
    }
}

/// A gap this wide, in letter heights, parts two cells of a table.
const CELL_GAP: f32 = 1.5;

const WORD_CUT: char = '\u{2}';

fn extract_pdf_page_content(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
) -> DocResult<PdfPageContent> {
    let texts = extract_pdf_page_lines(pdfium, cached, page_index)?.pieces();
    let failed = |err: PdfiumError| DocError::EngineFailure {
        detail: format!("PDF pictures of page {page_index}: {err}"),
    };
    let doc = load_pdf_readonly(pdfium, cached).map_err(failed)?;
    let page = doc.pages().get(i32::try_from(page_index).unwrap_or(i32::MAX)).map_err(failed)?;
    let (crop_box, turn) = (page_crop_box(&page), page_inherent_rot_deg(&page));
    let place = |object: PdfPageObject<'_>| {
        object.as_image_object()?;
        let area = object.bounds().ok()?;
        let corner = |x: PdfPoints, y: PdfPoints| {
            pdf_point_to_display_norm(f64::from(x.value), f64::from(y.value), crop_box, turn)
        };
        let (a, b) = (corner(area.left(), area.top()), corner(area.right(), area.bottom()));
        Some([a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()])
    };
    let images = page.objects().iter().filter_map(place).collect();
    Ok(PdfPageContent { texts, images })
}

fn extract_pdf_page_lines(
    pdfium: &Pdfium,
    cached: &CachedPdfDoc,
    page_index: usize,
) -> DocResult<PdfPageLines> {
    let failed = |err: PdfiumError| DocError::EngineFailure {
        detail: format!("PDF lines of page {page_index}: {err}"),
    };
    let doc = load_pdf_readonly(pdfium, cached).map_err(failed)?;
    let index = i32::try_from(page_index).map_err(|_| DocError::EngineFailure {
        detail: format!("page index out of range: {page_index}"),
    })?;
    let page = doc.pages().get(index).map_err(failed)?;
    let (width_pt, height_pt) = (page.width().value.max(1.0), page.height().value.max(1.0));
    let (crop_box, turn) = (page_crop_box(&page), page_inherent_rot_deg(&page));
    let place = |x: f32, y: f32| {
        let (x, y) = pdf_point_to_display_norm(f64::from(x), f64::from(y), crop_box, turn);
        (x as f32 * width_pt, y as f32 * height_pt)
    };
    let text = page.text().map_err(failed)?;
    let chars = text.chars();
    let mut lines = Vec::new();
    let rows = glyph_lines(&chars);
    // PDFium goes on in the same line after a cut word, though the page does not.
    for row in rows.iter().flat_map(|row| row.split_inclusive(|g| g.c == WORD_CUT)) {
        let is_cut = row.last().is_some_and(|g| g.c == WORD_CUT);
        let mut line = PdfLine { is_cut, ..PdfLine::default() };
        let mut colors: HashMap<_, usize> = HashMap::new();
        let mut inside_word = false;
        for glyph in row.iter().filter(|g| g.c != WORD_CUT) {
            if glyph.c.is_whitespace() {
                inside_word = false;
                continue;
            }
            if !inside_word {
                // One look for a whole word: asking about every letter costs more than reading it.
                let Ok(ch) = chars.get(glyph.index) else { continue };
                let font = ch.font_name();
                let name = font.to_ascii_lowercase();
                line.words.push(PdfWord {
                    left: f32::MAX,
                    right: f32::MIN,
                    baseline: glyph.at.map_or(0.0, |(x, y)| place(x, y).1),
                    size: glyph.size,
                    bold: ["bold", "black", "heavy", "cmbx"].iter().any(|w| name.contains(w)),
                    ..PdfWord::default()
                });
                if line.words.len() == 1 {
                    line.font = strip_subset_prefix(&font).to_owned();
                }
                if let Ok(color) = ch.fill_color() {
                    *colors.entry((color.red(), color.green(), color.blue())).or_default() += 1;
                }
                inside_word = true;
            }
            let Some(word) = line.words.last_mut() else { continue };
            word.text.push(glyph.c);
            let (a, b) = (place(glyph.left, glyph.baseline()).0, place(glyph.right, glyph.baseline()).0);
            word.left = word.left.min(a.min(b));
            word.right = word.right.max(a.max(b));
        }
        line.words.retain(|word| word.left <= word.right);
        if let Some(((r, g, b), _)) = colors.into_iter().max_by_key(|&(color, count)| (count, color)) {
            line.color = format_hex_rgb(r, g, b);
        }
        if !line.words.is_empty() {
            lines.push(line);
        }
    }
    Ok(PdfPageLines { width_pt, height_pt, lines })
}

/// PDFium writes U+0002 where a word is cut at the end of a line, and some fonts name their
/// shapes with other control codes. A form feed among them would even start a new page.
fn is_noise(c: char) -> bool {
    // The joiner has no shape either; files give it to the parts of a letter drawn apart.
    c == '\u{200d}' || c.is_control() && !matches!(c, '\r' | '\n' | '\t')
}

const fn is_arabic_letter(c: char) -> bool {
    matches!(c, '\u{0620}'..='\u{063F}' | '\u{0641}'..='\u{064A}' | '\u{066E}'..='\u{06D3}')
}

/// PDFium turns each right-to-left run around letter by letter, so the letters of one joined shape,
/// such as lam-alef, come out backwards. They are the ones drawn at the very same point. Files that
/// already store lam-alef backwards come out right, and alef never joins a lam after it.
fn turn_shapes(glyphs: &mut [Glyph]) {
    for shape in glyphs.chunk_by_mut(|a, b| {
        a.at.is_some() && a.at == b.at && is_arabic_letter(a.c) && is_arabic_letter(b.c)
    }) {
        let is_right =
            matches!(shape, [Glyph { c: 'ل', .. }, Glyph { c: 'ا' | 'أ' | 'إ' | 'آ', .. }]);
        if !is_right {
            shape.reverse();
        }
    }
}

/// Some files store a bracket by its look, not its meaning. Turn those of an Arabic line only when
/// that makes every pair on it fit.
fn mend_brackets(line: &str) -> String {
    let mut line = line.to_owned();
    if !line.chars().any(is_arabic_letter) {
        return line;
    }
    for (open, close) in [('(', ')'), ('[', ']'), ('«', '»')] {
        let fits = |line: &str| {
            let mut depth = 0_i32;
            let ordered = line.chars().all(|c| {
                depth += i32::from(c == open) - i32::from(c == close);
                depth >= 0
            });
            ordered && depth == 0
        };
        if fits(&line) {
            continue;
        }
        let turn = |c| if c == open { close } else if c == close { open } else { c };
        let turned: String = line.chars().map(turn).collect();
        if fits(&turned) {
            line = turned;
            continue;
        }
        // English between two brackets that look the same way: PDFium turned only one of them.
        let mut letters: Vec<char> = line.chars().collect();
        let places: Vec<usize> =
            (0..letters.len()).filter(|&i| letters[i] == open || letters[i] == close).collect();
        for pair in places.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let inside = &letters[from + 1..to];
            if letters[from] == letters[to]
                && inside.iter().any(char::is_ascii_alphabetic)
                && !inside.iter().copied().any(is_arabic_letter)
            {
                (letters[from], letters[to]) = (open, close);
            }
        }
        line = letters.into_iter().collect();
    }
    line
}

fn without_lam_alef(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, 'ل' | 'ا' | 'أ' | 'إ' | 'آ')).collect()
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

    // The words of an Arabic needle, each as PDFium may hand it over: see `turn_shapes` and
    // `turn_words`.
    let bones: Vec<[String; 2]> = needle
        .split_whitespace()
        .filter(|word| word.chars().any(is_arabic_letter))
        .map(without_lam_alef)
        .map(|word| [word.chars().rev().collect(), word])
        .collect();
    let pages = doc.pages();
    let count = pages.len();
    let mut matches = Vec::new();
    for idx in 0..count {
        if let Ok(page) = pages.get(idx) {
            let page_text_hit = page.text().ok().is_some_and(|tp| {
                let raw = tp.all().to_lowercase();
                // PDFium hands some Arabic over backwards. Reading a page letter by letter is slow, so
                // only pages that have all the words, either way around, are read so.
                raw.contains(&needle)
                    || (!bones.is_empty() && {
                        let raw = without_lam_alef(&raw);
                        bones.iter().all(|word| word.iter().any(|way| raw.contains(way)))
                            && page_lines_text(&tp.chars()).to_lowercase().contains(&needle)
                    })
            });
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

    // A joined lam-alef comes from PDFium backwards, both letters at one point (see `turn_shapes`).
    for k in 1..sorted.len() {
        let (first, second) = (&sorted[k - 1], &sorted[k]);
        let at_one_point = (first.ox - second.ox).abs() < 0.01 && (first.oy - second.oy).abs() < 0.01;
        if at_one_point && matches!((first.ch, second.ch), ('ا' | 'أ' | 'إ' | 'آ', 'ل')) {
            sorted.swap(k - 1, k);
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
        let turned = turned_words(&page_text.chars());
        for (idx, seg) in page_text.segments().iter().enumerate() {
            let text = seg.text();
            let words = text.trim().split(' ').map(|w| turned.get(w).map_or(w, String::as_str));
            let text = words.collect::<Vec<_>>().join(" ");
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

#[must_use]
pub fn encode_base64_standard(data: &[u8]) -> String {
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
    fn pdfium_inspects_dims_rotates_and_searches()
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
        let first_page = kids[0].as_reference()?;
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

            // Never stale: other tests share this actor and move its generation on.
            let generation = u64::MAX;
            let frame = actor.render_page("test-pdf".to_owned(), 0, 600, 0, generation)?;
            assert!(frame.data.starts_with(b"\x89PNG\r\n\x1a\n"));

            let rotated = actor.render_page("test-pdf".to_owned(), 0, 600, 90, generation)?;
            assert!(rotated.width > rotated.height);

            let hits = actor.search_document_pages("test-pdf".to_owned(), "nonexistent".to_owned())?;
            assert!(hits.is_empty());

            // An edited copy opened for the same document must not show the old picture.
            doc.get_object_mut(first_page)?.as_dict_mut()?.set(
                "MediaBox",
                vec![0.into(), 0.into(), 792.into(), 612.into()],
            );
            let edited_path = dir.join("edited.pdf");
            doc.save(&edited_path)?;
            actor.open_document("test-pdf".to_owned(), edited_path)?;
            let edited = actor.render_page("test-pdf".to_owned(), 0, 600, 0, generation)?;
            assert!(edited.width > edited.height);

            actor.close_document("test-pdf".to_owned());
        }

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn inspect_text_blocks_via_pdfium()
    -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::{Dictionary, Document, Object, Stream, dictionary};

        let Some(actor) = shared_test_actor()? else {
            return Ok(());
        };

        let dir = std::env::temp_dir().join(format!("pinpane_pdf_blocks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let pdf_path = dir.join("two_lines.pdf");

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

        let _meta = actor.open_document("blocks-test".to_owned(), pdf_path)?;
        let inspection = actor.inspect_page_text_blocks("blocks-test".to_owned(), 0)?;
        assert!(!inspection.is_scanned_hint);
        assert_eq!(inspection.blocks.len(), 2);
        let first_block = inspection
            .blocks
            .iter()
            .find(|b| b.text.contains("Original First Line"))
            .ok_or("missing Original First Line block")?;
        assert!(!first_block.object_indices.is_empty());
        assert_eq!(first_block.bg_color, "#ffffff");

        actor.close_document("blocks-test".to_owned());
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

        // As Word writes it: lam-alef is one shape (U+E001 here) that stands for two letters.
        let sample = "تقرير الأمل PinPane 2026";
        // Store Arabic in visual order, as many PDF writers do, so PDFium BiDi extraction returns logical Arabic.
        let visual_sample = format!(
            "{} PinPane 2026",
            "تقرير ا\u{e001}مل".chars().rev().collect::<String>()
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
        cmap.push_str(&format!("{} beginbfchar\n<E001> <06440623>\n", units.len() + 1));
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
        let shown_ops = stream_ops.replace("3 Tr", "0 Tr");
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
        let shown_path = dir.join("unicode_shown.pdf");
        doc.objects.insert(content_id, Stream::new(Dictionary::new(), shown_ops.into_bytes()).into());
        doc.save(&shown_path)?;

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
        assert!(extracted.contains("الأمل"), "lam-alef must read forwards: {extracted}");
        let _ = actor.open_document("shown-doc".to_owned(), shown_path)?;
        for id in ["shown-doc", "uni-doc"] {
            let layer = actor.inspect_page_text_blocks(id.to_owned(), 0)?;
            let layer: String = layer.blocks.iter().map(|b| b.text.as_str()).collect();
            assert!(layer.contains("الأمل"), "copying from {id} must read forwards: {layer}");
        }
        actor.close_document("shown-doc".to_owned());
        for (query, found) in [("الأمل", vec![0]), ("لأ", vec![0]), ("لإمل", vec![])] {
            let hits = actor.search_document_pages("uni-doc".to_owned(), query.to_owned())?;
            assert_eq!(hits, found, "searching {query}");
        }

        actor.close_document("uni-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn joined_arabic_letters_and_brackets_come_out_in_reading_order() {
        // Letters one step wide and ten high, each given by its left edge.
        let read = |glyphs: &[(char, i16)]| {
            let glyph = |(index, &(c, x)): (usize, &(char, i16))| {
                let left = f32::from(x);
                Glyph { c, at: Some((left, 7.0)), left, right: left + 1.0, size: 10.0, index }
            };
            let lines = reading_lines(glyphs.iter().enumerate().map(glyph).collect());
            let text = |line: &Vec<Glyph>| line.iter().map(|g| g.c).collect::<String>();
            lines.iter().map(text).collect::<Vec<_>>().join("\n")
        };
        let word = [('ا', 9), ('إ', 8), ('ل', 8), ('د', 7), ('ا', 6), ('ر', 5), ('ة', 4)];
        assert_eq!(read(&word), "الإدارة");
        assert_eq!(read(&[('ب', 9), ('\u{c}', 8), ('\n', 7)]), "ب\n");
        // Its own alef and lam, each at its own place, stay as they are.
        assert_eq!(read(&[('أ', 9), ('ل', 8), ('ف', 7)]), "ألف");
        assert_eq!(read(&[('ل', 8), ('أ', 8), ('ن', 7)]), "لأن");
        // A word handed over backwards, whole or in part, with its sign.
        assert_eq!(read(&[('ة', 0), ('ق', 2), ('ي', 4), ('د', 6)]), "ديقة");
        let part = [('ن', 2), ('ا', 4), ('ك', 6), ('م', 8), ('\u{64B}', 2), ('ا', 0)];
        assert_eq!(read(&part), "مكان\u{64B}ا");
        // A mark drawn over its letter is not a joined shape.
        assert_eq!(read(&[('ت', 9), ('\u{64B}', 9)]), "ت\u{64B}");
        // A loose mark returns to its letter and closes the hole it made; real spaces stay.
        let loose = [('\u{651}', 7), (' ', 7), ('ح', 9), ('و', 7), (' ', 6), ('ل', 6), (' ', 5), ('ب', 2)];
        assert_eq!(read(&loose), "حو\u{651} ل ب");
        let torn = [('و', 7), (' ', 7), ('\u{651}', 7), (' ', 6), ('ل', 6)];
        assert_eq!(read(&torn), "و\u{651}ل");
        // The left half of a line came first.
        let halves = [('ة', 3), ('\n', 0), ('ك', 9), ('ي', 4)];
        assert_eq!(read(&halves), "كية");
        // Two lines that a cut word made one, the lower one first.
        let place = |c, x: i16, y| {
            let left = f32::from(x);
            Glyph { c, at: Some((left, y)), left, right: left + 1.0, size: 10.0, index: 0 }
        };
        let mut two = vec![
            place('o', 40, 50.0), place('f', 41, 50.0), place(' ', 0, 50.0), place('e', 20, 50.0),
            place('d', 21, 50.0), place(WORD_CUT, 0, 50.0), place('c', 40, 70.0), place('u', 41, 70.0),
            place(' ', 0, 70.0), place('i', 20, 70.0), place('t', 21, 70.0),
        ];
        straighten_latin(&mut two);
        assert_eq!(two.iter().map(|g| g.c).collect::<String>(), "it cu\u{2}ed of");
        // Nothing but English, and a line that stands on its head.
        assert_eq!(read(&[('o', 40), ('f', 41), (' ', 0), ('a', 30), ('b', 31)]), "ab of");
        assert_eq!(read(&[('a', 41), ('b', 40), (' ', 0), ('o', 31), ('f', 30)]), "ab of");
        // English on an Arabic page, handed over word by word from its end.
        let english = [('ب', 90), ('\n', 0), ('o', 40), ('f', 41), (' ', 0), (',', 32), ('a', 30), ('b', 31)];
        assert_eq!(read(&english), "ب\nab, of");
        let kept = [('ب', 90), ('\n', 0), ('a', 30), ('b', 31), (' ', 32), ('o', 40), ('f', 41)];
        assert_eq!(read(&kept), "ب\nab of");
        assert_eq!(mend_brackets("العدد )10( هنا"), "العدد (10) هنا");
        assert_eq!(mend_brackets("في »كتاب« (1)"), "في «كتاب» (1)");
        // Every part of a web address, not only its words.
        let address = [('ب', 90), ('\n', 0), ('o', 40), ('.', 32), ('a', 30), ('b', 31)];
        assert_eq!(read(&address), "ب\nab. o");
        assert_eq!(mend_brackets("منهج )Panel data ) هنا"), "منهج (Panel data ) هنا");
        for kept in ["أ) أول ب) ثان", "العدد (10) هنا", "أ) أول", "f)x(", "بند )1( و(2)"] {
            assert_eq!(mend_brackets(kept), kept);
        }
    }

    /// A line given as it stands on the page, from left to right, comes out in reading order.
    /// Arabic words are handed over as PDFium does: turned around already.
    #[test]
    fn numbers_and_signs_in_arabic_lines_come_out_in_reading_order() {
        let read = |words: &[(&str, f32)]| {
            let mut glyphs = Vec::new();
            for &(word, left) in words {
                let step = |i: usize| f32::from(u16::try_from(i).unwrap_or(0)) * 5.0;
                let is_arabic = word.chars().any(is_arabic_letter);
                let count = word.chars().count();
                if !glyphs.is_empty() {
                    glyphs.push(Glyph { c: ' ', at: Some((left, 7.0)), left, right: left, size: 10.0, index: 0 });
                }
                for (i, c) in word.chars().enumerate() {
                    let left = left + step(if is_arabic { count - 1 - i } else { i });
                    glyphs.push(Glyph { c, at: Some((left, 7.0)), left, right: left + 5.0, size: 10.0, index: 0 });
                }
            }
            let lines = reading_lines(glyphs);
            lines.iter().flatten().map(|g| g.c).collect::<String>()
        };
        // "3. دراسة": the dot stands to the left of its number.
        assert_eq!(read(&[(".3", 40.0), ("دراسة", 10.0)]), "3. دراسة");
        assert_eq!(read(&[("عام", 50.0), ("،2020", 20.0), ("أثر", 0.0)]), "عام 2020، أثر");
        // Dots and commas inside a number belong to it, and a range reads from the right.
        assert_eq!(read(&[("نحو", 50.0), ("104,000", 10.0)]), "نحو 104,000");
        assert_eq!(read(&[("سنة", 60.0), ("2019-2017", 10.0)]), "سنة 2017-2019");
        // An English line that ends in Arabic words, handed over from its left.
        let journal = [("InternationalJournal", 0.0), ("العلمية", 105.0), ("البيان", 145.0), ("مجلة", 180.0)];
        assert_eq!(read(&journal), "InternationalJournal مجلة البيان العلمية");
        // English inside Arabic keeps its own order.
        assert_eq!(read(&[("من", 60.0), ("Open", 20.0), ("AI", 45.0), ("هنا", 0.0)]), "من Open AI هنا");
    }

    #[test]
    fn cells_of_a_row_are_pieces_of_their_own() {
        let word = |text: &str, left, right| PdfWord {
            text: text.to_owned(), left, right, baseline: 50.0, size: 10.0, bold: false,
        };
        let line = |words| PdfLine { words, ..PdfLine::default() };
        let lines = vec![line(vec![word("اسم", 80.0, 95.0), word("Al", 40.0, 48.0), word("Bo", 51.0, 60.0)])];
        let page = PdfPageLines { width_pt: 100.0, height_pt: 100.0, lines };
        let texts: Vec<_> = page.pieces().into_iter().map(|p| p.text).collect();
        assert_eq!(texts, ["Al Bo", "اسم"]);
    }

    #[test]
    fn v052_annot_search_and_inspect() -> Result<(), Box<dyn std::error::Error>> {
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

        actor.close_document("v052-doc".to_owned());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v062_password_protected_pdf_renders_and_visual_diff()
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

        // 2. Opening with correct password succeeds & renders the page
        let meta = actor.open_document_with_password(
            "v062-locked-ok".to_owned(),
            pdf_locked,
            Some("user-pw-123".to_owned()),
        )?;
        assert_eq!(meta.page_count, 1);

        let generation = actor.next_generation();
        let frame = actor.render_page("v062-locked-ok".to_owned(), 0, 600, 0, generation)?;
        assert!(frame.data.starts_with(b"\x89PNG\r\n\x1a\n"));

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
