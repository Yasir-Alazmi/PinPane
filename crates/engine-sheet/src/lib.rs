use std::collections::VecDeque;
use std::fs;
use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use calamine::{Data, Reader, open_workbook_auto};
use doc_core::{
    AtomicFileWriter, DocError, DocResult, DocumentFormat, DocumentMeta, FileFingerprint,
    SafeArchiveGuard, SheetWindow,
};

const MAX_CACHED_SHEETS: usize = 6;
const MAX_CACHED_SHEET_BYTES: usize = 48 * 1024 * 1024;

#[derive(Debug, Clone)]
struct ParsedSheetEntry {
    doc_id: String,
    sheet_name: String,
    path: PathBuf,
    fingerprint: FileFingerprint,
    sheet_names: Vec<String>,
    total_cols: usize,
    rows: Arc<Vec<Vec<String>>>,
    is_rtl_hint: bool,
    estimated_bytes: usize,
}

/// Bounded in-memory sheet cache eliminating repeated disk reads and ZIP reparses on scroll.
#[derive(Debug, Default)]
pub struct SheetReadCache {
    entries: RwLock<VecDeque<ParsedSheetEntry>>,
}

impl SheetReadCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evict all cached sheets belonging to a closed or reloaded document tab.
    pub fn evict_doc(&self, doc_id: &str) {
        if let Ok(mut guard) = self.entries.write() {
            guard.retain(|e| e.doc_id != doc_id);
        }
    }

    fn get_valid(&self, doc_id: &str, sheet_name: &str, path: &Path) -> Option<ParsedSheetEntry> {
        let candidate = {
            let guard = self.entries.read().ok()?;
            guard
                .iter()
                .find(|e| e.doc_id == doc_id && e.sheet_name == sheet_name && e.path == path)
                .cloned()?
        };
        if candidate.fingerprint.matches_disk(path).unwrap_or(false) {
            return Some(candidate);
        }
        if let Ok(mut guard) = self.entries.write() {
            guard.retain(|e| !(e.doc_id == doc_id && e.sheet_name == sheet_name));
        }
        None
    }

    fn insert(&self, entry: ParsedSheetEntry) {
        if entry.estimated_bytes > MAX_CACHED_SHEET_BYTES {
            return;
        }
        let Ok(mut guard) = self.entries.write() else {
            return;
        };
        guard.retain(|e| !(e.doc_id == entry.doc_id && e.sheet_name == entry.sheet_name));
        guard.push_back(entry);
        let mut total: usize = guard.iter().map(|e| e.estimated_bytes).sum();
        while guard.len() > MAX_CACHED_SHEETS || total > MAX_CACHED_SHEET_BYTES {
            if let Some(evicted) = guard.pop_front() {
                total = total.saturating_sub(evicted.estimated_bytes);
            } else {
                break;
            }
        }
    }
}

/// Fast cached spreadsheet inspection warming the first sheet window in a single parse.
pub fn inspect_spreadsheet_cached(
    cache: &SheetReadCache,
    doc_id: &str,
    path: &Path,
) -> DocResult<DocumentMeta> {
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
        .unwrap_or("Sheet")
        .to_owned();

    if format == DocumentFormat::Csv {
        let entry = load_csv_cached(cache, doc_id, path)?;
        return Ok(DocumentMeta {
            id: doc_id.to_owned(),
            path: path.to_string_lossy().into_owned(),
            title,
            format,
            page_count: entry.rows.len().max(1),
            sheet_names: entry.sheet_names,
            is_rtl_hint: entry.is_rtl_hint,
            file_size_bytes,
            page_dimensions: Vec::new(),
        });
    }

    let workbook = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    })?;
    let sheet_names = workbook.sheet_names();
    let mut is_rtl_hint = false;
    if let Some(first) = sheet_names.first()
        && let Ok(entry) = load_workbook_sheet_cached(cache, doc_id, path, first, &sheet_names)
    {
        is_rtl_hint = entry.is_rtl_hint;
    }

    Ok(DocumentMeta {
        id: doc_id.to_owned(),
        path: path.to_string_lossy().into_owned(),
        title,
        format,
        page_count: sheet_names.len().max(1),
        sheet_names,
        is_rtl_hint,
        file_size_bytes,
        page_dimensions: Vec::new(),
    })
}

/// Fast virtualized scroll slice served from `SheetReadCache` in <0.1ms when hot.
pub fn read_sheet_window_cached(
    cache: &SheetReadCache,
    doc_id: &str,
    path: &Path,
    sheet_name: Option<&str>,
    start_row: usize,
    limit: usize,
) -> DocResult<SheetWindow> {
    let format = DocumentFormat::from_path(path).ok_or_else(|| DocError::UnsupportedFormat {
        extension: path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_owned(),
    })?;

    if format == DocumentFormat::Csv {
        let entry = load_csv_cached(cache, doc_id, path)?;
        return Ok(slice_entry_window(&entry, start_row, limit));
    }

    if format.is_ooxml_archive() {
        SafeArchiveGuard::default().validate_path(path)?;
    }

    let target_name = match sheet_name {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => {
            let wb = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
                detail: format!("failed inspecting sheets: {err}"),
            })?;
            wb.sheet_names()
                .into_iter()
                .next()
                .ok_or_else(|| DocError::CorruptedDocument {
                    detail: "workbook contains no worksheets".to_owned(),
                })?
        }
    };

    if let Some(cached) = cache.get_valid(doc_id, &target_name, path) {
        return Ok(slice_entry_window(&cached, start_row, limit));
    }

    let wb = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    })?;
    let all_names = wb.sheet_names();
    let entry = load_workbook_sheet_cached(cache, doc_id, path, &target_name, &all_names)?;
    Ok(slice_entry_window(&entry, start_row, limit))
}

fn slice_entry_window(entry: &ParsedSheetEntry, start_row: usize, limit: usize) -> SheetWindow {
    let total_rows = entry.rows.len();
    let clamped_start = start_row.min(total_rows);
    let end = clamped_start.saturating_add(limit).min(total_rows);
    SheetWindow {
        sheet_name: entry.sheet_name.clone(),
        total_rows,
        total_cols: entry.total_cols,
        start_row: clamped_start,
        rows: entry.rows[clamped_start..end].to_vec(),
        is_rtl_hint: entry.is_rtl_hint,
    }
}

fn load_csv_cached(
    cache: &SheetReadCache,
    doc_id: &str,
    path: &Path,
) -> DocResult<ParsedSheetEntry> {
    if let Some(hit) = cache.get_valid(doc_id, "CSV", path) {
        return Ok(hit);
    }
    let fingerprint = FileFingerprint::capture(path)?;
    let raw = fs::read(path)?;
    let decoded = decode_csv_bytes(&raw);
    let delimiter = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tsv"))
    {
        b'\t'
    } else {
        b','
    };

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(Cursor::new(decoded.as_bytes()));

    let mut total_cols: usize = 0;
    let mut rows = Vec::new();
    let mut rtl_detected = false;
    let mut est_bytes: usize = 0;

    for record_res in reader.records() {
        let record = record_res.map_err(|err| DocError::CorruptedDocument {
            detail: format!("malformed CSV record: {err}"),
        })?;
        total_cols = total_cols.max(record.len());
        let mut row_vec = Vec::with_capacity(record.len());
        for cell in &record {
            if !rtl_detected && contains_arabic_or_hebrew(cell) {
                rtl_detected = true;
            }
            est_bytes = est_bytes.saturating_add(cell.len().saturating_add(24));
            row_vec.push(cell.to_owned());
        }
        rows.push(row_vec);
    }

    let entry = ParsedSheetEntry {
        doc_id: doc_id.to_owned(),
        sheet_name: "CSV".to_owned(),
        path: path.to_path_buf(),
        fingerprint,
        sheet_names: vec!["CSV".to_owned()],
        total_cols,
        rows: Arc::new(rows),
        is_rtl_hint: rtl_detected,
        estimated_bytes: est_bytes,
    };
    cache.insert(entry.clone());
    Ok(entry)
}

fn load_workbook_sheet_cached(
    cache: &SheetReadCache,
    doc_id: &str,
    path: &Path,
    sheet_name: &str,
    sheet_names: &[String],
) -> DocResult<ParsedSheetEntry> {
    if let Some(hit) = cache.get_valid(doc_id, sheet_name, path) {
        return Ok(hit);
    }
    let fingerprint = FileFingerprint::capture(path)?;
    let mut workbook = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    })?;
    let range = workbook
        .worksheet_range(sheet_name)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("failed reading sheet '{sheet_name}': {err}"),
        })?;

    let total_cols = range.width();
    let mut rows = Vec::with_capacity(range.height());
    let mut rtl_detected = false;
    let mut est_bytes: usize = 0;

    for row in range.rows() {
        let mut cells = Vec::with_capacity(row.len());
        for cell in row {
            let text = format_calamine_cell(cell);
            if !rtl_detected && contains_arabic_or_hebrew(&text) {
                rtl_detected = true;
            }
            est_bytes = est_bytes.saturating_add(text.len().saturating_add(24));
            cells.push(text);
        }
        rows.push(cells);
    }

    let entry = ParsedSheetEntry {
        doc_id: doc_id.to_owned(),
        sheet_name: sheet_name.to_owned(),
        path: path.to_path_buf(),
        fingerprint,
        sheet_names: sheet_names.to_vec(),
        total_cols,
        rows: Arc::new(rows),
        is_rtl_hint: rtl_detected,
        estimated_bytes: est_bytes,
    };
    cache.insert(entry.clone());
    Ok(entry)
}

/// Inspect workbook/CSV metadata after validating OOXML archives with `SafeArchiveGuard`.
pub fn inspect_spreadsheet(doc_id: &str, path: &Path) -> DocResult<DocumentMeta> {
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
        .unwrap_or("Sheet")
        .to_owned();

    if format == DocumentFormat::Csv {
        let sample = read_csv_window(path, 0, 20)?;
        return Ok(DocumentMeta {
            id: doc_id.to_owned(),
            path: path.to_string_lossy().into_owned(),
            title,
            format,
            page_count: sample.total_rows.max(1),
            sheet_names: vec!["CSV".to_owned()],
            is_rtl_hint: sample.is_rtl_hint,
            file_size_bytes,
            page_dimensions: Vec::new(),
        });
    }

    let workbook = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    })?;
    let sheet_names = workbook.sheet_names();
    let first_window = if let Some(first) = sheet_names.first() {
        read_workbook_window(path, first, 0, 20).ok()
    } else {
        None
    };

    Ok(DocumentMeta {
        id: doc_id.to_owned(),
        path: path.to_string_lossy().into_owned(),
        title,
        format,
        page_count: sheet_names.len().max(1),
        sheet_names,
        is_rtl_hint: first_window.as_ref().is_some_and(|w| w.is_rtl_hint),
        file_size_bytes,
        page_dimensions: Vec::new(),
    })
}

/// Read a virtualized row window (`start_row..start_row+limit`) from Excel/ODS or CSV.
pub fn read_sheet_window(
    path: &Path,
    sheet_name: Option<&str>,
    start_row: usize,
    limit: usize,
) -> DocResult<SheetWindow> {
    let format = DocumentFormat::from_path(path).ok_or_else(|| DocError::UnsupportedFormat {
        extension: path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_owned(),
    })?;

    if format == DocumentFormat::Csv {
        return read_csv_window(path, start_row, limit);
    }

    if format.is_ooxml_archive() {
        SafeArchiveGuard::default().validate_path(path)?;
    }

    let target_name = match sheet_name {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => {
            let wb = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
                detail: format!("failed inspecting sheets: {err}"),
            })?;
            wb.sheet_names()
                .into_iter()
                .next()
                .ok_or_else(|| DocError::CorruptedDocument {
                    detail: "workbook contains no worksheets".to_owned(),
                })?
        }
    };

    read_workbook_window(path, &target_name, start_row, limit)
}

fn read_workbook_window(
    path: &Path,
    sheet_name: &str,
    start_row: usize,
    limit: usize,
) -> DocResult<SheetWindow> {
    let mut workbook = open_workbook_auto(path).map_err(|err| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    })?;

    let range = workbook
        .worksheet_range(sheet_name)
        .map_err(|err| DocError::EngineFailure {
            detail: format!("failed reading sheet '{sheet_name}': {err}"),
        })?;

    let total_rows = range.height();
    let total_cols = range.width();
    let mut rows = Vec::with_capacity(limit.min(total_rows.saturating_sub(start_row)));
    let mut rtl_detected = false;

    for row in range.rows().skip(start_row).take(limit) {
        let mut cells = Vec::with_capacity(row.len());
        for cell in row {
            let text = format_calamine_cell(cell);
            if !rtl_detected && contains_arabic_or_hebrew(&text) {
                rtl_detected = true;
            }
            cells.push(text);
        }
        rows.push(cells);
    }

    Ok(SheetWindow {
        sheet_name: sheet_name.to_owned(),
        total_rows,
        total_cols,
        start_row,
        rows,
        is_rtl_hint: rtl_detected,
    })
}

fn read_csv_window(path: &Path, start_row: usize, limit: usize) -> DocResult<SheetWindow> {
    let raw = fs::read(path)?;
    let decoded = decode_csv_bytes(&raw);
    let delimiter = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tsv"))
    {
        b'\t'
    } else {
        b','
    };

    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(Cursor::new(decoded.as_bytes()));

    let mut total_rows: usize = 0;
    let mut total_cols: usize = 0;
    let mut rows = Vec::new();
    let mut rtl_detected = false;

    for record_res in reader.records() {
        let record = record_res.map_err(|err| DocError::CorruptedDocument {
            detail: format!("malformed CSV record: {err}"),
        })?;
        total_cols = total_cols.max(record.len());
        if total_rows >= start_row && rows.len() < limit {
            let row_vec: Vec<String> = record
                .iter()
                .map(|cell| {
                    if !rtl_detected && contains_arabic_or_hebrew(cell) {
                        rtl_detected = true;
                    }
                    cell.to_owned()
                })
                .collect();
            rows.push(row_vec);
        }
        total_rows = total_rows.saturating_add(1);
    }

    Ok(SheetWindow {
        sheet_name: "CSV".to_owned(),
        total_rows,
        total_cols,
        start_row,
        rows,
        is_rtl_hint: rtl_detected,
    })
}

/// Decode UTF-8 (stripping BOM) or fall back to Windows-1256 (common for Arabic Excel CSV exports).
#[must_use]
pub fn decode_csv_bytes(raw: &[u8]) -> String {
    let stripped = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    if let Ok(utf8) = std::str::from_utf8(stripped) {
        return utf8.to_owned();
    }
    let (cow, _, _) = encoding_rs::WINDOWS_1256.decode(stripped);
    cow.into_owned()
}

fn format_calamine_cell(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        other => other.to_string(),
    }
}

#[must_use]
pub fn contains_arabic_or_hebrew(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{0590}'..='\u{06FF}').contains(&c) || ('\u{0750}'..='\u{077F}').contains(&c))
}

/// Export a rectangular slice of cells to a Markdown table (`M4` copy helper).
#[must_use]
pub fn rows_to_markdown(rows: &[Vec<String>]) -> String {
    let Some(header) = rows.first() else {
        return String::new();
    };
    let col_count = header.len().max(1);
    let mut out = String::new();

    let push_row = |buf: &mut String, cols: &[String]| {
        buf.push('|');
        for idx in 0..col_count {
            let val = cols.get(idx).map_or("", String::as_str).replace('|', "\\|");
            buf.push(' ');
            buf.push_str(&val);
            buf.push_str(" |");
        }
        buf.push('\n');
    };

    push_row(&mut out, header);
    out.push('|');
    for _ in 0..col_count {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows.iter().skip(1) {
        push_row(&mut out, row);
    }
    out
}

/// Surgical XLSX cell edit (`M5`) wrapped in `catch_unwind` and saved atomically.
pub fn edit_xlsx_cell_atomic(
    path: &Path,
    sheet_name: &str,
    cell_coord: &str,
    new_value: &str,
    create_backup: bool,
) -> DocResult<()> {
    SafeArchiveGuard::default().validate_path(path)?;

    let path_owned = path.to_path_buf();
    let sheet_owned = sheet_name.to_owned();
    let coord_owned = cell_coord.to_owned();
    let val_owned = new_value.to_owned();

    let guarded = catch_unwind(AssertUnwindSafe(move || -> DocResult<Vec<u8>> {
        let mut book =
            umya_spreadsheet::reader::xlsx::read(&path_owned).map_err(|err| {
                DocError::CorruptedDocument {
                    detail: format!("umya-spreadsheet failed reading workbook: {err}"),
                }
            })?;

        let sheet = book
            .sheet_by_name_mut(&sheet_owned)
            .map_err(|_| DocError::NotFound {
                id: sheet_owned.clone(),
            })?;

        sheet.cell_mut(coord_owned.as_str()).set_value(val_owned);

        let mut buf = Vec::new();
        umya_spreadsheet::writer::xlsx::write_writer(&book, &mut buf).map_err(|err| {
            DocError::EngineFailure {
                detail: format!("umya-spreadsheet failed serializing workbook: {err}"),
            }
        })?;
        Ok(buf)
    }));

    let serialized = match guarded {
        Ok(res) => res?,
        Err(_) => {
            return Err(DocError::CorruptedDocument {
                detail: "spreadsheet parser panicked cleanly inside catch_unwind boundary"
                    .to_owned(),
            });
        }
    };

    AtomicFileWriter::write_atomic(path, &serialized, create_backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_arabic_windows_1256_csv() -> Result<(), Box<dyn std::error::Error>> {
        // "مرحبا" in Windows-1256 bytes: 0xE3, 0xD1, 0xCD, 0xC8, 0xC7
        let dir = std::env::temp_dir().join(format!("pinpane_csv_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let csv_path = dir.join("arabic.csv");
        let mut raw = Vec::new();
        raw.extend_from_slice(&[0xE3, 0xD1, 0xCD, 0xC8, 0xC7]);
        raw.extend_from_slice(b",100\n");
        fs::write(&csv_path, raw)?;

        let window = read_sheet_window(&csv_path, None, 0, 10)?;
        assert!(window.is_rtl_hint);
        assert_eq!(window.rows[0][0], "مرحبا");
        assert_eq!(window.rows[0][1], "100");
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn converts_rows_to_markdown_table() {
        let rows = vec![
            vec!["الاسم".to_owned(), "القيمة".to_owned()],
            vec!["أ".to_owned(), "10".to_owned()],
        ];
        let md = rows_to_markdown(&rows);
        assert!(md.contains("| الاسم | القيمة |"));
        assert!(md.contains("| --- | --- |"));
        assert!(md.contains("| أ | 10 |"));
    }

    #[test]
    fn windows_fifty_thousand_rows_cleanly() -> Result<(), Box<dyn std::error::Error>> {
        use std::fmt::Write as _;

        let dir = std::env::temp_dir().join(format!("pinpane_50k_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let csv_path = dir.join("big.csv");

        let mut payload = String::with_capacity(1_200_000);
        for row in 0..50_000usize {
            let _ = writeln!(payload, "row_{row},val_{row}");
        }
        fs::write(&csv_path, payload)?;

        let window = read_sheet_window(&csv_path, None, 49_950, 50)?;
        assert_eq!(window.total_rows, 50_000);
        assert_eq!(window.rows.len(), 50);
        assert_eq!(window.rows[0][0], "row_49950");
        assert_eq!(window.rows[49][0], "row_49999");

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn edits_xlsx_cell_atomically_and_reads_back() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_xlsx_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let xlsx_path = dir.join("sample.xlsx");

        let mut book = umya_spreadsheet::new_file();
        book.sheet_by_name_mut("Sheet1")?
            .cell_mut("A1")
            .set_value("Initial");
        umya_spreadsheet::writer::xlsx::write(&book, &xlsx_path)?;

        edit_xlsx_cell_atomic(&xlsx_path, "Sheet1", "A1", "Updated", false)?;

        let meta = inspect_spreadsheet("doc-xlsx", &xlsx_path)?;
        assert_eq!(meta.sheet_names, vec!["Sheet1".to_owned()]);
        let window = read_sheet_window(&xlsx_path, Some("Sheet1"), 0, 10)?;
        assert_eq!(window.rows[0][0], "Updated");

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn cached_csv_reader_serves_slices_and_refreshes_on_disk_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_cache_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let csv_path = dir.join("fast.csv");
        fs::write(&csv_path, "h1,h2\na1,a2\nb1,b2\n")?;

        let cache = SheetReadCache::new();
        let meta = inspect_spreadsheet_cached(&cache, "doc-c", &csv_path)?;
        assert_eq!(meta.page_count, 3);

        let slice = read_sheet_window_cached(&cache, "doc-c", &csv_path, None, 1, 2)?;
        assert_eq!(slice.rows.len(), 2);
        assert_eq!(slice.rows[0][0], "a1");

        // External write mutates file size so fingerprint invalidates cache cleanly.
        fs::write(&csv_path, "h1,h2\nUPDATED_ROW,x2\nb1,b2\n")?;
        let refreshed = read_sheet_window_cached(&cache, "doc-c", &csv_path, None, 1, 1)?;
        assert_eq!(refreshed.rows[0][0], "UPDATED_ROW");

        cache.evict_doc("doc-c");
        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
