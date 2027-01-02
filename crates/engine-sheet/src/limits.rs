//! Memory limits for sheets. A small file can describe cells that need more memory than the
//! machine has, and a failed allocation ends the whole program, so the size is known first.

use std::fs;
use std::io::{BufReader, Read};
use std::path::Path;

use doc_core::{DocError, DocResult};
use quick_xml::events::{BytesStart, Event};

/// The mark the interface looks for, to explain the error in the user's language.
pub const TOO_LARGE_MARK: &str = "SHEET_TOO_LARGE:";

/// What the ODS and XLS readers may use. They build every sheet as a full rectangle on opening.
/// The largest rectangle an XLS sheet can have must still fit.
const MAX_OPEN_BYTES: u64 = 1280 * 1024 * 1024;

/// Sizes of the library's values, what a text adds on the heap, and one of our own cells with the
/// room that is reserved for a number.
const VALUE: u64 = size_of::<calamine::Data>() as u64;
const TEXT: u64 = size_of::<String>() as u64;
const HEAP: u64 = 16;
const OWN_CELL: u64 = (crate::cells::CELL_BYTES + crate::cells::NUMBER_BYTES) as u64;

const ODS_MAX_ROWS: u64 = 1_048_576;
const ODS_MAX_COLS: u64 = 16_384;

pub fn too_large() -> DocError {
    DocError::EngineFailure {
        detail: format!("{TOO_LARGE_MARK} the sheet needs more memory than is safe to use"),
    }
}

fn unreadable(detail: impl std::fmt::Display) -> DocError {
    DocError::CorruptedDocument { detail: format!("failed opening workbook: {detail}") }
}

/// Memory for the whole workbook: what each sheet keeps, and the most that is used on the way.
#[derive(Default)]
struct Estimate {
    kept: u64,
    passing: u64,
}

impl Estimate {
    fn add_sheet(&mut self, kept: u64, passing: u64, max: u64) -> DocResult<()> {
        self.kept = self.kept.saturating_add(kept);
        self.passing = self.passing.max(passing);
        if self.kept.saturating_add(self.passing) > max { Err(too_large()) } else { Ok(()) }
    }
}

/// The smallest rectangle around the cells seen so far.
#[derive(Default, Clone, Copy)]
struct Area(Option<(u64, u64, u64, u64)>);

impl Area {
    fn add(&mut self, row: u64, first_col: u64, last_col: u64) {
        let (top, bottom, left, right) = self.0.unwrap_or((row, row, first_col, last_col));
        self.0 =
            Some((top.min(row), bottom.max(row), left.min(first_col), right.max(last_col)));
    }

    fn cells(self) -> u64 {
        self.0.map_or(0, |(top, bottom, left, right)| (bottom - top + 1) * (right - left + 1))
    }
}

pub fn check_ods(path: &Path) -> DocResult<()> {
    let mut zip = zip::ZipArchive::new(BufReader::new(fs::File::open(path)?)).map_err(unreadable)?;
    let content = zip.by_name("content.xml").map_err(unreadable)?;
    check_ods_content(BufReader::new(content), MAX_OPEN_BYTES)
}

fn own_cells(count: u64, text: u64) -> u64 {
    count.saturating_mul(OWN_CELL).saturating_add(text)
}

/// One of the two lists the library builds for a sheet: its values, or its formulas.
#[derive(Default)]
struct OdsList {
    area: Area,
    /// First and last used row, as rows are written in the file, before they are repeated.
    written: Option<(u64, u64)>,
}

impl OdsList {
    fn add(&mut self, written: u64, row: u64, repeats: u64, (first, last): (u64, u64)) {
        self.area.add(row, first, last);
        self.area.add(row + repeats - 1, first, last);
        self.written = Some((self.written.map_or(written, |(first, _)| first), written));
    }

    /// The cells it has room for, and how many of them the last list had that it grew from. The
    /// library makes room for the written rows only, and the list doubles until all rows fit.
    fn room(&self) -> (u64, u64) {
        let (Some((top, bottom, left, right)), Some((first, last))) = (self.area.0, self.written)
        else {
            return (0, 0);
        };
        let width = right - left + 1;
        let (mut room, mut before) = ((last - first + 1) * width, 0);
        while room < (bottom - top + 1) * width {
            (before, room) = (room, room * 2);
        }
        (room, before)
    }
}

#[derive(Default)]
struct OdsTable {
    values: OdsList,
    formulas: OdsList,
    written: u64,
    rows: u64,
    /// Cells and text before rows are repeated, then text after.
    cells: u64,
    text: u64,
    repeated_text: u64,
    used_cells: u64,
}

#[derive(Default)]
struct OdsRow {
    repeats: u64,
    /// Columns so far. Empty cells at the end of a row cost nothing, so they wait.
    width: u64,
    waiting: u64,
    values: Option<(u64, u64)>,
    formulas: Option<(u64, u64)>,
    used_cells: u64,
    text: u64,
}

#[derive(Default)]
struct OdsCell {
    repeats: u64,
    has_value: bool,
    has_formula: bool,
    /// Only then does the library keep what is inside the cell.
    is_text: bool,
    text: u64,
}

fn check_ods_content(content: impl std::io::BufRead, max: u64) -> DocResult<()> {
    let mut xml = quick_xml::Reader::from_reader(content);
    let config = xml.config_mut();
    config.check_end_names = false;
    config.expand_empty_elements = true;

    let mut estimate = Estimate::default();
    let (mut table, mut row, mut cell) = (None::<OdsTable>, None::<OdsRow>, None::<OdsCell>);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match xml.read_event_into(&mut buf).map_err(unreadable)? {
            Event::Eof => return Ok(()),
            Event::Start(e) => match e.name().as_ref() {
                "table:table" if table.is_none() => table = Some(OdsTable::default()),
                "table:table-row" => {
                    let repeats = repeats(&e, "table:number-rows-repeated")?;
                    if row.replace(OdsRow { repeats, ..OdsRow::default() }).is_some() {
                        return Err(unreadable("a row inside a row"));
                    }
                }
                "table:table-cell" | "table:covered-table-cell" => {
                    if cell.replace(ods_cell(&e)?).is_some() {
                        return Err(unreadable("a cell inside a cell"));
                    }
                }
                "text:s" => add_text(&mut cell, repeats(&e, "text:c")?),
                "text:p" | "text:tab" | "text:line-break" => add_text(&mut cell, 1),
                _ => {}
            },
            Event::Text(text) => add_text(&mut cell, text.len() as u64),
            Event::CData(text) => add_text(&mut cell, text.len() as u64),
            Event::GeneralRef(name) => add_text(&mut cell, name.len() as u64 + 2),
            Event::End(e) => match e.name().as_ref() {
                "table:table-cell" | "table:covered-table-cell" => {
                    if let (Some(cell), Some(row)) = (cell.take(), &mut row) {
                        row.add(&cell);
                    }
                }
                "table:table-row" => {
                    if let (Some(row), Some(table)) = (row.take(), &mut table) {
                        table.add(&row);
                    }
                }
                "table:table" => {
                    if let Some(table) = table.take() {
                        estimate.add_sheet(table.kept(), table.passing(), max)?;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        // A file can also end in the middle, after the library has already used the memory.
        let open = [
            cell.as_ref().map_or(0, |cell| cell.text),
            row.as_ref().map_or(0, |row| row.text),
            table.as_ref().map_or(0, OdsTable::passing),
        ];
        if open.iter().any(|bytes| *bytes > max) {
            return Err(too_large());
        }
    }
}

fn add_text(cell: &mut Option<OdsCell>, bytes: u64) {
    if let Some(cell) = cell
        && cell.is_text
    {
        cell.text = cell.text.saturating_add(bytes);
    }
}

fn repeats(e: &BytesStart<'_>, name: &str) -> DocResult<u64> {
    let mut count = None;
    for attr in e.attributes().with_checks(false) {
        let attr = attr.map_err(unreadable)?;
        if attr.key.as_ref() == name {
            let value: u64 = attr.value.parse().map_err(unreadable)?;
            count = count.max(Some(value));
        }
    }
    Ok(count.unwrap_or(1))
}

fn ods_cell(e: &BytesStart<'_>) -> DocResult<OdsCell> {
    let mut cell =
        OdsCell { repeats: repeats(e, "table:number-columns-repeated")?, ..OdsCell::default() };
    for attr in e.attributes().with_checks(false) {
        let attr = attr.map_err(unreadable)?;
        match (attr.key.as_ref(), attr.value.as_ref()) {
            ("office:value-type", "string") | ("calcext:value-type", "error") => {
                (cell.has_value, cell.is_text) = (true, true);
                cell.text += HEAP;
            }
            ("office:value" | "office:boolean-value", _) => cell.has_value = true,
            ("office:string-value" | "office:date-value" | "office:time-value", text) => {
                cell.has_value = true;
                cell.text += text.len() as u64 + HEAP;
            }
            ("table:formula", text) => {
                cell.has_formula |= !text.is_empty();
                cell.text += text.len() as u64 + HEAP;
            }
            _ => {}
        }
    }
    Ok(cell)
}

impl OdsRow {
    fn add(&mut self, cell: &OdsCell) {
        self.width = self.width.saturating_add(self.waiting).min(ODS_MAX_COLS);
        self.waiting = 0;
        let repeats = cell.repeats.min(ODS_MAX_COLS - self.width);
        if !cell.has_value && !cell.has_formula {
            self.waiting = repeats;
        } else if repeats > 0 {
            let (start, end) = (self.width, self.width + repeats - 1);
            self.width += repeats;
            for (used, is_used) in
                [(&mut self.values, cell.has_value), (&mut self.formulas, cell.has_formula)]
            {
                if is_used {
                    *used = Some((used.map_or(start, |(first, _)| first), end));
                }
            }
            self.used_cells += repeats;
            self.text = self.text.saturating_add(cell.text.saturating_mul(repeats));
        }
    }
}

impl OdsTable {
    fn add(&mut self, row: &OdsRow) {
        let repeats = row.repeats.min(ODS_MAX_ROWS - self.rows);
        self.cells = self.cells.saturating_add(row.width);
        self.text = self.text.saturating_add(row.text);
        if repeats > 0 {
            self.used_cells += row.used_cells * repeats;
            self.repeated_text =
                self.repeated_text.saturating_add(row.text.saturating_mul(repeats));
            for (list, used) in
                [(&mut self.values, row.values), (&mut self.formulas, row.formulas)]
            {
                if let Some(used) = used {
                    list.add(self.written, self.rows, repeats, used);
                }
            }
        }
        self.written += 1;
        self.rows += repeats;
    }

    fn kept(&self) -> u64 {
        let values = self.values.room().0.saturating_mul(VALUE);
        let formulas = self.formulas.room().0.saturating_mul(TEXT);
        values.saturating_add(formulas).saturating_add(self.repeated_text)
    }

    /// First the cells as they are read, in lists that double as they grow, next to a list that is
    /// being replaced by a larger one. Later a copy of the sheet that is shown, and our own cells
    /// made from it.
    fn passing(&self) -> u64 {
        let reading = self.cells.saturating_mul(2 * (VALUE + TEXT)).saturating_add(self.text);
        let replaced = (self.values.room().1 * VALUE).max(self.formulas.room().1 * TEXT);
        let copy = self.values.area.cells().saturating_mul(VALUE).saturating_add(self.repeated_text);
        reading
            .saturating_add(replaced)
            .max(copy.saturating_add(own_cells(self.used_cells, self.repeated_text)))
    }
}

pub fn check_xls(path: &Path) -> DocResult<()> {
    let mut file = cfb::CompoundFile::open(BufReader::new(fs::File::open(path)?)).map_err(unreadable)?;
    let mut bytes = Vec::new();
    let mut stream =
        file.open_stream("Workbook").or_else(|_| file.open_stream("Book")).map_err(unreadable)?;
    stream.read_to_end(&mut bytes).map_err(unreadable)?;
    check_xls_stream(&bytes, MAX_OPEN_BYTES)
}

const XLS_CONTINUE: u16 = 0x003C;

fn u16_at(data: &[u8], at: usize) -> DocResult<u16> {
    match data.get(at..).and_then(<[u8]>::first_chunk) {
        Some(bytes) => Ok(u16::from_le_bytes(*bytes)),
        None => Err(unreadable("a record ends too early")),
    }
}

fn u32_at(data: &[u8], at: usize) -> DocResult<u32> {
    match data.get(at..).and_then(<[u8]>::first_chunk) {
        Some(bytes) => Ok(u32::from_le_bytes(*bytes)),
        None => Err(unreadable("a record ends too early")),
    }
}

/// Takes the next record off the front of the stream.
fn next_record<'a>(stream: &mut &'a [u8]) -> DocResult<Option<(u16, &'a [u8])>> {
    if stream.is_empty() {
        return Ok(None);
    }
    let (kind, len) = (u16_at(stream, 0)?, usize::from(u16_at(stream, 2)?));
    let Some((data, rest)) = stream[4..].split_at_checked(len) else {
        return Err(unreadable("a record ends too early"));
    };
    *stream = rest;
    Ok(Some((kind, data)))
}

/// What the start of the stream says about the whole workbook.
#[derive(Default)]
struct XlsGlobals {
    sheets: Vec<usize>,
    shared_text: Vec<u64>,
    longest_name: u64,
}

fn check_xls_stream(stream: &[u8], max: u64) -> DocResult<()> {
    let mut globals = XlsGlobals::default();
    let mut rest = stream;
    while let Some((kind, data)) = next_record(&mut rest)? {
        match kind {
            0x000A => break,
            0x0085 => {
                globals.sheets.push(u32_at(data, 0)? as usize);
                let name = data.get(6).copied().unwrap_or_default();
                globals.longest_name = globals.longest_name.max(u64::from(name));
            }
            0x0018 => {
                let name = data.get(3).copied().unwrap_or_default();
                globals.longest_name = globals.longest_name.max(u64::from(name));
            }
            0x00FC => {
                let mut parts = vec![data];
                while rest.len() > 4 && u16_at(rest, 0)? == XLS_CONTINUE {
                    parts.extend(next_record(&mut rest)?.map(|(_, data)| data));
                }
                globals.shared_text = shared_text_sizes(&parts)?;
            }
            _ => {}
        }
    }

    let mut estimate = Estimate::default();
    // Each sheet has its own part of the stream. Many sheets over one part would be read forever.
    let mut left = stream.len().saturating_mul(2);
    for &start in &globals.sheets {
        let mut rest = stream.get(start..).ok_or_else(|| unreadable("a sheet is missing"))?;
        let before = rest.len();
        let (kept, passing) = xls_sheet_size(&mut rest, &globals)?;
        left = left.checked_sub(before - rest.len()).ok_or_else(too_large)?;
        estimate.add_sheet(kept, passing, max)?;
    }
    Ok(())
}

/// The most bytes each shared text can take once decoded.
fn shared_text_sizes(parts: &[&[u8]]) -> DocResult<Vec<u64>> {
    let early = || unreadable("the shared texts end too early");
    let mut parts = parts.iter().copied();
    let mut data = parts.next().and_then(|data| data.get(8..)).ok_or_else(early)?;
    let mut sizes = Vec::new();
    loop {
        if data.is_empty() {
            match parts.next() {
                Some(next) => data = next,
                None => return Ok(sizes),
            }
            if data.is_empty() {
                sizes.push(0);
                continue;
            }
        }
        let mut left = usize::from(u16_at(data, 0)?);
        let flags = *data.get(2).ok_or_else(early)?;
        sizes.push(left as u64 * 3 + HEAP);
        data = &data[3..];
        let mut skip = 0usize;
        if flags & 0x8 != 0 {
            skip += usize::from(u16_at(data, 0)?) * 4;
            data = &data[2..];
        }
        if flags & 0x4 != 0 {
            skip = skip.saturating_add(u32_at(data, 0)? as usize);
            data = &data[4..];
        }
        let mut wide = flags & 1 != 0;
        loop {
            let size = if wide { 2 } else { 1 };
            let here = left.min(data.len() / size);
            data = &data[here * size..];
            left -= here;
            if left == 0 {
                break;
            }
            data = parts.next().ok_or_else(early)?;
            wide = data.first().ok_or_else(early)? & 1 != 0;
            data = &data[1..];
        }
        while skip > 0 {
            if data.is_empty() {
                data = parts.next().ok_or_else(early)?;
            }
            let here = skip.min(data.len());
            data = &data[here..];
            skip -= here;
        }
    }
}

/// The most text a formula can turn into: signs in the stream are short, names are not.
fn formula_text(tokens: &[u8], longest_name: u64) -> u64 {
    let names = tokens
        .iter()
        // PtgName, PtgNameX, PtgRef3d, PtgArea3d and their error forms, in the three classes.
        .filter(|token| matches!(*token & 0x1F, 0x03 | 0x19..=0x1D) && **token >= 0x20)
        .count() as u64;
    // A name can be a sheet and a name, each with quotes.
    HEAP + tokens.len() as u64 * 8 + names * (longest_name * 6 + 8)
}

/// What one sheet keeps, and what is used while it is read.
fn xls_sheet_size(rest: &mut &[u8], globals: &XlsGlobals) -> DocResult<(u64, u64)> {
    let (mut values, mut formulas) = (Area::default(), Area::default());
    let (mut cells, mut text, mut formula_bytes) = (0u64, 0u64, 0u64);
    let (mut sharing, mut longest_shared) = (0u64, 0u64);
    let (mut started, mut depth) = (false, 0usize);
    while let Some((kind, data)) = next_record(rest)? {
        match kind {
            0x0809 if started => depth += 1,
            0x0809 => started = true,
            0x000A if depth == 0 => break,
            0x000A => depth -= 1,
            _ if depth > 0 => {}
            0x0203 | 0x0204 | 0x0205 | 0x00D6 | 0x00FD | 0x027E | 0x0006 => {
                let (row, col) = (u64::from(u16_at(data, 0)?), u64::from(u16_at(data, 2)?));
                values.add(row, col, col);
                cells += 1;
                match kind {
                    0x0204 | 0x00D6 => text += data.len() as u64 * 3 + HEAP,
                    0x00FD => {
                        let index = u32_at(data, 6)? as usize;
                        text += globals.shared_text.get(index).copied().unwrap_or_default();
                    }
                    0x0006 => {
                        formulas.add(row, col, col);
                        let tokens = data.get(20..).unwrap_or_default();
                        // PtgExp: the formula is in the record of the whole range.
                        if tokens.get(2) == Some(&1) {
                            sharing += 1;
                        } else {
                            formula_bytes += formula_text(tokens, globals.longest_name);
                        }
                    }
                    _ => {}
                }
            }
            0x0207 => {
                cells += 1;
                text += data.len() as u64 * 3 + HEAP;
            }
            0x00BD => {
                let row = u64::from(u16_at(data, 0)?);
                let first = u64::from(u16_at(data, 2)?);
                let last = u64::from(u16_at(data, data.len().saturating_sub(2))?);
                values.add(row, first.min(last), last.max(first));
                cells += data.len() as u64 / 6;
            }
            0x04BC | 0x0221 => {
                longest_shared = longest_shared.max(formula_text(data, globals.longest_name));
            }
            _ => {}
        }
    }
    let formula_bytes = formula_bytes.saturating_add(sharing.saturating_mul(longest_shared));
    let sheet = values.cells() * VALUE + text;
    let kept = sheet.saturating_add(formulas.cells() * TEXT).saturating_add(formula_bytes);
    // Cells as they are read, in a list that doubles as it grows. Later a copy of the sheet, and
    // our own cells made from it.
    let passing = sheet.saturating_add(own_cells(cells, text)).max(cells * 2 * (VALUE + 8));
    Ok((kept, passing))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: u64 = 1_000_000;

    fn is_too_large(result: DocResult<()>) -> bool {
        result.is_err_and(|err| err.to_string().contains(TOO_LARGE_MARK))
    }

    fn ods(rows: &str) -> DocResult<()> {
        let xml = format!("<d><table:table table:name=\"a\">{rows}</table:table></d>");
        check_ods_content(xml.as_bytes(), MAX)
    }

    #[test]
    fn empty_ods_cells_up_to_the_end_of_the_sheet_cost_nothing() -> DocResult<()> {
        let empty = r#"<table:table-cell table:number-columns-repeated="16384"/>"#;
        ods(&format!(
            r#"<table:table-row><table:table-cell office:value-type="float" office:value="1"/>{empty}</table:table-row>
               <table:table-row table:number-rows-repeated="1048575">{empty}</table:table-row>"#
        ))
    }

    #[test]
    fn repeated_ods_cells_and_spaces_are_counted() {
        let row = |repeats: u32, cell: &str| {
            format!(r#"<table:table-row table:number-rows-repeated="{repeats}">{cell}</table:table-row>"#)
        };
        let number = r#"<table:table-cell office:value-type="float" office:value="1"/>"#;
        assert!(ods(&row(1000, number)).is_ok());
        assert!(is_too_large(ods(&row(50_000, number))));
        // Empty rows between two used ones are built too.
        let apart = row(1, number) + &row(50_000, "<table:table-cell/>") + &row(1, number);
        assert!(is_too_large(ods(&apart)));
        let spaces = r#"<table:table-cell office:value-type="string"><text:p>a<text:s text:c="2000000"/></text:p></table:table-cell>"#;
        assert!(is_too_large(ods(&row(1, spaces))));
        // The same when the file is cut before the row ends.
        assert!(is_too_large(ods(&format!("<table:table-row>{}", spaces.replace("</table:table-cell>", "")))));
        assert!(ods(&row(1, &row(1, number))).is_err());
    }

    #[test]
    fn ods_lists_grow_by_doubling() {
        let mut list = OdsList::default();
        assert_eq!(list.room(), (0, 0));
        list.add(4, 10, 1, (2, 2));
        list.add(6, 12, 1, (2, 11));
        assert_eq!(list.room(), (30, 0));
        list.add(7, 13, 98, (5, 5));
        // 101 rows of 10 cells, from room for the 4 written ones.
        assert_eq!(list.room(), (1280, 640));
    }

    fn record(kind: u16, data: &[u8]) -> Vec<u8> {
        let len = u16::try_from(data.len()).unwrap_or_default();
        [&kind.to_le_bytes(), &len.to_le_bytes(), data].concat()
    }

    fn xls(sheets: usize, body: &[u8]) -> Vec<u8> {
        let shared = record(0x00FC, &[&[0; 8][..], &[4, 0, 0], b"text", &[2, 0, 1], &[65, 0, 66, 0]].concat());
        let start = (sheets * 12 + shared.len() + 4) as u32;
        let entry = record(0x0085, &[&start.to_le_bytes()[..], &[0, 0, 1, 0]].concat());
        let sheet = [record(0x0809, &[0; 4]), body.to_vec(), record(0x000A, &[])].concat();
        [entry.repeat(sheets), shared, record(0x000A, &[]), sheet].concat()
    }

    #[test]
    fn xls_sheets_are_measured_together() {
        let cell = |row: u16, col: u16| {
            record(0x0203, &[&row.to_le_bytes()[..], &col.to_le_bytes(), &[0; 10]].concat())
        };
        let near = [cell(0, 0), cell(99, 9)].concat();
        assert!(check_xls_stream(&xls(1, &near), MAX).is_ok());
        let far = [cell(0, 0), cell(999, 9)].concat();
        assert!(check_xls_stream(&xls(1, &far), MAX).is_ok());
        // Sheets that all point at one part of the stream.
        assert!(is_too_large(check_xls_stream(&xls(9, &far), MAX)));
        assert!(check_xls_stream(&xls(1, &far[..20]), MAX).is_err());
    }

    #[test]
    fn xls_shared_texts_are_sized_across_records() -> DocResult<()> {
        let first = [&[0; 8][..], &[3, 0, 0], b"abc", &[5, 0, 1], &[65, 0, 66, 0]].concat();
        let second = [&[0][..], b"cde", &[1, 0, 8, 2, 0], b"x", &[0; 3]].concat();
        let sizes = shared_text_sizes(&[&first, &second, &[0; 5], &[2, 0, 0, 65, 66]])?;
        assert_eq!(sizes, [3, 5, 1, 2].map(|chars| chars * 3 + HEAP));
        assert!(shared_text_sizes(&[&first]).is_err());
        Ok(())
    }
}
