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
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use pdfium_render::prelude::*;

const MAX_IN_MEMORY_PDF_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
struct CachedPdfDoc {
    path: PathBuf,
    revision: u64,
    bytes: Option<Arc<Vec<u8>>>,
}

impl CachedPdfDoc {
    fn from_path(path: PathBuf, revision: u64) -> DocResult<Self> {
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
        })
    }
}

fn load_pdf_readonly<'a>(
    pdfium: &'a Pdfium,
    cached: &'a CachedPdfDoc,
) -> Result<PdfDocument<'a>, PdfiumError> {
    match &cached.bytes {
        Some(buf) => pdfium.load_pdf_from_byte_slice(buf.as_slice(), None),
        None => pdfium.load_pdf_from_file(&cached.path, None),
    }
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
}

enum ActorJob {
    Register {
        doc_id: String,
        path: PathBuf,
        reply: mpsc::Sender<DocResult<DocumentMeta>>,
    },
    ReloadDocument {
        doc_id: String,
        path: PathBuf,
        reply: mpsc::Sender<DocResult<DocumentMeta>>,
    },
    RenderPage {
        doc_id: String,
        page_index: usize,
        target_width_px: u32,
        rotation_deg: u16,
        generation: u64,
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
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::Register {
                doc_id,
                path,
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
        let (reply_tx, reply_rx) = mpsc::channel();
        self.sender
            .send(ActorJob::ReloadDocument {
                doc_id,
                path,
                reply: reply_tx,
            })
            .map_err(|_| DocError::EngineFailure {
                detail: "PDFium actor channel closed".to_owned(),
            })?;

        reply_rx.recv().map_err(|_| DocError::EngineFailure {
            detail: "PDFium actor dropped reload reply".to_owned(),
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
                reply,
            } => {
                let res = CachedPdfDoc::from_path(path, 1).and_then(|cached| {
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
                reply,
            } => {
                let next_rev = docs.get(&doc_id).map_or(1, |d| d.revision.saturating_add(1));
                frame_cache.retain_by_key(|k| k.doc_id != doc_id);
                let res = CachedPdfDoc::from_path(path, next_rev).and_then(|cached| {
                    ensure_pdfium(&locator, &mut pdfium_opt).and_then(|pdfium| {
                        inspect_pdf(pdfium, &doc_id, &cached).inspect(|_| {
                            docs.insert(doc_id, cached);
                        })
                    })
                });
                let _ = reply.send(res);
            }
            ActorJob::RenderPage {
                doc_id,
                page_index,
                target_width_px,
                rotation_deg,
                generation,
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
    let doc = load_pdf_readonly(pdfium, cached).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening PDF '{}': {err}", cached.path.display()),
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
        .set_target_width(width_i32);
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
        if let Ok(page) = pages.get(idx)
            && let Ok(text_page) = page.text()
            && text_page.all().to_lowercase().contains(&needle)
        {
            matches.push(usize::try_from(idx).unwrap_or(0));
        }
    }
    Ok(matches)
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

#[cfg(test)]
mod tests {
    use super::*;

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

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let res_dir = manifest_dir
            .join("..")
            .join("..")
            .join("src-tauri")
            .join("resources");
        if res_dir.join(PdfiumLocator::library_filename()).is_file() {
            let actor = PdfActorHandle::spawn(PdfiumLocator {
                resource_dir: Some(res_dir),
            })?;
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
}
