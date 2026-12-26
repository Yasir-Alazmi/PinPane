//! Markdown from the words of a PDF and where they stand. The file starts with a short note of the
//! page's shape, which [`crate::page`] reads to print the text the way it looked.

use std::collections::HashMap;
use std::fmt::Write as _;

use engine_pdf::{PdfLine, PdfPageLines, PdfWord};

/// Wider than any space between two words, in letter heights.
const CELL_GAP: f32 = 1.5;
/// Headers, footers and page numbers stand in this part of the page's height.
const EDGE: f32 = 0.12;
const MAX_HEADING: usize = 200;
const BULLETS: [char; 13] = [
    '•', '▪', '■', '●', '○', '◦', '‣', '⁃', '∙', '➢', '\u{f0b7}', '\u{f0a7}', '\u{f0d8}',
];

/// The words on one baseline.
struct Row<'a> {
    page: usize,
    words: Vec<&'a PdfWord>,
    left: f32,
    right: f32,
    baseline: f32,
    size: f32,
    is_bold: bool,
    is_cut: bool,
    is_rtl: bool,
    /// The edges of the lines above and below it.
    column: (f32, f32),
    font: &'a str,
    color: &'a str,
}

impl Row<'_> {
    fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
    }

    fn letters(&self) -> usize {
        self.words.iter().map(|w| w.text.chars().count()).sum()
    }

    /// Whether the next word had no room left on this line.
    fn is_full_before(&self, next: &Self) -> bool {
        let word = next.words.first().map_or(0.0, |w| w.right - w.left);
        let room = if self.is_rtl { self.left - self.column.0 } else { self.column.1 - self.right };
        room < word + self.size * 0.6
    }

    fn indent(&self) -> f32 {
        if self.is_rtl { self.column.1 - self.right } else { self.left - self.column.0 }
    }
}

struct Look {
    body: f32,
    /// Bold says nothing in a file that is bold all over.
    bold_counts: bool,
    /// From one line to the next, in letter heights.
    step: f32,
    /// Heading sizes, largest first.
    headings: Vec<f32>,
}

enum Block {
    Heading { level: usize, text: String },
    /// `mark` is `-` or `1.`; an empty one is a plain paragraph.
    Text { mark: String, text: String },
    Table(Vec<Vec<String>>),
    PageBreak,
}

pub fn write(pages: &[PdfPageLines]) -> String {
    let mut rows: Vec<Row<'_>> =
        pages.iter().enumerate().flat_map(|(at, page)| page_rows(at, page)).collect();
    drop_running(&mut rows, pages);
    let look = look_of(&rows);
    let blocks = blocks(&rows, &look, pages);
    let mut out = card(&rows, &look, pages);
    let mut after_item = false;
    for block in &blocks {
        let is_item = matches!(block, Block::Text { mark, .. } if !mark.is_empty());
        if !(is_item && after_item) {
            out.push('\n');
        }
        after_item = is_item;
        let _ = match block {
            Block::Heading { level, text } => writeln!(out, "{} {text}", "#".repeat(*level)),
            Block::Text { mark, text } if is_item => writeln!(out, "{mark} {text}"),
            Block::Text { text, .. } => writeln!(out, "{}", plain_start(text)),
            Block::Table(cells) => write_table(&mut out, cells),
            Block::PageBreak => writeln!(out, "<div style=\"page-break-after: always\"></div>"),
        };
    }
    out
}

fn is_rtl(text: &str) -> bool {
    let (mut rtl, mut ltr) = (0, 0);
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        if matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}') { rtl += 1 } else { ltr += 1 }
    }
    rtl > ltr
}

/// The value that most letters have, to half a point.
fn most_common<'a>(rows: impl Iterator<Item = &'a Row<'a>>, value: impl Fn(&Row<'_>) -> f32) -> f32 {
    let mut counts: HashMap<i32, usize> = HashMap::new();
    for row in rows {
        *counts.entry((value(row) * 2.0).round() as i32).or_default() += row.letters();
    }
    counts.into_iter().max_by_key(|&(v, n)| (n, v)).map_or(0.0, |(v, _)| v as f32 / 2.0)
}

fn page_rows(page: usize, source: &PdfPageLines) -> Vec<Row<'_>> {
    let mut rows: Vec<Row<'_>> = Vec::new();
    for line in &source.lines {
        let PdfLine { words, is_cut, font, color } = line;
        let left = words.iter().map(|w| w.left).fold(f32::MAX, f32::min);
        let right = words.iter().map(|w| w.right).fold(f32::MIN, f32::max);
        // The longest word decides, not a small mark in front of it.
        let Some(main) = words.iter().max_by_key(|w| w.text.chars().count()) else { continue };
        // The cells of one table row often arrive as lines of their own.
        if let Some(last) = rows.last_mut()
            && belongs_beside(last, (left, right), main)
        {
            last.words.extend(words);
            (last.left, last.right) = (last.left.min(left), last.right.max(right));
            if main.size > last.size {
                (last.size, last.baseline) = (main.size, main.baseline);
            }
            last.is_cut = *is_cut;
            continue;
        }
        rows.push(Row {
            page,
            words: words.iter().collect(),
            left,
            right,
            baseline: main.baseline,
            size: main.size,
            is_bold: false,
            is_cut: *is_cut,
            is_rtl: false,
            column: (left, right),
            font,
            color,
        });
    }
    for row in &mut rows {
        row.is_bold = row.words.iter().all(|w| w.bold);
        row.is_rtl = is_rtl(&row.text());
    }
    // Lines that follow each other closely share their edges.
    let follows = |a: &Row<'_>, b: &Row<'_>| {
        (0.0..a.size * 2.6).contains(&(b.baseline - a.baseline))
            && (a.size - b.size).abs() < 1.0
            && a.left.max(b.left) < a.right.min(b.right)
    };
    for run in rows.chunk_by_mut(follows) {
        let left = run.iter().map(|r| r.left).fold(f32::MAX, f32::min);
        let right = run.iter().map(|r| r.right).fold(f32::MIN, f32::max);
        run.iter_mut().for_each(|r| r.column = (left, right));
    }
    rows
}

/// Whether these words continue the row: another cell of it, or a small raised mark.
fn belongs_beside(row: &Row<'_>, (left, right): (f32, f32), main: &PdfWord) -> bool {
    let size = row.size.max(main.size);
    let rise = (row.baseline - main.baseline).abs();
    let gap = (left - row.right).max(row.left - right);
    let is_mark = row.size.min(main.size) < size * 0.85 && gap < size && rise < size * 0.6;
    gap > -size * 0.2 && (rise < size * 0.3 || is_mark)
}

/// Takes away what repeats at the top or bottom of the pages, whatever number it carries.
fn drop_running(rows: &mut Vec<Row<'_>>, pages: &[PdfPageLines]) {
    let key = |row: &Row<'_>| {
        let height = pages[row.page].height_pt;
        let at_edge = row.baseline < height * EDGE || row.baseline > height * (1.0 - EDGE);
        at_edge.then(|| {
            let words: String = row.text().chars().filter(|c| !c.is_numeric()).collect();
            (words, (row.baseline / 6.0).round() as i32)
        })
    };
    let mut seen: HashMap<_, Vec<usize>> = HashMap::new();
    for row in rows.iter() {
        if let Some((words, height)) = key(row) {
            // A neighbouring step too: the same height may round either way.
            for height in height - 1..=height + 1 {
                let on = seen.entry((words.clone(), height)).or_default();
                if on.last() != Some(&row.page) {
                    on.push(row.page);
                }
            }
        }
    }
    rows.retain(|row| key(row).and_then(|k| seen.get(&k)).is_none_or(|on| on.len() < 3));
}

fn look_of(rows: &[Row<'_>]) -> Look {
    let body = most_common(rows.iter(), |r| r.size);
    let is_body = |row: &&Row<'_>| (row.size - body).abs() < 0.6;
    let letters: usize = rows.iter().filter(is_body).map(Row::letters).sum();
    let bold: usize = rows.iter().filter(is_body).filter(|r| r.is_bold).map(Row::letters).sum();
    let mut steps: Vec<f32> = rows
        .windows(2)
        .filter(|w| w[0].page == w[1].page && w.iter().all(|r| is_body(&r)))
        .map(|w| (w[1].baseline - w[0].baseline) / body.max(1.0))
        .filter(|step| (0.8..3.5).contains(step))
        .collect();
    steps.sort_by(f32::total_cmp);
    let mut look = Look {
        body,
        bold_counts: bold * 2 < letters,
        step: steps.get(steps.len() * 3 / 10).copied().unwrap_or(1.3),
        headings: Vec::new(),
    };
    let mut sizes: Vec<f32> = rows.iter().filter(|r| is_large(r, &look)).map(|r| r.size).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    sizes.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    sizes.truncate(4);
    look.headings = sizes;
    look
}

fn is_large(row: &Row<'_>, look: &Look) -> bool {
    row.size > look.body * 1.12 && row.text().chars().filter(|c| c.is_alphabetic()).count() > 1
}

/// The level of a heading, or nothing for ordinary text.
fn heading_level(rows: &[Row<'_>], at: usize, look: &Look) -> Option<usize> {
    let row = &rows[at];
    if is_large(row, look) {
        let rank = look.headings.iter().position(|size| row.size > size - 1.0);
        return Some(rank.unwrap_or(look.headings.len() - 1) + 1);
    }
    let above = at.checked_sub(1).map(|i| &rows[i]).filter(|r| r.page == row.page);
    let is_apart = above.is_none_or(|above| {
        let gap = row.baseline - above.baseline;
        gap < 0.0 || gap > look.step * row.size * 1.15 || above.size > row.size + 1.0
    });
    let is_short = row.right - row.left < (row.column.1 - row.column.0) * 0.85
        || rows.get(at + 1).is_some_and(|next| !next.is_bold && !row.is_full_before(next));
    let has_words = row.text().chars().filter(|c| c.is_alphabetic()).count() > 2;
    let is_heading = look.bold_counts
        && row.is_bold
        && has_words
        && is_apart
        && is_short
        && row.size > look.body * 0.95
        && row.words.len() <= 14
        && mark_of(row).is_none_or(|(mark, _)| mark != "-");
    is_heading.then_some(look.headings.len() + 1)
}

/// The mark that starts a list item, and how much of the first word it takes.
fn mark_of(row: &Row<'_>) -> Option<(String, usize)> {
    let first = row.words.first()?.text.as_str();
    if let Some(bullet) = first.chars().next().filter(|c| BULLETS.contains(c)) {
        return (row.words.len() > 1 || first.chars().count() > 1)
            .then(|| ("-".to_owned(), bullet.len_utf8()));
    }
    if row.words.len() < 2 {
        return None;
    }
    if ["-", "–", "·", "*"].contains(&first) {
        return Some(("-".to_owned(), first.len()));
    }
    // In Arabic lines the dot often comes out in front.
    let digits = first.strip_suffix(['.', ')']).or(first.strip_prefix('.').filter(|_| row.is_rtl))?;
    let is_number = (1..=3).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    let sign = if first.ends_with(')') { ')' } else { '.' };
    is_number.then(|| (format!("{digits}{sign}"), first.len()))
}

fn has_leader(row: &Row<'_>) -> bool {
    row.text().replace(' ', "").contains(".....")
}

/// Whether `next` goes on with the paragraph that `row` belongs to.
fn goes_on(row: &Row<'_>, next: &Row<'_>, look: &Look, in_item: bool) -> bool {
    if (row.size - next.size).abs() > 0.8 || mark_of(next).is_some() || has_leader(row) {
        return false;
    }
    if row.is_cut {
        return true;
    }
    let gap = next.baseline - row.baseline;
    if row.page == next.page && gap > 0.0 {
        let starts_new = !in_item && next.indent() > next.size * 0.7 && row.indent() < row.size * 0.7;
        return gap <= look.step * row.size * 1.25 && !starts_new && row.is_full_before(next);
    }
    // The top of the next column or page.
    let ends = row.words.last().is_some_and(|w| w.text.ends_with(['.', '!', '?', '؟', ':', '؛']));
    let first = next.words.first().and_then(|w| w.text.chars().next());
    !ends && row.is_full_before(next) && first.is_some_and(|c| c.is_alphabetic() && !c.is_uppercase())
}

fn blocks(rows: &[Row<'_>], look: &Look, pages: &[PdfPageLines]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut at = 0;
    while at < rows.len() {
        let row = &rows[at];
        let before = at.checked_sub(1).map(|i| &rows[i]);
        if let Some(last) = before.filter(|last| last.page != row.page)
            && last.baseline < pages[last.page].height_pt * 0.7
        {
            blocks.push(Block::PageBreak);
        }
        if let Some((cells, count)) = table(&rows[at..], look) {
            blocks.push(Block::Table(cells));
            at += count;
            continue;
        }
        let start = at;
        if let Some(level) = heading_level(rows, at, look) {
            while let Some(next) = rows.get(at + 1)
                && next.page == row.page
                && (next.size - row.size).abs() < 0.6
                && next.is_bold == row.is_bold
                && (0.0..row.size * 2.2).contains(&(next.baseline - rows[at].baseline))
                && (is_large(row, look) || rows[at].is_full_before(next))
                && mark_of(next).is_none()
            {
                at += 1;
            }
            at += 1;
            let text = joined(&rows[start..at], 0, false);
            blocks.push(if text.chars().count() <= MAX_HEADING {
                Block::Heading { level, text }
            } else {
                Block::Text { mark: String::new(), text }
            });
            continue;
        }
        let (mark, skip) = mark_of(row).unwrap_or_default();
        while let Some(next) = rows.get(at + 1)
            && goes_on(&rows[at], next, look, !mark.is_empty())
            && heading_level(rows, at + 1, look).is_none()
            && (cells_of(next).len() < 2 || table(&rows[at + 1..], look).is_none())
        {
            at += 1;
        }
        at += 1;
        let text = joined(&rows[start..at], skip, look.bold_counts);
        if !text.is_empty() {
            blocks.push(Block::Text { mark, text });
        }
    }
    blocks
}

/// The words of the lines as one paragraph. `skip` bytes of the first word are the list mark.
fn joined(rows: &[Row<'_>], skip: usize, bold_counts: bool) -> String {
    let mut words: Vec<(bool, String)> = Vec::new();
    let mut is_cut = false;
    for (index, row) in rows.iter().enumerate() {
        for (place, word) in row.words.iter().enumerate() {
            let skip = if index == 0 && place == 0 { skip } else { 0 };
            let text = escape(word.text.get(skip..).unwrap_or_default());
            match words.last_mut() {
                Some((_, last)) if is_cut && place == 0 => last.push_str(&text),
                _ if text.is_empty() => {}
                _ => words.push((word.bold && bold_counts, text)),
            }
        }
        is_cut = row.is_cut;
    }
    let mut out = String::new();
    for run in words.chunk_by(|a, b| a.0 == b.0) {
        let text = run.iter().map(|w| w.1.as_str()).collect::<Vec<_>>().join(" ");
        // Single bold letters are mathematics.
        let is_bold = run[0].0 && run.iter().any(|w| w.1.chars().filter(|c| c.is_alphabetic()).count() > 1);
        if !out.is_empty() {
            out.push(' ');
        }
        let _ = if is_bold { write!(out, "**{text}**") } else { write!(out, "{text}") };
    }
    out
}

fn escape(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for c in word.chars() {
        if matches!(c, '\\' | '*' | '_' | '`' | '<' | '~' | '|') {
            out.push('\\');
        }
        out.push(c);
    }
    // Only these could become a link or a note.
    if ["](", "]:", "[^"].iter().any(|sign| out.contains(sign)) {
        out = out.replace('[', "\\[");
    }
    // `&copy;` written on the page is not the sign.
    if out.contains('&') && out.contains(';') { out.replace('&', "&amp;") } else { out }
}

/// A paragraph must not turn into a heading, a quote or a list by its first sign.
fn plain_start(text: &str) -> String {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if text.starts_with(['#', '>', '+', '-', '=']) {
        format!("\\{text}")
    } else if digits > 0 && [". ", ") "].iter().any(|sign| text[digits..].starts_with(sign)) {
        format!("{}\\{}", &text[..digits], &text[digits..])
    } else {
        text.to_owned()
    }
}

/// Words that stand close together, as `(left, right, words in reading order)`.
fn cells_of<'a>(row: &Row<'a>) -> Vec<(f32, f32, Vec<&'a PdfWord>)> {
    let mut spots: Vec<(f32, f32)> = row.words.iter().map(|w| (w.left, w.right)).collect();
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cells: Vec<(f32, f32, Vec<&PdfWord>)> = Vec::new();
    for (left, right) in spots {
        match cells.last_mut() {
            Some(cell) if left - cell.1 < row.size * CELL_GAP => cell.1 = cell.1.max(right),
            _ => cells.push((left, right, Vec::new())),
        }
    }
    for &word in &row.words {
        if let Some(cell) = cells.iter_mut().find(|c| word.left >= c.0 && word.left <= c.1) {
            cell.2.push(word);
        }
    }
    cells
}

/// A table that starts at the first row, and how many rows it takes.
fn table(rows: &[Row<'_>], look: &Look) -> Option<(Vec<Vec<String>>, usize)> {
    let first = rows.first()?;
    if cells_of(first).len() < 2 {
        return None;
    }
    let mut found = Vec::new();
    let mut end = 0;
    for (at, row) in rows.iter().enumerate() {
        let gap = at.checked_sub(1).map_or(0.0, |i| row.baseline - rows[i].baseline);
        let cells = cells_of(row);
        let is_near = (0.0..=look.step * row.size.max(look.body) * 2.6).contains(&gap);
        if row.page != first.page || !is_near || has_leader(row) {
            break;
        }
        if cells.len() > 1 {
            end = at + 1;
        } else if at + 1 - end > 2 {
            break;
        }
        found.push((gap, cells));
    }
    found.truncate(end);
    let full = found.iter().map(|(_, cells)| cells.len()).max()?;
    let wide = |cells: usize| cells > 1 && cells * 10 >= full * 7;
    let count = found.iter().filter(|(_, cells)| wide(cells.len())).count();
    if count < if full == 2 { 3 } else { 2 } {
        return None;
    }
    let mut columns: Vec<(f32, f32)> = Vec::new();
    let mut spots: Vec<_> = found
        .iter()
        .filter(|(_, cells)| wide(cells.len()))
        .flat_map(|(_, cells)| cells.iter().map(|c| (c.0, c.1)))
        .collect();
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (left, right) in spots {
        match columns.last_mut() {
            Some(column) if left < column.1 => column.1 = column.1.max(right),
            _ => columns.push((left, right)),
        }
    }
    // Two columns of running text are not a table.
    let letters: usize = rows[..end].iter().map(Row::letters).sum();
    if columns.len() < 2 || letters / (end * columns.len()) > 40 {
        return None;
    }
    let mut out: Vec<Vec<String>> = Vec::new();
    for (gap, cells) in &found {
        // A cell with a second line.
        let goes_on = cells.len() * 2 <= columns.len() && *gap <= look.step * look.body * 1.1 && out.len() > 1;
        if !goes_on {
            out.push(vec![String::new(); columns.len()]);
        }
        let Some(line) = out.last_mut() else { continue };
        for (left, right, words) in cells {
            let shared = |c: &(f32, f32)| right.min(c.1) - left.max(c.0);
            let place = (0..columns.len()).max_by(|&a, &b| shared(&columns[a]).total_cmp(&shared(&columns[b])));
            let Some(cell) = place.and_then(|place| line.get_mut(place)) else { continue };
            for word in words {
                if !cell.is_empty() {
                    cell.push(' ');
                }
                cell.push_str(&escape(&word.text));
            }
        }
    }
    if rows[..end].iter().filter(|r| r.is_rtl).count() * 2 > end {
        out.iter_mut().for_each(|line| line.reverse());
    }
    Some((out, end))
}

fn write_table(out: &mut String, rows: &[Vec<String>]) -> std::fmt::Result {
    for (index, row) in rows.iter().enumerate() {
        writeln!(out, "| {} |", row.join(" | "))?;
        if index == 0 {
            writeln!(out, "|{}", " --- |".repeat(row.len()))?;
        }
    }
    Ok(())
}

/// The page's shape in one line that other programs skip:
/// `page 595x842; margins 72 57 72 57; text 11 1.35 Calibri; h1 18 center 1f4e79`.
fn card(rows: &[Row<'_>], look: &Look, pages: &[PdfPageLines]) -> String {
    let Some(page) = rows.first().map(|row| &pages[row.page]) else { return String::new() };
    let edge = |value: &dyn Fn(&Row<'_>) -> f32| {
        let mut all: Vec<f32> = rows.iter().map(value).collect();
        all.sort_by(f32::total_cmp);
        all.get(all.len() / 50).copied().unwrap_or(0.0).max(0.0)
    };
    let mut out = format!(
        "---\npinpane-layout: page {:.0}x{:.0}; margins {:.0} {:.0} {:.0} {:.0}",
        page.width_pt,
        page.height_pt,
        edge(&|r| r.baseline - r.size),
        edge(&|r| pages[r.page].width_pt - r.column.1),
        edge(&|r| pages[r.page].height_pt - r.baseline),
        edge(&|r| r.left),
    );
    let is_body = |row: &&Row<'_>| (row.size - look.body).abs() < 0.6;
    let letters = |from: f32, to: f32| -> usize {
        let share = |r: &&Row<'_>| (from..to).contains(&((r.right - r.left) / page.width_pt));
        rows.iter().filter(is_body).filter(share).map(Row::letters).sum()
    };
    if letters(0.28, 0.48) > letters(0.48, 2.0) * 2 && rows.len() > 20 {
        out.push_str("; columns 2");
        match lead(rows, look, pages) {
            0 => {}
            count => {
                let _ = write!(out, " after {count}");
            }
        }
    }
    let mut fonts: HashMap<&str, usize> = HashMap::new();
    for row in rows.iter().filter(is_body) {
        *fonts.entry(row.font).or_default() += row.letters();
    }
    let font = fonts.into_iter().max_by_key(|&(name, count)| (count, name)).map_or("", |(name, _)| name);
    let _ = write!(out, "; text {:.1} {:.2} {}", look.body, look.step, family(font));
    for level in 1..=look.headings.len() + 1 {
        let mine: Vec<&Row<'_>> = (0..rows.len())
            .filter(|&at| heading_level(rows, at, look) == Some(level))
            .map(|at| &rows[at])
            .collect();
        let Some(first) = mine.first() else { continue };
        let _ = write!(out, "; h{level} {:.1}", first.size);
        let is_centred = |row: &&&Row<'_>| {
            let (left, right) = (row.left, pages[row.page].width_pt - row.right);
            (left - right).abs() < page.width_pt * 0.04 && left > page.width_pt * 0.16
        };
        // The first of the largest is the title, whatever the chapters do.
        let mine = if level == 1 { &mine[..1] } else { &mine[..] };
        if mine.iter().filter(is_centred).count() * 2 > mine.len() {
            out.push_str(" center");
        }
        if first.color.len() == 7 && first.color != "#000000" {
            let _ = write!(out, " {}", &first.color[1..]);
        }
    }
    out.push_str("\n---\n");
    out
}

/// How many paragraphs, lists and so on stand over the full width before the columns begin.
fn lead(rows: &[Row<'_>], look: &Look, pages: &[PdfPageLines]) -> usize {
    let is_narrow = |row: &Row<'_>| {
        let width = pages[row.page].width_pt;
        let share = (row.column.1 - row.column.0) / width;
        // Short lines in the middle are names under the title, not a column.
        let is_middle = ((row.column.0 + row.column.1) / width - 1.0).abs() < 0.15;
        (row.size - look.body).abs() < 0.6 && (0.28..0.48).contains(&share) && !is_middle
    };
    let Some(first) = rows.windows(4).position(|w| w.iter().all(is_narrow)) else { return 0 };
    let is_item = |block: &Block| matches!(block, Block::Text { mark, .. } if !mark.is_empty());
    let before = blocks(&rows[..=first], look, pages);
    let in_list = before.windows(2).filter(|w| w.iter().all(is_item)).count();
    before.len() - in_list - 1
}

/// `TimesNewRomanPS-BoldMT` as a page knows it: `Times New Roman`.
fn family(font: &str) -> String {
    let name = font.split(['-', ',']).next().unwrap_or_default();
    let name = name.trim_end_matches("MT").trim_end_matches("PS");
    // The fonts of TeX are on few computers; these look closest.
    if ["CMR", "LMRoman", "NimbusRom", "SFRM", "Times"].iter().any(|tex| name.starts_with(tex)) {
        return "Times New Roman".to_owned();
    }
    if ["Helvetica", "NimbusSan", "CMSS", "LMSans"].iter().any(|tex| name.starts_with(tex)) {
        return "Arial".to_owned();
    }
    let mut out = String::new();
    let mut after_small = false;
    for c in name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ') {
        if c.is_ascii_uppercase() && after_small {
            out.push(' ');
        }
        after_small = c.is_ascii_lowercase();
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, left: f32, baseline: f32, size: f32) -> PdfLine {
        let mut at = left;
        let mut line = PdfLine { font: "Arial".into(), color: "#000000".into(), ..PdfLine::default() };
        // `>` stands for the gap in front of a table's next column.
        for word in text.split(' ') {
            let (jump, word) = word.strip_prefix('>').map_or((0.0, word), |w| (size * 4.0, w));
            let bold = word.starts_with("B:");
            let word = word.trim_start_matches("B:");
            at += jump;
            let right = at + word.chars().count() as f32 * size * 0.5;
            line.words.push(PdfWord { text: word.into(), left: at, right, baseline, size, bold });
            at = right + size * 0.25;
        }
        line
    }

    fn page(lines: Vec<PdfLine>) -> PdfPageLines {
        PdfPageLines { width_pt: 600.0, height_pt: 800.0, lines }
    }

    fn body(pages: &[PdfPageLines]) -> String {
        let text = write(pages);
        text.splitn(3, "---\n").last().unwrap_or_default().trim().to_owned()
    }

    const LONG: &str = "one line of words that goes to the edge of the page";

    #[test]
    fn lines_become_paragraphs_and_headings() {
        let text = body(&[page(vec![
            line("Big title", 50.0, 100.0, 20.0),
            line(LONG, 50.0, 140.0, 10.0),
            line("and ends here.", 50.0, 153.0, 10.0),
            line("B:Small B:heading", 50.0, 185.0, 10.0),
            line(LONG, 50.0, 200.0, 10.0),
            line("with B:strong words.", 50.0, 213.0, 10.0),
        ])]);
        let wanted = format!(
            "# Big title\n\n{LONG} and ends here.\n\n## Small heading\n\n{LONG} with **strong** words."
        );
        assert_eq!(text, wanted);
    }

    #[test]
    fn a_cut_word_is_whole_again() {
        let mut first = line("one line of words that goes to the infor", 50.0, 100.0, 10.0);
        first.is_cut = true;
        let text = body(&[page(vec![first, line("mation desk", 50.0, 113.0, 10.0)])]);
        assert_eq!(text, "one line of words that goes to the information desk");
    }

    #[test]
    fn repeated_headers_and_page_numbers_go() {
        let pages: Vec<_> = (1..=4)
            .map(|n| {
                page(vec![
                    line("My Journal 2024", 50.0, 30.0, 8.0),
                    line(&format!("Page body {n} stays."), 50.0, 300.0, 10.0),
                    line(&n.to_string(), 300.0, 780.0, 8.0),
                ])
            })
            .collect();
        let text = body(&pages);
        assert!(!text.contains("Journal") && text.contains("Page body 4 stays."), "{text}");
        assert!(!text.lines().any(|l| l.trim() == "3"), "{text}");
    }

    #[test]
    fn lists_and_risky_signs_stay_what_they_are() {
        let text = body(&[page(vec![
            line("• first a*b", 50.0, 100.0, 10.0),
            line("• second", 50.0, 113.0, 10.0),
            line(".3 بند ثالث", 50.0, 126.0, 10.0),
            line("# not a heading", 50.0, 160.0, 10.0),
            line("2024. was a year", 50.0, 200.0, 10.0),
        ])]);
        assert_eq!(text, "- first a\\*b\n- second\n3. بند ثالث\n\n\\# not a heading\n\n2024\\. was a year");
    }

    #[test]
    fn aligned_cells_become_a_table() {
        let text = body(&[page(vec![
            line("Name >Age >City", 50.0, 100.0, 10.0),
            line("Omar >31 >Salalah", 50.0, 115.0, 10.0),
            line("Mona >28 >Muscat", 50.0, 130.0, 10.0),
        ])]);
        assert_eq!(
            text,
            "| Name | Age | City |\n| --- | --- | --- |\n| Omar | 31 | Salalah |\n| Mona | 28 | Muscat |"
        );
    }

    #[test]
    fn a_wide_first_page_stays_wide_before_two_columns() {
        let narrow = format!("{LONG}.");
        let column = |left: f32| {
            let narrow = &narrow;
            (0..14).map(move |n| line(narrow, left, 100.0 + n as f32 * 13.0, 10.0))
        };
        let cover = page(vec![
            line("Big title", 50.0, 100.0, 20.0),
            line(LONG, 178.0, 140.0, 10.0),
            line(LONG, 178.0, 153.0, 10.0),
            line(LONG, 178.0, 166.0, 10.0),
            line(&format!("{LONG}."), 178.0, 179.0, 10.0),
            line("• one", 50.0, 210.0, 10.0),
            line("• two", 50.0, 223.0, 10.0),
            line(&format!("{LONG} {LONG}."), 50.0, 260.0, 10.0),
        ]);
        let text = write(&[cover, page(column(50.0).chain(column(320.0)).collect())]);
        // The title, the names, the list, the paragraph and the page break.
        assert!(text.contains("; columns 2 after 5;"), "{text}");
        let html = crate::page::from_markdown("t", &text, std::path::Path::new("."));
        assert!(html.contains("body>:nth-child(-n+5){column-span:all}"), "{html}");
    }

    #[test]
    fn the_card_remembers_the_page() {
        let text = write(&[page(vec![
            line("Big title", 50.0, 100.0, 20.0),
            line(LONG, 50.0, 140.0, 10.0),
            line("and ends here.", 50.0, 153.0, 10.0),
        ])]);
        assert!(
            text.starts_with("---\npinpane-layout: page 600x800; margins 80 "),
            "{text}"
        );
        assert!(text.contains("; text 10.0 1.30 Arial; h1 20.0\n---\n"), "{text}");
        assert_eq!(family("TimesNewRomanPS-BoldMT"), "Times New Roman");
    }
}
