//! Converts one document into another format next to it, without ever replacing a file.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use doc_core::{DocError, DocResult};
use engine_pdf::PdfActorHandle;
use engine_sheet::{
    decode_csv_bytes, inspect_spreadsheet, read_sheet_window, rows_to_csv, rows_to_markdown,
    sheets_to_xlsx,
};
use serde::{Deserialize, Serialize};

mod data;
mod page;
mod pdf_markdown;
mod pictures;
#[cfg_attr(not(windows), path = "no_windows_media.rs")]
mod windows_media;

#[cfg(test)]
mod tests;

// Error details the UI explains in words.
/// A PDF without a text layer.
pub const NO_TEXT: &str = "NO_TEXT_IN_DOCUMENT";
/// Structured data that has no rows and columns.
pub const NOT_A_TABLE: &str = "NOT_A_TABLE";
/// TOML holds named values only: no bare list and no empty value.
pub const NOT_FOR_TOML: &str = "NOT_FOR_TOML";
pub const TOO_LONG_TO_PRINT: &str = "TOO_LONG_TO_PRINT";
/// Windows reads this type only with an extension from the Microsoft Store.
pub const CODEC_MISSING: &str = "CODEC_MISSING";

const RENDER_DPI: f32 = 200.0;
/// About three thousand pages; beyond this the browser needs minutes and gigabytes.
const MAX_PRINT_CELLS: usize = 200_000;
const MAX_PRINT_TEXT: usize = 4 * 1024 * 1024;
/// Wider tables are printed on a sideways page.
const PORTRAIT_COLUMNS: usize = 7;

static DOC_SEQ: AtomicU64 = AtomicU64::new(1);

/// What a file is, which decides the formats it can become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Document,
    OldDocument,
    Workbook,
    /// Read for its values only; the Office pack cannot lay these out.
    OldWorkbook,
    Table,
    Image,
    Svg,
    /// Camera and phone pictures that Windows decodes.
    Photo,
    Audio,
    Video,
    Data,
    Markdown,
    Text,
}

/// Every type the wheel accepts. `nsis/hooks.nsh` lists the same extensions.
pub const EXTENSIONS: &[(&str, Kind)] = &[
    ("pdf", Kind::Pdf),
    ("docx", Kind::Document),
    ("pptx", Kind::Document),
    ("doc", Kind::OldDocument),
    ("ppt", Kind::OldDocument),
    ("xlsx", Kind::Workbook),
    ("xlsm", Kind::Workbook),
    ("xlsb", Kind::OldWorkbook),
    ("xls", Kind::OldWorkbook),
    ("ods", Kind::OldWorkbook),
    ("csv", Kind::Table),
    ("tsv", Kind::Table),
    ("png", Kind::Image),
    ("jpg", Kind::Image),
    ("jpeg", Kind::Image),
    ("jpe", Kind::Image),
    ("jfif", Kind::Image),
    ("webp", Kind::Image),
    ("gif", Kind::Image),
    ("bmp", Kind::Image),
    ("tif", Kind::Image),
    ("tiff", Kind::Image),
    ("ico", Kind::Image),
    ("tga", Kind::Image),
    ("qoi", Kind::Image),
    ("pbm", Kind::Image),
    ("pgm", Kind::Image),
    ("ppm", Kind::Image),
    ("pnm", Kind::Image),
    ("dds", Kind::Image),
    ("hdr", Kind::Image),
    ("exr", Kind::Image),
    ("ff", Kind::Image),
    ("svg", Kind::Svg),
    ("heic", Kind::Photo),
    ("heif", Kind::Photo),
    ("avif", Kind::Photo),
    ("jxr", Kind::Photo),
    ("wdp", Kind::Photo),
    ("dng", Kind::Photo),
    ("cr2", Kind::Photo),
    ("cr3", Kind::Photo),
    ("nef", Kind::Photo),
    ("arw", Kind::Photo),
    ("orf", Kind::Photo),
    ("rw2", Kind::Photo),
    ("raf", Kind::Photo),
    ("mp3", Kind::Audio),
    ("wav", Kind::Audio),
    ("m4a", Kind::Audio),
    ("aac", Kind::Audio),
    ("flac", Kind::Audio),
    ("wma", Kind::Audio),
    ("amr", Kind::Audio),
    ("mp4", Kind::Video),
    ("m4v", Kind::Video),
    ("mov", Kind::Video),
    ("mkv", Kind::Video),
    ("webm", Kind::Video),
    ("avi", Kind::Video),
    ("wmv", Kind::Video),
    ("3gp", Kind::Video),
    ("mts", Kind::Video),
    ("m2ts", Kind::Video),
    ("json", Kind::Data),
    ("yaml", Kind::Data),
    ("yml", Kind::Data),
    ("toml", Kind::Data),
    ("md", Kind::Markdown),
    ("markdown", Kind::Markdown),
    ("txt", Kind::Text),
    ("log", Kind::Text),
    ("ini", Kind::Text),
    ("conf", Kind::Text),
];

#[must_use]
pub fn kind_of(path: &Path) -> Option<Kind> {
    let ext = extension_of(path);
    EXTENSIONS.iter().find(|(known, _)| *known == ext).map(|(_, kind)| *kind)
}

/// Types the wheel offers only when the user asks for the extra formats.
#[must_use]
pub fn is_extra(path: &Path) -> bool {
    const EVERYDAY_IMAGES: [&str; 10] =
        ["png", "jpg", "jpeg", "jpe", "jfif", "webp", "gif", "bmp", "tif", "tiff"];
    match kind_of(path) {
        Some(Kind::Svg | Kind::Photo | Kind::Audio | Kind::Video) => true,
        Some(Kind::Image) => !EVERYDAY_IMAGES.contains(&extension_of(path).as_str()),
        Some(Kind::Data) => extension_of(path) != "json",
        _ => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    Pdf,
    Png,
    Jpg,
    Webp,
    Tiff,
    Bmp,
    Gif,
    Ico,
    Txt,
    Docx,
    Csv,
    Tsv,
    Xlsx,
    Markdown,
    Html,
    Json,
    Yaml,
    Toml,
    Mp3,
    M4a,
    Wav,
    Flac,
    Wma,
    Mp4,
    Wmv,
}

impl Target {
    /// For the checks that keep the page's labels and this list in step.
    pub const ALL: [Self; 25] = [
        Self::Pdf, Self::Png, Self::Jpg, Self::Webp, Self::Tiff, Self::Bmp, Self::Gif, Self::Ico,
        Self::Txt, Self::Docx, Self::Csv, Self::Tsv, Self::Xlsx, Self::Markdown, Self::Html, Self::Json,
        Self::Yaml, Self::Toml, Self::Mp3, Self::M4a, Self::Wav, Self::Flac, Self::Wma, Self::Mp4,
        Self::Wmv,
    ];

    /// See [`is_extra`].
    #[must_use]
    pub const fn is_extra(self) -> bool {
        !matches!(
            self,
            Self::Pdf | Self::Png | Self::Jpg | Self::Webp | Self::Txt | Self::Docx | Self::Csv | Self::Tsv
                | Self::Xlsx | Self::Markdown | Self::Html | Self::Json
        )
    }

    const fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Tiff => "tiff",
            Self::Bmp => "bmp",
            Self::Gif => "gif",
            Self::Ico => "ico",
            Self::Txt => "txt",
            Self::Docx => "docx",
            Self::Csv => "csv",
            Self::Tsv => "tsv",
            Self::Xlsx => "xlsx",
            Self::Markdown => "md",
            Self::Html => "html",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Toml => "toml",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Wma => "wma",
            Self::Mp4 => "mp4",
            Self::Wmv => "wmv",
        }
    }

    /// The format a file already has, whichever of its extensions it uses.
    fn of_file(path: &Path) -> Option<Self> {
        let ext = match extension_of(path).as_str() {
            "jpeg" | "jpe" | "jfif" => "jpg".to_owned(),
            "tif" => "tiff".to_owned(),
            "yml" => "yaml".to_owned(),
            "m4v" => "mp4".to_owned(),
            other => other.to_owned(),
        };
        Self::ALL.into_iter().find(|t| t.extension() == ext)
    }
}

/// Width and height in points.
pub type Paper = (f64, f64);

/// Engines the app owns, passed in so this crate stays free of windows and packs.
pub struct Engines<'a> {
    pub pdf: &'a PdfActorHandle,
    pub office_pdf: &'a dyn Fn(&Path) -> DocResult<PathBuf>,
    pub office_text: &'a dyn Fn(&Path) -> DocResult<String>,
    /// Writes the PDF to the second path as a Word document.
    pub pdf_word: &'a dyn Fn(&Path, &Path) -> DocResult<()>,
    /// Prints a page to PDF on this paper.
    pub html_pdf: &'a dyn Fn(&str, Paper) -> DocResult<Vec<u8>>,
}

/// Called with `(done, total)`; returning `false` cancels the conversion.
pub type Progress<'a> = dyn FnMut(usize, usize) -> bool + 'a;

type SheetRows = (String, Vec<Vec<String>>);

/// Formats offered for a file, never including its own format.
#[must_use]
pub fn targets_for(path: &Path) -> Vec<Target> {
    use Target::{
        Bmp, Csv, Docx, Flac, Gif, Html, Ico, Jpg, Json, M4a, Markdown, Mp3, Mp4, Pdf, Png, Tiff, Toml,
        Tsv, Txt, Wav, Webp, Wma, Wmv, Xlsx, Yaml,
    };
    let offered: &[Target] = match kind_of(path) {
        Some(Kind::Pdf) => &[Png, Jpg, Webp, Tiff, Docx, Markdown, Txt],
        Some(Kind::Document) => &[Pdf, Png, Jpg, Txt],
        Some(Kind::OldDocument) => &[Txt],
        Some(Kind::Workbook) => &[Pdf, Csv, Tsv, Json, Html, Markdown],
        Some(Kind::OldWorkbook | Kind::Table) => &[Xlsx, Pdf, Csv, Tsv, Json, Html, Markdown],
        Some(Kind::Image) => &[Png, Jpg, Webp, Pdf, Tiff, Bmp, Gif, Ico],
        Some(Kind::Svg) => &[Png, Jpg, Webp, Pdf, Tiff, Ico],
        Some(Kind::Data) => &[Json, Yaml, Toml, Csv, Xlsx],
        Some(Kind::Markdown | Kind::Text) => &[Pdf, Html],
        Some(Kind::Photo) if cfg!(windows) => &[Jpg, Png, Webp, Pdf, Tiff, Bmp],
        Some(Kind::Audio) if cfg!(windows) => &[Mp3, M4a, Wav, Flac, Wma],
        Some(Kind::Video) if cfg!(windows) => &[Mp4, Mp3, M4a, Wav, Wmv],
        Some(Kind::Photo | Kind::Audio | Kind::Video) | None => &[],
    };
    let own = Target::of_file(path);
    offered.iter().copied().filter(|t| Some(*t) != own).collect()
}

/// Formats every one of the files can become, with the rare ones only when `extra` is set.
#[must_use]
pub fn common_targets(paths: &[PathBuf], extra: bool) -> Vec<Target> {
    let Some((first, rest)) = paths.split_first() else {
        return Vec::new();
    };
    let mut shared = targets_for(first);
    shared.retain(|t| extra || !t.is_extra());
    for path in rest {
        let other = targets_for(path);
        shared.retain(|t| other.contains(t));
    }
    shared
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addon {
    Office,
    Pdf,
}

/// The optional add-on that does this conversion, if any.
#[must_use]
pub fn needs_addon(path: &Path, target: Target) -> Option<Addon> {
    match (kind_of(path), target) {
        (Some(Kind::Document | Kind::OldDocument), _) | (Some(Kind::Workbook), Target::Pdf) => {
            Some(Addon::Office)
        }
        (Some(Kind::Pdf), Target::Docx) => Some(Addon::Pdf),
        _ => None,
    }
}

/// Convert `src` into `out_dir` and return the new file, or folder when there are several outputs.
pub fn convert(
    src: &Path,
    target: Target,
    out_dir: &Path,
    engines: &Engines<'_>,
    progress: &mut Progress<'_>,
) -> DocResult<PathBuf> {
    let kind = kind_of(src).filter(|_| targets_for(src).contains(&target));
    let Some(kind) = kind else {
        return Err(DocError::UnsupportedFormat { extension: extension_of(src) });
    };
    let stem = src.file_stem().map_or_else(|| "document".into(), |s| s.to_string_lossy());
    let stem = stem.as_ref();
    let save = |bytes: &[u8]| write_new(out_dir, stem, target.extension(), bytes);

    match (kind, target) {
        (Kind::Pdf, Target::Txt) => {
            let pages = pdf_pages(engines.pdf, src, progress, PdfActorHandle::extract_page_text)?;
            if pages.iter().all(|text| text.trim().is_empty()) {
                return Err(engine_error(NO_TEXT));
            }
            save(pages.join("\n\n").as_bytes())
        }
        (Kind::Pdf, Target::Markdown) => {
            let pages = pdf_pages(engines.pdf, src, progress, PdfActorHandle::extract_page_lines)?;
            if pages.iter().all(|page| page.lines.is_empty()) {
                return Err(engine_error(NO_TEXT));
            }
            save(pdf_markdown::write(&pages).as_bytes())
        }
        (Kind::Pdf, Target::Docx) => {
            step(progress, 0, 1)?;
            // Our own reader says it when the file is damaged or needs a password.
            drop(OpenPdf::open(engines.pdf, src)?);
            write_through(write_new(out_dir, stem, target.extension(), &[])?, |path| {
                (engines.pdf_word)(src, path)?;
                step(progress, 1, 1)
            })
        }
        (Kind::Pdf, _) => pdf_images(engines.pdf, src, target, out_dir, stem, progress),
        (Kind::Document | Kind::Workbook, Target::Pdf) => {
            save(&fs::read(office_pdf(engines, src, progress)?)?)
        }
        (Kind::Document, Target::Png | Target::Jpg) => {
            let pdf = office_pdf(engines, src, progress)?;
            pdf_images(engines.pdf, &pdf, target, out_dir, stem, progress)
        }
        (Kind::Audio | Kind::Video, _) => {
            // Windows writes into a file it is given, so the name is claimed first.
            write_through(write_new(out_dir, stem, target.extension(), &[])?, |path| {
                windows_media::transcode(src, target, path, progress)
            })
        }
        _ => {
            step(progress, 0, 1)?;
            let bytes = match (kind, target) {
                (Kind::Document | Kind::OldDocument, _) => (engines.office_text)(src)?.into_bytes(),
                (Kind::Image | Kind::Svg | Kind::Photo, _) => pictures::convert(src, target)?,
                (Kind::Markdown | Kind::Text, _) => {
                    let text = decode_csv_bytes(&fs::read(src)?);
                    if target == Target::Pdf && text.len() > MAX_PRINT_TEXT {
                        return Err(engine_error(TOO_LONG_TO_PRINT));
                    }
                    let html = if kind == Kind::Markdown {
                        page::from_markdown(stem, &text, src.parent().unwrap_or(Path::new("")))
                    } else {
                        page::from_text(stem, &text)
                    };
                    html_or_pdf(engines, target, html, page::paper(&text))?
                }
                (Kind::Data, Target::Json | Target::Yaml | Target::Toml) => {
                    data::write(&data::read(src)?, target)?.into_bytes()
                }
                _ => {
                    let sheets = if kind == Kind::Data {
                        data::to_sheets(&data::read(src)?)?
                    } else {
                        read_sheets(src, progress)?
                    };
                    match (target, sheets.as_slice()) {
                        (Target::Csv | Target::Tsv, [(_, rows)]) => {
                            rows_to_csv(rows, delimiter(target))?
                        }
                        (Target::Csv | Target::Tsv, _) => {
                            return write_csv_folder(out_dir, stem, target, &sheets, progress);
                        }
                        (Target::Xlsx, _) => sheets_to_xlsx(&sheets)?,
                        (Target::Json, _) => {
                            data::write(&data::from_sheets(&sheets), target)?.into_bytes()
                        }
                        (Target::Html | Target::Pdf, _) => {
                            let cells = sheets.iter().flat_map(|(_, rows)| rows).map(Vec::len).sum();
                            if target == Target::Pdf && MAX_PRINT_CELLS < cells {
                                return Err(engine_error(TOO_LONG_TO_PRINT));
                            }
                            let widest = sheets.iter().flat_map(|(_, rows)| rows).map(Vec::len).max();
                            let is_wide = widest.is_some_and(|w| w > PORTRAIT_COLUMNS);
                            let paper = if is_wide { (page::A4.1, page::A4.0) } else { page::A4 };
                            html_or_pdf(engines, target, page::from_sheets(stem, &sheets), paper)?
                        }
                        _ => sheets_markdown(&sheets).into_bytes(),
                    }
                }
            };
            step(progress, 1, 1)?;
            save(&bytes)
        }
    }
}

/// Let `write` fill the new file at `path`, and take the file away when that fails.
fn write_through(path: PathBuf, write: impl FnOnce(&Path) -> DocResult<()>) -> DocResult<PathBuf> {
    match write(&path) {
        Ok(()) => Ok(path),
        Err(err) => {
            let _ = fs::remove_file(&path);
            Err(err)
        }
    }
}

fn html_or_pdf(
    engines: &Engines<'_>,
    target: Target,
    html: String,
    paper: Paper,
) -> DocResult<Vec<u8>> {
    if target == Target::Pdf { (engines.html_pdf)(&html, paper) } else { Ok(html.into_bytes()) }
}

/// The picture itself, the first page of a PDF or a frame of a video, as a small PNG.
pub fn thumbnail(pdf: &PdfActorHandle, src: &Path, width_px: u32) -> DocResult<Vec<u8>> {
    let img = match kind_of(src) {
        Some(Kind::Pdf) => return OpenPdf::open(pdf, src)?.render(0, width_px),
        Some(Kind::Audio | Kind::Video) => windows_media::cover(src, width_px)?,
        _ => pictures::load(src)?.0,
    };
    pictures::encode(&img.thumbnail(width_px, width_px), Target::Png)
}

fn step(progress: &mut Progress<'_>, done: usize, total: usize) -> DocResult<()> {
    if progress(done, total) { Ok(()) } else { Err(DocError::RenderCancelled) }
}

fn engine_error(detail: impl std::fmt::Display) -> DocError {
    DocError::EngineFailure { detail: detail.to_string() }
}

/// Unlocks the PDF again however the conversion ends.
struct OpenPdf<'a> {
    actor: &'a PdfActorHandle,
    id: String,
    page_widths_pt: Vec<f32>,
}

impl<'a> OpenPdf<'a> {
    fn open(actor: &'a PdfActorHandle, path: &Path) -> DocResult<Self> {
        let id = format!("convert-{}", DOC_SEQ.fetch_add(1, Ordering::Relaxed));
        let meta = actor.open_document(id.clone(), path.to_path_buf())?;
        let page_widths_pt = meta.page_dimensions.iter().map(|d| d.width_pt).collect();
        Ok(Self { actor, id, page_widths_pt })
    }

    fn render(&self, page: usize, width_px: u32) -> DocResult<Vec<u8>> {
        // The newest possible generation: scrolling in the viewer must not cancel this render.
        self.actor
            .render_page(self.id.clone(), page, width_px, 0, u64::MAX)
            .map(|frame| frame.data.to_vec())
    }
}

impl Drop for OpenPdf<'_> {
    fn drop(&mut self) {
        self.actor.close_document(std::mem::take(&mut self.id));
    }
}

fn office_pdf(
    engines: &Engines<'_>,
    src: &Path,
    progress: &mut Progress<'_>,
) -> DocResult<PathBuf> {
    step(progress, 0, 1)?;
    let pdf = (engines.office_pdf)(src)?;
    step(progress, 1, 1)?;
    Ok(pdf)
}

fn pdf_pages<T>(
    actor: &PdfActorHandle,
    src: &Path,
    progress: &mut Progress<'_>,
    read: impl Fn(&PdfActorHandle, String, usize) -> DocResult<T>,
) -> DocResult<Vec<T>> {
    let pdf = OpenPdf::open(actor, src)?;
    let total = pdf.page_widths_pt.len();
    let mut pages = Vec::with_capacity(total);
    for page in 0..total {
        step(progress, page, total)?;
        pages.push(read(actor, pdf.id.clone(), page)?);
    }
    step(progress, total, total)?;
    Ok(pages)
}

fn pdf_images(
    actor: &PdfActorHandle,
    src: &Path,
    target: Target,
    out_dir: &Path,
    stem: &str,
    progress: &mut Progress<'_>,
) -> DocResult<PathBuf> {
    let pdf = OpenPdf::open(actor, src)?;
    let render = |page: usize, width_pt: f32| -> DocResult<Vec<u8>> {
        let png = pdf.render(page, (width_pt / 72.0 * RENDER_DPI).round() as u32)?;
        // Also for PNG: the viewer's frames are barely compressed, to draw fast.
        pictures::encode(&image::load_from_memory(&png).map_err(engine_error)?, target)
    };
    let total = pdf.page_widths_pt.len();
    step(progress, 0, total)?;
    if let [width_pt] = pdf.page_widths_pt[..] {
        let bytes = render(0, width_pt)?;
        step(progress, 1, 1)?;
        return write_new(out_dir, stem, target.extension(), &bytes);
    }
    let digits = total.to_string().len();
    let mut folder = NewFolder::create(out_dir, stem)?;
    for (page, width_pt) in pdf.page_widths_pt.iter().enumerate() {
        let name = format!("{stem}-{:0digits$}", page + 1);
        folder.write(&name, target.extension(), &render(page, *width_pt)?)?;
        step(progress, page + 1, total)?;
    }
    Ok(folder.keep())
}

fn read_sheets(src: &Path, progress: &mut Progress<'_>) -> DocResult<Vec<SheetRows>> {
    let names = inspect_spreadsheet("convert", src)?.sheet_names;
    let total = names.len();
    let mut sheets = Vec::with_capacity(total);
    for (done, name) in names.into_iter().enumerate() {
        step(progress, done, total)?;
        let rows = read_sheet_window(src, Some(&name), 0, usize::MAX)?.rows;
        sheets.push((name, rows));
    }
    step(progress, total, total)?;
    Ok(sheets)
}

fn sheets_markdown(sheets: &[SheetRows]) -> String {
    if let [(_, rows)] = sheets {
        return rows_to_markdown(rows);
    }
    let parts: Vec<_> = sheets
        .iter()
        .map(|(name, rows)| format!("## {name}\n\n{}", rows_to_markdown(rows)))
        .collect();
    parts.join("\n")
}

const fn delimiter(target: Target) -> u8 {
    if matches!(target, Target::Tsv) { b'\t' } else { b',' }
}

fn write_csv_folder(
    out_dir: &Path,
    stem: &str,
    target: Target,
    sheets: &[SheetRows],
    progress: &mut Progress<'_>,
) -> DocResult<PathBuf> {
    let mut folder = NewFolder::create(out_dir, stem)?;
    for (done, (name, rows)) in sheets.iter().enumerate() {
        step(progress, done, sheets.len())?;
        let safe = name.replace(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c), "_");
        folder.write(&safe, target.extension(), &rows_to_csv(rows, delimiter(target))?)?;
    }
    Ok(folder.keep())
}

/// A folder this conversion made. Unless kept, it goes away with the files written into it.
struct NewFolder {
    path: PathBuf,
    files: Vec<PathBuf>,
    kept: bool,
}

impl NewFolder {
    fn create(parent: &Path, stem: &str) -> DocResult<Self> {
        let path = first_free(parent, stem, "", |path| fs::create_dir(path))?.0;
        Ok(Self { path, files: Vec::new(), kept: false })
    }

    fn write(&mut self, stem: &str, ext: &str, bytes: &[u8]) -> DocResult<()> {
        self.files.push(write_new(&self.path, stem, ext, bytes)?);
        Ok(())
    }

    fn keep(mut self) -> PathBuf {
        self.kept = true;
        self.path.clone()
    }
}

impl Drop for NewFolder {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
        // Not recursive: anything the user put here meanwhile stays.
        let _ = fs::remove_dir(&self.path);
    }
}

/// `create_new` claims the name atomically, so a file that appears meanwhile is never replaced.
fn write_new(dir: &Path, stem: &str, ext: &str, bytes: &[u8]) -> DocResult<PathBuf> {
    let (path, mut file) = first_free(dir, stem, ext, |path| {
        OpenOptions::new().write(true).create_new(true).open(path)
    })?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = written {
        let _ = fs::remove_file(&path);
        return Err(err.into());
    }
    Ok(path)
}

fn first_free<T>(
    dir: &Path,
    stem: &str,
    ext: &str,
    claim: impl Fn(&Path) -> io::Result<T>,
) -> DocResult<(PathBuf, T)> {
    let dot = if ext.is_empty() { "" } else { "." };
    for n in 1..10_000 {
        let suffix = if n == 1 { String::new() } else { format!(" ({n})") };
        let path = dir.join(format!("{stem}{suffix}{dot}{ext}"));
        match claim(&path) {
            Ok(claimed) => return Ok((path, claimed)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            // Windows reports a folder holding this name as "access denied".
            Err(_) if path.exists() => {}
            Err(err) => return Err(err.into()),
        }
    }
    Err(engine_error(format!("no free name for {stem}")))
}

fn extension_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}
