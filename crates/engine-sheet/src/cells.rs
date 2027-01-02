//! The used cells of one sheet. Empty ones take no memory, however far apart the used ones are.

use std::collections::HashMap;
use std::ops::Range;

use doc_core::DocResult;

use crate::{contains_arabic_or_hebrew, limits};

/// What one window may take, and what all sheets of a converted workbook may take together.
pub const MAX_WINDOW_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_WORKBOOK_BYTES: usize = 512 * 1024 * 1024;

/// Rows are filled up to the full width, unless that is mostly empty cells in a huge sheet.
pub const MAX_PADDED_CELLS: usize = 1_000_000;

#[derive(Debug)]
struct CellText {
    row: u32,
    col: u32,
    start: usize,
    len: u32,
}

pub const CELL_BYTES: usize = size_of::<CellText>();
/// Room for a number or a date as text.
pub const NUMBER_BYTES: usize = 24;

#[derive(Debug, Default)]
pub struct SheetCells {
    pub height: usize,
    pub width: usize,
    pub is_rtl: bool,
    /// The text of all cells, one after the other.
    text: String,
    /// In the order of the rows.
    cells: Vec<CellText>,
    /// Where a text used by many cells was put, by its address in the workbook.
    shared: HashMap<usize, usize>,
    /// First and last used row, first and last used column.
    used: Option<[u32; 4]>,
}

impl SheetCells {
    /// Takes the memory at once. Growing step by step would need up to three times as much.
    pub fn with_capacity(cells: usize, text: usize) -> Self {
        Self {
            text: String::with_capacity(text),
            cells: Vec::with_capacity(cells),
            ..Self::default()
        }
    }

    pub fn push(&mut self, row: u32, col: u32, text: &str) {
        self.is_rtl = self.is_rtl || contains_arabic_or_hebrew(text);
        let start = self.text.len();
        self.text.push_str(text);
        self.add(row, col, start, text.len());
    }

    /// A text that lives as long as the workbook, so its address tells it apart.
    pub fn push_shared(&mut self, row: u32, col: u32, text: &str) {
        if let Some(&start) = self.shared.get(&(text.as_ptr() as usize))
            && !text.is_empty()
        {
            self.add(row, col, start, text.len());
        } else {
            self.shared.insert(text.as_ptr() as usize, self.text.len());
            self.push(row, col, text);
        }
    }

    fn add(&mut self, row: u32, col: u32, start: usize, len: usize) {
        let [top, bottom, left, right] = self.used.unwrap_or([row, row, col, col]);
        self.used = Some([top.min(row), bottom.max(row), left.min(col), right.max(col)]);
        // Excel allows 32,767 characters in a cell. More than 4 GB cannot come from a real one.
        let len = u32::try_from(len).unwrap_or(0);
        if len > 0 {
            self.cells.push(CellText { row, col, start, len });
        }
    }

    /// Counts rows and columns from the first used cell, and returns where it was.
    pub fn start_at_first_used(&mut self) -> (u32, u32) {
        self.shared = HashMap::new();
        let [top, bottom, left, right] = match self.used {
            Some(used) => used,
            None => return (0, 0),
        };
        for cell in &mut self.cells {
            cell.row -= top;
            cell.col -= left;
        }
        self.cells.sort_by_key(|cell| cell.row);
        self.cells.shrink_to_fit();
        self.text.shrink_to_fit();
        self.height = (bottom - top) as usize + 1;
        self.width = (right - left) as usize + 1;
        (top, left)
    }

    pub fn bytes(&self) -> usize {
        self.text.capacity() + self.cells.capacity() * CELL_BYTES
    }

    /// The rows as lists of texts. What they take is subtracted from `left` before they are built.
    pub fn rows(&self, range: Range<usize>, left: &mut usize) -> DocResult<Vec<Vec<String>>> {
        let first = self.cells.partition_point(|cell| (cell.row as usize) < range.start);
        let end = self.cells.partition_point(|cell| (cell.row as usize) < range.end);
        let cells = &self.cells[first..end];
        let area = range.len().saturating_mul(self.width);
        let padded = area <= MAX_PADDED_CELLS.max(cells.len().saturating_mul(4));

        let widths = || {
            let mut rest = cells;
            range.clone().map(move |row| {
                let count = rest.iter().take_while(|cell| cell.row as usize == row).count();
                let (here, after) = rest.split_at(count);
                rest = after;
                let used = here.iter().map(|cell| cell.col as usize + 1).max().unwrap_or(0);
                (here, if padded { self.width } else { used })
            })
        };
        let slots: usize = widths().map(|(_, width)| width).fold(0, usize::saturating_add);
        let text: usize = cells.iter().map(|cell| cell.len as usize).fold(0, usize::saturating_add);
        let bytes = slots
            .saturating_add(range.len())
            .saturating_mul(size_of::<String>())
            .saturating_add(text);
        *left = left.checked_sub(bytes).ok_or_else(limits::too_large)?;

        let mut rows = Vec::with_capacity(range.len());
        for (here, width) in widths() {
            let mut row = vec![String::new(); width];
            for cell in here {
                let text = self.text.get(cell.start..cell.start + cell.len as usize);
                if let (Some(slot), Some(text)) = (row.get_mut(cell.col as usize), text) {
                    text.clone_into(slot);
                }
            }
            rows.push(row);
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_used_by_many_cells_is_kept_once_and_counted_each_time() -> DocResult<()> {
        let text = "مرحبا".repeat(10);
        let mut cells = SheetCells::default();
        for row in 0..1000 {
            cells.push_shared(row, row % 2, &text);
        }
        cells.start_at_first_used();
        assert!(cells.is_rtl);
        assert_eq!(cells.text.len(), text.len());

        let mut left = 200_000;
        let rows = cells.rows(10..12, &mut left)?;
        assert_eq!(rows, [[text.clone(), String::new()], [String::new(), text]]);
        assert_eq!(left, 200_000 - 2 * 100 - 6 * size_of::<String>());

        let too_much = cells.rows(0..1000, &mut { 150_000 });
        assert!(too_much.is_err_and(|err| err.to_string().contains(limits::TOO_LARGE_MARK)));
        Ok(())
    }

    #[test]
    fn rows_out_of_order_start_at_the_first_used_cell() -> DocResult<()> {
        let mut cells = SheetCells::default();
        for (row, col, text) in [(7, 4, "d"), (5, 3, "b"), (5, 2, "a"), (7, 4, "D")] {
            cells.push(row, col, text);
        }
        assert_eq!(cells.start_at_first_used(), (5, 2));
        let rows = cells.rows(0..cells.height, &mut { 10_000 })?;
        assert_eq!(rows, [["a", "b", ""], ["", "", ""], ["", "", "D"]]);
        Ok(())
    }
}
