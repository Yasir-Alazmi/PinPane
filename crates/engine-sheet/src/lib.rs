mod cell_format;
mod cells;
mod limits;

use std::collections::VecDeque;
use std::fs;
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use calamine::{Data, DataRef, ExcelDateTime, Reader, Sheets, XlsxError};
use cell_format::CellFormat;
use cells::{MAX_PADDED_CELLS, MAX_WINDOW_BYTES, MAX_WORKBOOK_BYTES, SheetCells};
use doc_core::{
    ArchivePolicy, DocError, DocResult, DocumentFormat, DocumentMeta, FileFingerprint,
    SafeArchiveGuard, SheetWindow,
};

// Fixed by the XLSX file format.
const XLSX_MAX_ROWS: usize = 1_048_576;
const XLSX_MAX_COLS: usize = 16_384;

const MAX_CACHED_SHEETS: usize = 6;
const MAX_CACHED_SHEET_BYTES: usize = 48 * 1024 * 1024;

// One ODS cell takes over 100 bytes of XML, and equal cells pack past any ratio, so only size is limited.
const ODS_POLICY: ArchivePolicy = ArchivePolicy {
    max_total_uncompressed_bytes: 512 * 1024 * 1024,
    max_entry_uncompressed_bytes: 512 * 1024 * 1024,
    max_entries: 20_000,
    max_compression_ratio: f64::INFINITY,
    ratio_check_min_uncompressed_bytes: 1024 * 1024,
};

type Workbook = Sheets<BufReader<fs::File>>;

/// The only way a workbook is opened: nothing is read before its size is known to be safe.
fn open_workbook(format: DocumentFormat, path: &Path) -> DocResult<Workbook> {
    check_archive(format, path)?;
    let failed = |err: calamine::Error| DocError::CorruptedDocument {
        detail: format!("failed opening workbook: {err}"),
    };
    let is_xlsb =
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("xlsb"));
    match format {
        DocumentFormat::Ods => {
            limits::check_ods(path)?;
            calamine::open_workbook(path).map(Sheets::Ods).map_err(|err| failed(err.into()))
        }
        DocumentFormat::Xls => {
            limits::check_xls(path)?;
            calamine::open_workbook(path).map(Sheets::Xls).map_err(|err| failed(err.into()))
        }
        _ if is_xlsb => {
            calamine::open_workbook(path).map(Sheets::Xlsb).map_err(|err| failed(err.into()))
        }
        _ => calamine::open_workbook(path).map(Sheets::Xlsx).map_err(|err| failed(err.into())),
    }
}

fn check_archive(format: DocumentFormat, path: &Path) -> DocResult<()> {
    let guard = match format {
        DocumentFormat::Ods => SafeArchiveGuard::new(ODS_POLICY),
        _ if format.is_ooxml_archive() => SafeArchiveGuard::default(),
        _ => return Ok(()),
    };
    guard.validate_path(path).map(|_| ())
}

/// A number or date whose format code changes how it looks.
#[derive(Debug, Clone, Copy)]
struct FormattedCell {
    /// Counted from the first used cell, like the rows that are kept.
    row: u32,
    col: u16,
    format: u16,
    value: f64,
}

/// What is needed to show cells as their format codes ask. Only XLSX files give the codes.
#[derive(Debug, Default)]
struct SheetFormats {
    formats: Vec<CellFormat>,
    /// In the order of the rows. One flat list, because a big sheet can have a million of them.
    cells: Vec<FormattedCell>,
    is_1904: bool,
}

#[derive(Debug, Clone)]
struct ParsedSheetEntry {
    doc_id: String,
    sheet_name: String,
    path: PathBuf,
    fingerprint: FileFingerprint,
    cells: Arc<SheetCells>,
    formats: Arc<SheetFormats>,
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
            page_count: entry.cells.height.max(1),
            sheet_names: vec!["CSV".to_owned()],
            is_rtl_hint: entry.cells.is_rtl,
            file_size_bytes,
            page_dimensions: Vec::new(),
        });
    }

    let fingerprint = FileFingerprint::capture(path)?;
    let mut workbook = open_workbook(format, path)?;
    let sheet_names = workbook.sheet_names();
    let mut is_rtl_hint = false;
    if let Some(first) = sheet_names.first()
        && let Ok(entry) =
            load_workbook_sheet(cache, doc_id, path, fingerprint, &mut workbook, first)
    {
        is_rtl_hint = entry.cells.is_rtl;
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
        return slice_entry_window(&entry, start_row, limit);
    }

    // Checking inflates the whole archive: too slow for every scroll, and cached rows no longer read it.
    if let Some(name) = sheet_name
        && let Some(cached) = cache.get_valid(doc_id, name, path)
    {
        return slice_entry_window(&cached, start_row, limit);
    }

    let fingerprint = FileFingerprint::capture(path)?;
    let mut workbook = open_workbook(format, path)?;
    let target_name = sheet_or_first(&workbook, sheet_name)?;
    let entry =
        load_workbook_sheet(cache, doc_id, path, fingerprint, &mut workbook, &target_name)?;
    slice_entry_window(&entry, start_row, limit)
}

fn sheet_or_first(workbook: &Workbook, sheet_name: Option<&str>) -> DocResult<String> {
    match sheet_name {
        Some(name) if !name.is_empty() => Ok(name.to_owned()),
        _ => workbook.sheet_names().into_iter().next().ok_or_else(|| DocError::CorruptedDocument {
            detail: "workbook contains no worksheets".to_owned(),
        }),
    }
}

fn slice_entry_window(
    entry: &ParsedSheetEntry,
    start_row: usize,
    limit: usize,
) -> DocResult<SheetWindow> {
    let total_rows = entry.cells.height;
    let clamped_start = start_row.min(total_rows);
    let end = clamped_start.saturating_add(limit).min(total_rows);
    let rows = entry.cells.rows(clamped_start..end, &mut { MAX_WINDOW_BYTES })?;
    let mut formatted = Vec::new();
    let cells = &entry.formats.cells;
    let first = cells.partition_point(|cell| (cell.row as usize) < clamped_start);
    for cell in cells.iter().skip(first).take_while(|cell| (cell.row as usize) < end) {
        let (offset, col) = (cell.row as usize - clamped_start, usize::from(cell.col));
        if let Some(format) = entry.formats.formats.get(usize::from(cell.format))
            && let Some(text) = format.show(cell.value, entry.formats.is_1904)
            && rows.get(offset).and_then(|row| row.get(col)).is_some_and(|plain| *plain != text)
        {
            formatted.push((offset, col, text));
        }
    }
    Ok(SheetWindow {
        sheet_name: entry.sheet_name.clone(),
        total_rows,
        total_cols: entry.cells.width,
        start_row: clamped_start,
        rows,
        formatted,
        is_rtl_hint: entry.cells.is_rtl,
    })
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

    let mut cells = SheetCells::default();
    for record_res in reader.records() {
        let record = record_res.map_err(|err| DocError::CorruptedDocument {
            detail: format!("malformed CSV record: {err}"),
        })?;
        for (col, text) in (0u32..).zip(&record) {
            cells.push(u32::try_from(cells.height).map_err(|_| limits::too_large())?, col, text);
        }
        cells.width = cells.width.max(record.len());
        cells.height += 1;
    }

    let entry = ParsedSheetEntry {
        doc_id: doc_id.to_owned(),
        sheet_name: "CSV".to_owned(),
        path: path.to_path_buf(),
        fingerprint,
        estimated_bytes: cells.bytes(),
        cells: Arc::new(cells),
        formats: Arc::default(),
    };
    cache.insert(entry.clone());
    Ok(entry)
}

fn load_workbook_sheet(
    cache: &SheetReadCache,
    doc_id: &str,
    path: &Path,
    fingerprint: FileFingerprint,
    workbook: &mut Workbook,
    sheet_name: &str,
) -> DocResult<ParsedSheetEntry> {
    let (cells, formats) = read_sheet(workbook, sheet_name)?;
    let formats_bytes = formats.cells.len().saturating_mul(size_of::<FormattedCell>());
    let entry = ParsedSheetEntry {
        doc_id: doc_id.to_owned(),
        sheet_name: sheet_name.to_owned(),
        path: path.to_path_buf(),
        fingerprint,
        estimated_bytes: cells.bytes().saturating_add(formats_bytes),
        cells: Arc::new(cells),
        formats: Arc::new(formats),
    };
    cache.insert(entry.clone());
    Ok(entry)
}

/// The used cells of a sheet, and for XLSX the format codes, in one pass.
fn read_sheet(workbook: &mut Workbook, sheet_name: &str) -> DocResult<(SheetCells, SheetFormats)> {
    let failed = |err: calamine::Error| DocError::EngineFailure {
        detail: format!("failed reading sheet '{sheet_name}': {err}"),
    };
    let mut cells = SheetCells::default();
    let mut formats = SheetFormats::default();
    match workbook {
        Sheets::Xlsx(xlsx) => {
            formats.is_1904 = xlsx.has_1904_epoch();
            let mut reader = match xlsx.worksheet_cells_reader(sheet_name) {
                Ok(reader) => reader,
                // A sheet that is only a chart has no cells.
                Err(XlsxError::NotAWorksheet(_)) => return Ok((cells, formats)),
                Err(err) => return Err(failed(err.into())),
            };
            let format_of_style: Vec<Option<u16>> = reader
                .styles()
                .iter()
                .map(|style| {
                    let format = CellFormat::parse(&style.number_format.as_ref()?.format_code)?;
                    let index = u16::try_from(formats.formats.len()).ok()?;
                    formats.formats.push(format);
                    Some(index)
                })
                .collect();
            while let Some((cell, style)) =
                reader.next_cell_with_style_id().map_err(|err| failed(err.into()))?
            {
                let value = match cell.get_value() {
                    DataRef::Int(n) => Some(*n as f64),
                    DataRef::Float(n) => Some(*n),
                    DataRef::DateTime(date) => Some(date.as_f64()),
                    _ => None,
                };
                let (row, col) = cell.get_position();
                if let Some(value) = value
                    && let Some(&Some(format)) = format_of_style.get(style)
                    && let Ok(col) = u16::try_from(col)
                {
                    formats.cells.push(FormattedCell { row, col, format, value });
                }
                push_cell(&mut cells, (row, col), cell.get_value());
            }
        }
        Sheets::Xlsb(xlsb) => {
            let mut reader =
                xlsb.worksheet_cells_reader(sheet_name).map_err(|err| failed(err.into()))?;
            while let Some(cell) = reader.next_cell().map_err(|err| failed(err.into()))? {
                let (row, col) = cell.get_position();
                if col as usize >= XLSX_MAX_COLS {
                    return Err(DocError::CorruptedDocument {
                        detail: format!("column {col} is outside the sheet"),
                    });
                }
                push_cell(&mut cells, (row, col), cell.get_value());
            }
        }
        // These two are built in full on opening, so `open_workbook` has checked their size.
        Sheets::Xls(_) | Sheets::Ods(_) => {
            let range = workbook.worksheet_range(sheet_name).map_err(failed)?;
            let (count, text) = range.used_cells().fold((0, 0), |(count, text), (.., value)| {
                let bytes = match value {
                    Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => s.len(),
                    _ => cells::NUMBER_BYTES,
                };
                (count + 1, text + bytes)
            });
            cells = SheetCells::with_capacity(count, text);
            for (row, col, value) in range.used_cells() {
                let (Ok(row), Ok(col)) = (u32::try_from(row), u32::try_from(col)) else {
                    return Err(limits::too_large());
                };
                cells.push(row, col, &format_calamine_cell(value));
            }
        }
    }

    // The sheet starts at its first used cell, so positions are counted from there.
    let (first_row, first_col) = cells.start_at_first_used();
    for cell in &mut formats.cells {
        cell.row -= first_row;
        cell.col -= u16::try_from(first_col).unwrap_or_default();
    }
    formats.cells.sort_by_key(|cell| cell.row);
    formats.cells.shrink_to_fit();
    Ok((cells, formats))
}

fn push_cell(cells: &mut SheetCells, (row, col): (u32, u32), value: &DataRef<'_>) {
    match value {
        DataRef::Empty => {}
        DataRef::SharedString(text) => cells.push_shared(row, col, text),
        other => cells.push(row, col, &format_calamine_cell(&other.clone().into())),
    }
}

/// Every sheet with all its rows. One limit covers them all, because all are kept together.
pub fn read_all_sheets(
    path: &Path,
    mut on_progress: impl FnMut(usize, usize) -> DocResult<()>,
) -> DocResult<Vec<(String, Vec<Vec<String>>)>> {
    let format = DocumentFormat::from_path(path).ok_or_else(|| DocError::UnsupportedFormat {
        extension: path.extension().and_then(|e| e.to_str()).unwrap_or("").to_owned(),
    })?;
    if format == DocumentFormat::Csv {
        on_progress(0, 1)?;
        let rows = read_csv_window(path, 0, usize::MAX)?.rows;
        on_progress(1, 1)?;
        return Ok(vec![("CSV".to_owned(), rows)]);
    }
    let mut workbook = open_workbook(format, path)?;
    let names = workbook.sheet_names();
    let total = names.len();
    let mut left = MAX_WORKBOOK_BYTES;
    let mut sheets = Vec::with_capacity(total);
    for (done, name) in names.into_iter().enumerate() {
        on_progress(done, total)?;
        let (cells, _) = read_sheet(&mut workbook, &name)?;
        sheets.push((name, cells.rows(0..cells.height, &mut left)?));
    }
    on_progress(total, total)?;
    Ok(sheets)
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

    let mut workbook = open_workbook(format, path)?;
    let sheet_name = sheet_or_first(&workbook, sheet_name)?;
    let (cells, _) = read_sheet(&mut workbook, &sheet_name)?;
    let end = start_row.saturating_add(limit).min(cells.height);
    Ok(SheetWindow {
        sheet_name,
        total_rows: cells.height,
        total_cols: cells.width,
        start_row,
        rows: cells.rows(start_row.min(end)..end, &mut { MAX_WINDOW_BYTES })?,
        formatted: Vec::new(),
        is_rtl_hint: cells.is_rtl,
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
        formatted: Vec::new(),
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
        Data::DateTime(value) => format_excel_datetime(value),
        other => other.to_string(),
    }
}

fn format_excel_datetime(value: &ExcelDateTime) -> String {
    let serial = value.as_f64();
    if value.is_duration() {
        let secs = (serial * 86_400.0).round() as i64;
        let (sign, secs) = (if secs < 0 { "-" } else { "" }, secs.abs());
        return format!("{sign}{:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
    }
    let (y, mo, d, h, mi, s, _) = value.to_ymd_hms_milli();
    if serial < 1.0 {
        format!("{h:02}:{mi:02}:{s:02}")
    } else if (h, mi, s) == (0, 0, 0) {
        format!("{y:04}-{mo:02}-{d:02}")
    } else {
        format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02}")
    }
}

#[must_use]
pub fn contains_arabic_or_hebrew(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{0590}'..='\u{06FF}').contains(&c) || ('\u{0750}'..='\u{077F}').contains(&c))
}

/// Serialize rows as CSV (or TSV) with a UTF-8 mark, without which Excel garbles Arabic.
pub fn rows_to_csv(rows: &[Vec<String>], delimiter: u8) -> DocResult<Vec<u8>> {
    let fail = |detail: String| DocError::EngineFailure {
        detail: format!("failed writing CSV: {detail}"),
    };
    let mut writer = csv::WriterBuilder::new()
        .flexible(true)
        .delimiter(delimiter)
        .terminator(csv::Terminator::CRLF)
        .from_writer(vec![0xEF, 0xBB, 0xBF]);
    for row in rows {
        writer.write_record(row).map_err(|err| fail(err.to_string()))?;
    }
    writer.into_inner().map_err(|err| fail(err.to_string()))
}

/// Serialize named sheets as an XLSX workbook. Values only: there is no formatting to keep.
pub fn sheets_to_xlsx(sheets: &[(String, Vec<Vec<String>>)]) -> DocResult<Vec<u8>> {
    let fail = |detail: String| DocError::EngineFailure {
        detail: format!("failed writing XLSX: {detail}"),
    };
    let mut book = umya_spreadsheet::new_file_empty_worksheet();
    for (index, (name, rows)) in sheets.iter().enumerate() {
        let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
        if rows.len() > XLSX_MAX_ROWS || widest > XLSX_MAX_COLS {
            return Err(fail(format!("{} x {widest} cells exceed the Excel limit", rows.len())));
        }
        let taken = |name: &str| {
            book.sheet_collection_no_check()
                .iter()
                .any(|sheet| sheet.name().to_lowercase() == name.to_lowercase())
        };
        let mut title = excel_sheet_name(name, "");
        if taken(&title) {
            title = excel_sheet_name(name, &format!(" ({})", index + 1));
        }
        let sheet = book.new_sheet(title).map_err(|err| fail(err.to_string()))?;
        for (row, cells) in (1u32..).zip(rows) {
            for (col, text) in (1u32..).zip(cells).filter(|(_, text)| !text.is_empty()) {
                let cell = sheet.cell_mut((col, row));
                match exact_number(text) {
                    Some(number) => cell.set_value_number(number),
                    None => cell.set_value_string(text.as_str()),
                };
            }
        }
    }
    let mut out = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut out)
        .map_err(|err| fail(err.to_string()))?;
    Ok(out)
}

/// Excel refuses to open a workbook with a sheet name that is long, empty or has these signs.
fn excel_sheet_name(name: &str, suffix: &str) -> String {
    let clean = name.replace(|c: char| c.is_control() || r"[]:*?/\".contains(c), "_");
    let clean = clean.trim().trim_matches('\'');
    let clean = if clean.is_empty() { "Sheet" } else { clean };
    // Excel counts UTF-16 units.
    let mut left = 31 - suffix.len();
    let kept = clean.chars().take_while(|c| {
        let fits = c.len_utf16() <= left;
        left = left.saturating_sub(c.len_utf16());
        fits
    });
    kept.collect::<String>() + suffix
}

/// A number only when nothing is lost: `00123` and card numbers must stay text.
#[must_use]
pub fn exact_number(text: &str) -> Option<f64> {
    let digits = text.bytes().filter(u8::is_ascii_digit).count();
    text.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && digits <= 15 && n.to_string() == text)
}

/// Export a rectangular slice of cells to a Markdown table (`M4` copy helper).
#[must_use]
pub fn rows_to_markdown(rows: &[Vec<String>]) -> String {
    let Some(header) = rows.first() else {
        return String::new();
    };
    let col_count = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    // Markdown allows short rows under the header, and a huge mostly empty sheet needs them.
    let padded = rows.len().saturating_mul(col_count) <= MAX_PADDED_CELLS;
    let mut out = String::new();

    let push_row = |buf: &mut String, cols: &[String], width: usize| {
        buf.push('|');
        for idx in 0..width {
            let val = cols.get(idx).map_or("", String::as_str);
            let val = val.replace('|', "\\|").replace("\r\n", "<br>").replace('\n', "<br>");
            buf.push(' ');
            buf.push_str(&val);
            buf.push_str(" |");
        }
        buf.push('\n');
    };

    push_row(&mut out, header, col_count);
    out.push('|');
    for _ in 0..col_count {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows.iter().skip(1) {
        push_row(&mut out, row, if padded { col_count } else { row.len().max(1) });
    }
    out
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
    fn markdown_table_keeps_long_rows_and_multiline_cells() {
        let rows = vec![
            vec!["a".to_owned()],
            vec!["1".to_owned(), "two\r\nlines".to_owned()],
        ];
        assert_eq!(
            rows_to_markdown(&rows),
            "| a |  |\n| --- | --- |\n| 1 | two<br>lines |\n"
        );
    }

    #[test]
    fn excel_dates_read_as_dates_not_serial_numbers() {
        use calamine::{ExcelDateTime, ExcelDateTimeType};
        let cell = |value, kind| {
            format_calamine_cell(&Data::DateTime(ExcelDateTime::new(value, kind, false)))
        };
        assert_eq!(cell(45_000.0, ExcelDateTimeType::DateTime), "2023-03-15");
        assert_eq!(cell(45_000.5, ExcelDateTimeType::DateTime), "2023-03-15 12:00:00");
        assert_eq!(cell(0.25, ExcelDateTimeType::DateTime), "06:00:00");
        assert_eq!(cell(1.5, ExcelDateTimeType::TimeDelta), "36:00:00");
    }

    #[test]
    fn a_window_carries_the_text_excel_would_show() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_formats_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("book.xlsx");
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.sheet_mut(0)?;
        // A styled empty cell before the data must not shift anything.
        sheet.style_mut("A1").numbering_format_mut().set_format_code("0.00%");
        for (cell, value, code) in [
            ("C5", 0.123_45, "0%"),
            ("D5", 46_358.0, "dd/mm/yyyy"),
            ("E6", 1_234.5, "#,##0.00"),
            ("D7", 7.0, "0"),
        ] {
            sheet.cell_mut(cell).set_value_number(value);
            sheet.style_mut(cell).numbering_format_mut().set_format_code(code);
        }
        sheet.cell_mut("C6").set_value_string("00123");
        sheet.style_mut("C6").numbering_format_mut().set_format_code("0.00");
        umya_spreadsheet::writer::xlsx::write(&book, &path)?;

        let cache = SheetReadCache::new();
        let window = read_sheet_window_cached(&cache, "doc-f", &path, Some("Sheet1"), 0, 10)?;
        assert_eq!(window.rows[0], ["0.12345", "2026-12-02", ""]);
        assert_eq!(window.rows[1], ["00123", "", "1234.5"]);
        let shown = |row, col, text: &str| (row, col, text.to_owned());
        assert_eq!(
            window.formatted,
            [shown(0, 0, "12%"), shown(0, 1, "02/12/2026"), shown(1, 2, "1,234.50")]
        );
        // Rows are counted from the start of the window, also when it comes from the cache.
        let window = read_sheet_window_cached(&cache, "doc-f", &path, Some("Sheet1"), 1, 10)?;
        assert_eq!(window.formatted, [shown(0, 2, "1,234.50")]);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn cells_far_apart_open_without_filling_the_space_between()
    -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane_far_{}.xlsx", std::process::id()));
        let mut book = umya_spreadsheet::new_file();
        let sheet = book.sheet_mut(0)?;
        for cell in ["A1", "C2", "CV60000"] {
            sheet.cell_mut(cell).set_value_string(format!("in {cell}"));
        }
        umya_spreadsheet::writer::xlsx::write(&book, &path)?;

        let window = read_sheet_window(&path, None, 0, 2)?;
        assert_eq!((window.total_rows, window.total_cols), (60_000, 100));
        assert_eq!(window.rows[0].len(), 100);
        assert_eq!(window.rows[1][..4], ["", "", "in C2", ""]);

        // All rows at once: the empty cells after the last used one are left out.
        let sheets = read_all_sheets(&path, |_, _| Ok(()))?;
        fs::remove_file(&path)?;
        let rows = &sheets[0].1;
        assert_eq!(rows.iter().map(Vec::len).sum::<usize>(), 1 + 3 + 100);
        assert_eq!(rows[59_999][99], "in CV60000");
        assert_eq!(rows_to_markdown(rows).lines().nth(3), Some("|  |"));
        Ok(())
    }

    #[test]
    fn xlsx_export_keeps_codes_as_text_and_numbers_as_numbers()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_toxlsx_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("out.xlsx");
        let row: Vec<String> = ["مرحبا", "00123", "12345678901234567890", "42", "3.5", "=1+1", "TRUE"]
            .map(str::to_owned)
            .to_vec();
        fs::write(&path, sheets_to_xlsx(&[("Sheet1".to_owned(), vec![row.clone()])])?)?;

        let mut book = open_workbook(DocumentFormat::Xlsx, &path)?;
        let range = book.worksheet_range("Sheet1")?;
        let cells: Vec<Data> = range.rows().next().map(<[Data]>::to_vec).unwrap_or_default();
        assert_eq!(cells[3], Data::Float(42.0));
        assert_eq!(cells[4], Data::Float(3.5));
        for i in [0, 1, 2, 5, 6] {
            assert_eq!(cells[i], Data::String(row[i].clone()));
        }
        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn xlsx_sheet_names_are_always_ones_excel_accepts() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane_names_{}.xlsx", std::process::id()));
        let long = "ورقة".repeat(12);
        let sheet = |name: &str| (name.to_owned(), vec![vec![name.to_owned()]]);
        let names = ["a/b", "A?B", "", long.as_str(), long.as_str()].map(sheet);
        fs::write(&path, sheets_to_xlsx(&names)?)?;
        let got = open_workbook(DocumentFormat::Xlsx, &path)?.sheet_names();
        fs::remove_file(&path)?;
        assert_eq!(got[..3], ["a_b", "A_B (2)", "Sheet"]);
        assert_eq!((got.len(), got[3].chars().count(), got[4].chars().count()), (5, 31, 31));
        Ok(())
    }

    #[test]
    fn csv_export_opens_as_utf8_in_excel() -> Result<(), Box<dyn std::error::Error>> {
        let bytes = rows_to_csv(&[
            vec!["اسم".to_owned(), "a,b".to_owned()],
            vec!["x".to_owned()],
        ], b',')?;
        assert_eq!(bytes, "\u{feff}اسم,\"a,b\"\r\nx\r\n".as_bytes());
        Ok(())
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

    #[test]
    fn scrolling_does_not_check_the_archive_again() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_scroll_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("book.xlsx");
        fs::write(&path, sheets_to_xlsx(&[("One".to_owned(), vec![vec!["kept".to_owned()]])])?)?;

        let cache = SheetReadCache::new();
        inspect_spreadsheet_cached(&cache, "doc-s", &path)?;

        // Same size and time, so the cache is still good, but no longer an archive.
        let (len, modified) = (fs::metadata(&path)?.len(), fs::metadata(&path)?.modified()?);
        fs::write(&path, vec![0; usize::try_from(len)?])?;
        fs::File::options().write(true).open(&path)?.set_modified(modified)?;
        let window = read_sheet_window_cached(&cache, "doc-s", &path, Some("One"), 0, 10)?;
        assert_eq!(window.rows[0][0], "kept");

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// The way the app opens a file and then reads its rows.
    fn open_and_read(path: &Path) -> DocResult<(DocumentMeta, SheetWindow)> {
        let cache = SheetReadCache::new();
        let meta = inspect_spreadsheet_cached(&cache, "doc", path)?;
        let window = read_sheet_window_cached(&cache, "doc", path, Some(&meta.sheet_names[0]), 0, 10)?;
        Ok((meta, window))
    }

    #[test]
    fn xls_and_xlsb_files_open_and_show_their_cells() -> DocResult<()> {
        for name in ["small.xls", "small.xlsb"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name);
            let (meta, window) = open_and_read(&path)?;
            assert_eq!(meta.sheet_names, ["One", "Two"], "{name}");
            assert!(meta.is_rtl_hint, "{name}");
            let rows = [["مرحبا", "12.5", "true"], ["00123", "", ""], ["", "", "last"]];
            assert_eq!(window.rows, rows, "{name}");
        }
        Ok(())
    }

    #[test]
    fn an_ods_file_opens_and_shows_its_cells() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane_open_{}.ods", std::process::id()));
        write_ods(&path, 0, None)?;
        let read = open_and_read(&path);
        fs::remove_file(&path)?;
        let (meta, window) = read?;
        assert_eq!(meta.sheet_names, ["One"]);
        assert_eq!(window.rows, [["kept"]]);
        Ok(())
    }

    fn write_ods(
        path: &Path,
        padding: usize,
        extra: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Write;
        let options = zip::write::SimpleFileOptions::default();
        let mut zip = zip::ZipWriter::new(fs::File::create(path)?);
        zip.start_file("mimetype", options)?;
        zip.write_all(b"application/vnd.oasis.opendocument.spreadsheet")?;
        zip.start_file("META-INF/manifest.xml", options)?;
        zip.write_all(b"<manifest:manifest/>")?;
        zip.start_file("content.xml", options)?;
        zip.write_all(br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><!--"#)?;
        zip.write_all(&vec![b'x'; padding])?;
        zip.write_all(br#"--><office:body><office:spreadsheet><table:table table:name="One"><table:table-row><table:table-cell office:value-type="string"><text:p>kept</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#)?;
        if let Some(name) = extra {
            zip.start_file(name, options)?;
        }
        zip.finish()?;
        Ok(())
    }

    #[test]
    fn ods_is_checked_but_a_big_one_still_opens() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_ods_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("book.ods");

        // 600,000 cells already pass the 64 MiB allowed for one part of an XLSX.
        write_ods(&path, 65 * 1024 * 1024, None)?;
        assert_eq!(read_sheet_window(&path, Some("One"), 0, 10)?.rows[0][0], "kept");

        write_ods(&path, 0, Some("../outside"))?;
        let cache = SheetReadCache::new();
        assert!(read_all_sheets(&path, |_, _| Ok(())).is_err());
        assert!(inspect_spreadsheet_cached(&cache, "doc-o", &path).is_err());
        assert!(read_sheet_window(&path, Some("One"), 0, 10).is_err());
        assert!(read_sheet_window_cached(&cache, "doc-o", &path, Some("One"), 0, 10).is_err());

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
