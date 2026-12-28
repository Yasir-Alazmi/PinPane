//! What a file looks like as one small page: a few styled lines, or the corner of a table.

use alloc::{borrow::ToOwned, format, string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Markdown,
    Text,
    Data,
    Table,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Title,
    Heading,
    Body,
    Code,
    Rule,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Line {
    pub style: Style,
    pub text: String,
    pub rtl: bool,
    /// How many characters at the start are the name of a value, in JSON and the like.
    pub key: usize,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Page {
    Lines(Vec<Line>),
    Table(Vec<Vec<String>>),
}

/// More than fits on the page at any size.
const MAX_LINES: usize = 40;
const MAX_COLUMNS: usize = 4;
const MAX_CHARS: usize = 400;

/// `None` when there is nothing to show, so that the file keeps its icon.
pub fn page(kind: Kind, source: &str) -> Option<Page> {
    let source = source.trim_start_matches('\u{feff}');
    let page = match kind {
        Kind::Markdown => Page::Lines(markdown(source)),
        Kind::Text => Page::Lines(text(source)),
        Kind::Data => Page::Lines(data(source)),
        Kind::Table => Page::Table(table(source)),
    };
    let empty = match &page {
        Page::Lines(lines) => lines.iter().all(|l| l.text.trim().is_empty()),
        Page::Table(rows) => rows.is_empty(),
    };
    (!empty).then_some(page)
}

/// The first letter decides, or most of them: "PinPane — قواعد العمل" is an Arabic line.
pub fn is_rtl(text: &str) -> bool {
    let (mut rtl, mut all, mut first) = (0, 0, false);
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        let r = matches!(u32::from(c), 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF);
        first |= all == 0 && r;
        all += 1;
        rtl += usize::from(r);
    }
    first || rtl * 2 > all
}

fn short(text: &str) -> String {
    text.chars().take(MAX_CHARS).collect()
}

fn line(style: Style, text: String) -> Line {
    Line { style, rtl: style != Style::Code && is_rtl(&text), text, key: 0 }
}

fn text(source: &str) -> Vec<Line> {
    let lines = source.lines().skip_while(|l| l.trim().is_empty()).take(MAX_LINES);
    lines.map(|l| line(Style::Body, short(l.trim_end()))).collect()
}

fn data(source: &str) -> Vec<Line> {
    // A file written on one line is opened up, or the page would show only its first words.
    let opened;
    let one_line = source.trim().lines().nth(1).is_none();
    let source = if one_line && source.trim_start().starts_with(['{', '[']) {
        opened = open_up(source);
        &opened
    } else {
        source
    };
    let lines = source.lines().filter(|l| !l.trim().is_empty()).take(MAX_LINES);
    lines
        .map(|l| {
            let l = short(&l.trim_end().replace('\t', "  "));
            let key = if l.trim_start().starts_with(['#', ';', '/']) { 0 } else { key_length(&l) };
            Line { key, ..line(Style::Code, l) }
        })
        .collect()
}

/// Characters before the first `:` or `=`, when what is there reads as a name.
fn key_length(line: &str) -> usize {
    let mut quoted = false;
    for (n, c) in line.chars().enumerate() {
        match c {
            '"' => quoted = !quoted,
            ':' | '=' if !quoted => return n,
            '{' | '[' | ',' if !quoted => return 0,
            _ => {}
        }
    }
    0
}

fn open_up(json: &str) -> String {
    let (mut out, mut depth, mut quoted, mut escaped) = (String::new(), 0usize, false, false);
    for c in json.chars().take(4000) {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
            continue;
        }
        let new_line = |out: &mut String, depth: usize| {
            out.push('\n');
            (0..depth.min(12)).for_each(|_| out.push_str("  "));
        };
        match c {
            '"' => {
                quoted = true;
                out.push(c);
            }
            '{' | '[' => {
                depth += 1;
                out.push(c);
                new_line(&mut out, depth);
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                new_line(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                new_line(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c if c.is_whitespace() => {}
            c => out.push(c),
        }
    }
    out
}

fn table(source: &str) -> Vec<Vec<String>> {
    let Some(first) = source.lines().find(|l| !l.trim().is_empty()) else {
        return Vec::new();
    };
    let count = |d: char| first.matches(d).count();
    let mark = ['\t', ';', '|'].into_iter().fold(',', |best, d| if count(d) > count(best) { d } else { best });
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = source.chars().peekable();
    while rows.len() < MAX_LINES {
        let c = chars.next();
        match c {
            Some('"') if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            Some('"') if quoted || cell.trim().is_empty() => quoted = !quoted,
            Some(c) if quoted => cell.push(if c.is_control() { ' ' } else { c }),
            Some(c) if c == mark => row.push(core::mem::take(&mut cell)),
            Some('\n') | None => {
                row.push(core::mem::take(&mut cell));
                let mut done: Vec<String> = core::mem::take(&mut row);
                if done.iter().any(|c| !c.trim().is_empty()) {
                    done.truncate(MAX_COLUMNS);
                    rows.push(done.iter().map(|c| short(c.trim())).collect());
                }
                if c.is_none() {
                    break;
                }
            }
            Some('\r') => {}
            Some(c) => cell.push(c),
        }
    }
    rows
}

/// Drops the marks of bold, code, links, pictures and HTML tags, and keeps their words.
fn plain(text: &str) -> String {
    const ENTITIES: [(&str, char); 5] =
        [("amp;", '&'), ("lt;", '<'), ("gt;", '>'), ("quot;", '"'), ("nbsp;", ' ')];
    let mut out = String::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let tail = rest.get(c.len_utf8()..).unwrap_or_default();
        rest = match c {
            '*' | '`' | '[' => tail,
            '_' if tail.starts_with('_') => tail.get(1..).unwrap_or_default(),
            '!' if tail.starts_with('[') => tail,
            ']' if tail.starts_with('(') => tail.split_once(')').map_or(tail, |t| t.1),
            ']' => tail,
            '<' if tail.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') => {
                tail.split_once('>').map_or("", |t| t.1)
            }
            '&' => match ENTITIES.iter().find_map(|(name, c)| Some((tail.strip_prefix(name)?, c))) {
                Some((tail, c)) => {
                    out.push(*c);
                    tail
                }
                None => {
                    out.push('&');
                    tail
                }
            },
            c => {
                out.push(c);
                tail
            }
        };
    }
    out.trim().to_owned()
}

/// Front matter says things about the page, not on it.
fn after_front_matter(source: &str) -> &str {
    let inside = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n"));
    match inside.and_then(|s| s.split_once("\n---")) {
        Some((_, rest)) => rest.split_once('\n').map_or("", |r| r.1),
        None => source,
    }
}

fn markdown(source: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let (mut code, mut joined) = (false, false);
    for raw in after_front_matter(source).lines() {
        if out.len() >= MAX_LINES {
            break;
        }
        let t = raw.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            code = !code;
            joined = false;
            continue;
        }
        if code {
            out.push(line(Style::Code, short(&raw.replace('\t', "  "))));
            continue;
        }
        if t.is_empty() {
            joined = false;
            continue;
        }
        if t.len() >= 3 && t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) {
            out.push(line(Style::Rule, String::new()));
            joined = false;
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        let heading = t.trim_start_matches('#');
        let item = ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m));
        // `alone`: this line never continues the paragraph before it.
        let (style, words, alone) = if (1..=6).contains(&hashes) && heading.starts_with(' ') {
            (if hashes == 1 { Style::Title } else { Style::Heading }, plain(heading), true)
        } else if t.starts_with('|') {
            if t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ')) {
                continue;
            }
            let cells: Vec<_> = t.trim_matches('|').split('|').map(plain).collect();
            (Style::Body, cells.join("   "), true)
        } else if let Some(item) = item {
            let (mark, words) = if let Some(todo) = item.strip_prefix("[ ] ") {
                ('☐', todo)
            } else if let Some(done) = item.strip_prefix("[x] ") {
                ('☑', done)
            } else {
                ('•', item)
            };
            (Style::Body, format!("{mark} {}", plain(words)), true)
        } else {
            let numbered = t.starts_with(|c: char| c.is_ascii_digit());
            (Style::Body, plain(t.trim_start_matches(['>', ' '])), numbered)
        };
        if words.is_empty() {
            continue;
        }
        if !alone && joined && let Some(last) = out.last_mut() {
            if last.text.len() < MAX_CHARS {
                last.text.push(' ');
                last.text.push_str(&short(&words));
            }
            continue;
        }
        joined = style == Style::Body && !t.starts_with('|');
        out.push(line(style, short(&words)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(kind: Kind, source: &str) -> Vec<(Style, String, bool, usize)> {
        match page(kind, source) {
            Some(Page::Lines(l)) => l.into_iter().map(|l| (l.style, l.text, l.rtl, l.key)).collect(),
            _ => Vec::new(),
        }
    }

    fn rows(source: &str) -> Vec<Vec<String>> {
        match page(Kind::Table, source) {
            Some(Page::Table(rows)) => rows,
            _ => Vec::new(),
        }
    }

    #[test]
    fn markdown_marks_go_and_the_words_stay() {
        let source = "\u{feff}---\r\na: b\r\n---\r\n# عنوان **مهم**\nسطر أول\nسطر [ثان](http://x)\n\n- [x] done `code`\n| a | b |\n|---|---|\n```\nlet x\n```\n<b>hi</b> 2 &lt; 5\n\nPinPane — قواعد العمل هنا";
        let expected = [
            (Style::Title, "عنوان مهم", true),
            (Style::Body, "سطر أول سطر ثان", true),
            (Style::Body, "☑ done code", false),
            (Style::Body, "a   b", false),
            (Style::Code, "let x", false),
            (Style::Body, "hi 2 < 5", false),
            (Style::Body, "PinPane — قواعد العمل هنا", true),
        ];
        assert_eq!(lines(Kind::Markdown, source), expected.map(|(s, t, r)| (s, t.to_owned(), r, 0)));
    }

    #[test]
    fn data_keeps_its_shape_and_knows_its_names() {
        let line = |t: &str, key| (Style::Code, t.to_owned(), false, key);
        assert_eq!(
            lines(Kind::Data, r#"{"a":"x:\"y","b":[1]}"#),
            [line("{", 0), line(r#"  "a": "x:\"y","#, 5), line(r#"  "b": ["#, 5), line("    1", 0), line("  ]", 0), line("}", 0)]
        );
        assert_eq!(lines(Kind::Data, "# url: x\nport = 80\n- item"), [line("# url: x", 0), line("port = 80", 5), line("- item", 0)]);
    }

    #[test]
    fn tables_split_at_their_own_mark_and_respect_quotes() {
        assert_eq!(rows("الاسم;الرمز\r\n\"أحمد; علي\";007\r\n\r\n"), [["الاسم", "الرمز"], ["أحمد; علي", "007"]]);
        assert_eq!(rows("a,b\n\"say \"\"hi\"\"\nthere\",2"), [["a", "b"], ["say \"hi\" there", "2"]]);
        assert_eq!(rows("a\tb\tc\td\te").first().map(Vec::len), Some(MAX_COLUMNS));
    }

    #[test]
    fn a_file_with_nothing_to_read_keeps_its_icon() {
        for kind in [Kind::Markdown, Kind::Text, Kind::Data, Kind::Table] {
            assert_eq!(page(kind, "\u{feff} \r\n\n"), None, "{kind:?}");
        }
        assert_eq!(page(Kind::Markdown, "---\n***"), None);
    }

    #[test]
    fn strange_input_ends() {
        for bad in ["[", "<a", "&", "\"", "|", "#", "---\n", "`", "](", "ا", "\u{202e}"] {
            for kind in [Kind::Markdown, Kind::Text, Kind::Data, Kind::Table] {
                let _ = page(kind, &bad.repeat(20_000));
            }
        }
    }
}
