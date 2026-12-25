//! Web pages made from text, Markdown and tables. Nothing in the source can become code.

use std::fmt::Write as _;
use std::path::{Component, Path};

use engine_pdf::encode_base64_standard;
use image::ImageFormat;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};

use crate::SheetRows;

/// `plaintext` makes every paragraph and cell choose its own direction.
const STYLE: &str = "body{font:15px/1.7 'Segoe UI',Tahoma,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;color:#1b1d21;background:#fff}\
h1,h2,h3,h4,h5,h6,p,li,td,th,dt,dd,pre,blockquote,figcaption,summary{unicode-bidi:plaintext;text-align:start}\
h1,h2,h3,h4,h5,h6{line-height:1.35;margin:1.5em 0 .6em;break-after:avoid}\
h1{font-size:1.9em}h2{font-size:1.5em}h3{font-size:1.22em}h4{font-size:1.05em}h5,h6{font-size:1em;color:#5b6069}\
h1,h2{border-bottom:1px solid #dfe2e7;padding-bottom:.25em}body>:first-child{margin-top:0}\
p,ul,ol,dl,pre,table,blockquote{margin:.8em 0}ul,ol{padding-inline-start:1.8em}li>ul,li>ol{margin:.2em 0}\
a{color:#0b62c4;text-decoration:none}hr{border:0;border-top:1px solid #cfd3da;margin:1.6em 0}\
code,kbd,samp{font:.9em Consolas,'Segoe UI',monospace;background:#eff1f4;border-radius:4px;padding:.12em .35em}\
pre{white-space:pre-wrap;overflow-wrap:anywhere;font-family:Consolas,'Segoe UI',monospace}\
pre:not(.text){background:#f4f5f7;border:1px solid #e3e6ea;padding:.8em 1em;border-radius:6px;font-size:.9em;line-height:1.5;box-decoration-break:clone}\
pre code{font:inherit;background:none;padding:0}\
.text{font-family:'Segoe UI',Tahoma,sans-serif;line-height:1.6;margin:0}.columns{font-family:Consolas,'Segoe UI',monospace;line-height:1.35}\
.text+.text,.page-break{break-before:page}\
table{border-collapse:collapse}\
td,th{border:1px solid #c9ccd3;padding:.35em .7em;vertical-align:top;overflow-wrap:break-word}\
th{background:#eef0f3}tr,img,figure{break-inside:avoid}img{max-width:100%;max-height:24cm;height:auto;vertical-align:middle}\
li:has(>input),li:has(>p>input){list-style:none}li>input,li>p>input{margin:0;margin-inline:-1.4em .4em;vertical-align:-.1em}\
blockquote{border-inline-start:4px solid #d5d9df;margin-inline:0;padding-inline-start:1em;color:#50555e}\
blockquote[class]{color:inherit;border-color:var(--c);background:color-mix(in srgb,var(--c) 7%,#fff);padding:.5em 1em}\
.markdown-alert-note{--c:#0969da}.markdown-alert-tip{--c:#1a7f37}.markdown-alert-important{--c:#8250df}.markdown-alert-warning{--c:#9a6700}.markdown-alert-caution{--c:#cf222e}\
.footnote-definition{font-size:.88em}.footnote-definition p{display:inline}.footnote-definition-label{margin-inline-end:.4em}\
[align=center],[align=center] *,center,center *{text-align:center}[align=right],[align=right] *{text-align:right}[align=left],[align=left] *{text-align:left}\
p:has(>img:only-child){unicode-bidi:normal}\
.missing{color:#6b7079;font-style:italic}\
@media print{body{margin:0;padding:0;max-width:none;print-color-adjust:exact}}";

const DOCUMENT_PRINT: &str = "@page{margin:18mm 17mm;@bottom-center{content:counter(page);font:9pt 'Segoe UI',sans-serif;color:#7a7f88}}\
@media print{body{font-size:11pt;line-height:1.6}}";
/// Tables need the width more than they need large letters.
const SHEET_PRINT: &str = "@page{margin:10mm}@media print{body{font-size:11px}}";
/// Between the margins of [`DOCUMENT_PRINT`] on A4.
const TEXT_WIDTH_PT: f32 = 499.0;

fn document(title: &str, print: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html dir=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n\
         <style>{STYLE}{print}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
        direction(body),
        escape(title)
    )
}

/// The first letter decides, as `dir="auto"` does, but also for the order of table columns.
fn direction(body: &str) -> &'static str {
    let mut inside_tag = false;
    for c in body.chars() {
        match c {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if inside_tag || !c.is_alphabetic() => {}
            '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFC}' => return "rtl",
            _ => return "ltr",
        }
    }
    "ltr"
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Every line stays as it is: the letters are sized so that a full line fills the page.
pub fn from_text(title: &str, text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let aligned = lines.iter().filter(|line| has_columns(line)).count();
    let columns = aligned >= 3 && aligned * 6 >= lines.len();
    let mut lengths: Vec<usize> = lines.iter().map(|line| line.chars().count()).collect();
    lengths.sort_unstable();
    let full = lengths.get(lengths.len() * 98 / 100).copied().unwrap_or(0).max(1) as f32;
    let (class, size) = if columns {
        ("text columns", (TEXT_WIDTH_PT / (full * 0.55)).clamp(6.5, 11.0))
    } else if full > WRAPPED_LINE {
        // Each line is a whole paragraph, which wraps on its own.
        ("text", 11.5)
    } else {
        ("text", (TEXT_WIDTH_PT / (full * 0.54)).clamp(9.0, 12.5))
    };
    let mut body = String::new();
    for page in text.split('\u{c}') {
        let _ = writeln!(body, "<pre class=\"{class}\" style=\"font-size:{size:.1}pt\">{}</pre>", escape(page));
    }
    document(title, DOCUMENT_PRINT, &body)
}

/// The longest line that a program or a printed page, not a paragraph, ends.
const WRAPPED_LINE: f32 = 125.0;

/// Words lined up under each other need letters of one width.
fn has_columns(line: &str) -> bool {
    let line = line.trim();
    line.contains('\t') || line.contains("   ") || line.contains(['│', '┃', '║', '─'])
}

pub fn from_sheets(title: &str, sheets: &[SheetRows]) -> String {
    let mut body = String::new();
    for (name, rows) in sheets {
        if sheets.len() > 1 {
            let _ = writeln!(body, "<h2>{}</h2>", escape(name));
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(0);
        body.push_str("<table>\n");
        for (index, row) in rows.iter().enumerate() {
            let tag = if index == 0 { "th" } else { "td" };
            body.push_str(if index == 0 { "<thead><tr>" } else { "<tr>" });
            for column in 0..width {
                let text = escape(row.get(column).map_or("", String::as_str)).replace('\n', "<br>");
                let _ = write!(body, "<{tag}>{text}</{tag}>");
            }
            body.push_str(if index == 0 { "</tr></thead>\n" } else { "</tr>\n" });
        }
        body.push_str("</table>\n");
    }
    document(title, SHEET_PRINT, &body)
}

/// `folder` is where the file lies, for its pictures.
pub fn from_markdown(title: &str, text: &str, folder: &Path) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_GFM
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut pictures = Pictures { folder, left: MAX_PICTURE_BYTES };
    let mut events = Vec::new();
    let mut raw_block = String::new();
    let mut shown = Vec::new();
    for event in Parser::new_ext(text, options) {
        events.push(match event {
            // One tag may span several lines, and each line is an event of its own.
            Event::Html(raw) => {
                raw_block.push_str(&raw);
                continue;
            }
            Event::End(TagEnd::HtmlBlock) => {
                Event::Html(clean_html(&std::mem::take(&mut raw_block), &mut pictures).into())
            }
            Event::InlineHtml(raw) => Event::InlineHtml(clean_html(&raw, &mut pictures).into()),
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                let dest_url = if is_safe_link(&dest_url) { dest_url } else { "#".into() };
                Event::Start(Tag::Link { link_type, dest_url, title, id })
            }
            Event::Start(Tag::Image { link_type, dest_url, title, id }) => {
                let picture = pictures.embed(&dest_url);
                shown.push(picture.is_some());
                match picture {
                    Some(data) => {
                        Event::Start(Tag::Image { link_type, dest_url: data.into(), title, id })
                    }
                    None => Event::InlineHtml("<span class=\"missing\">".into()),
                }
            }
            Event::End(TagEnd::Image) if shown.pop() == Some(false) => {
                Event::InlineHtml("</span>".into())
            }
            other => other,
        });
    }
    let mut body = String::new();
    html::push_html(&mut body, events.into_iter());
    // Bullets and columns start on the side their own words start on. Words cannot match: their
    // `<` is escaped by now.
    for tag in ["<ul", "<ol", "<table", "<blockquote", "<div class=\"footnote-definition\""] {
        body = body.replace(tag, &format!("{tag} dir=\"auto\""));
    }
    // The author's own direction comes second in the tag, where a browser ignores it.
    let body = body.replace(" dir=\"auto\" dir=", " dir=");
    document(title, DOCUMENT_PRINT, &body)
}

const MAX_PICTURE_BYTES: u64 = 32 << 20;

struct Pictures<'a> {
    folder: &'a Path,
    left: u64,
}

impl Pictures<'_> {
    /// The picture as a `data:` address. Only files near the document: a stranger's file must not
    /// contact a server or collect pictures from elsewhere on the disk.
    fn embed(&mut self, address: &str) -> Option<String> {
        let kind = |bytes: &[u8]| match image::guess_format(bytes) {
            Ok(ImageFormat::Png) => Some("png"),
            Ok(ImageFormat::Jpeg) => Some("jpeg"),
            Ok(ImageFormat::Gif) => Some("gif"),
            Ok(ImageFormat::WebP) => Some("webp"),
            Ok(ImageFormat::Bmp) => Some("bmp"),
            _ => None,
        };
        if let Some(data) = address.strip_prefix("data:image/") {
            let inside = data.len() as u64;
            let (format, _) = data.split_once(";base64,")?;
            self.left = self.left.checked_sub(inside)?;
            return ["png", "jpeg", "jpg", "gif", "webp", "bmp"]
                .contains(&format)
                .then(|| address.to_owned());
        }
        let path = percent_decoded(address.split(['?', '#']).next()?)?;
        let relative = Path::new(&path);
        let plain = |part| matches!(part, Component::Normal(_) | Component::CurDir | Component::ParentDir);
        if path.is_empty() || !relative.components().all(plain) {
            return None;
        }
        let folder = self.folder.canonicalize().ok()?;
        let file = folder.join(relative.components().collect::<std::path::PathBuf>()).canonicalize().ok()?;
        // shortcut: one folder up, for `docs/a.md` beside `images/`; widen it if real files need more.
        if !file.starts_with(folder.parent().unwrap_or(&folder)) {
            return None;
        }
        let size = file.metadata().ok().filter(std::fs::Metadata::is_file)?.len();
        let left = self.left.checked_sub(size)?;
        let bytes = std::fs::read(&file).ok()?;
        let is_svg = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
        // A drawing shown as a picture runs no script and loads nothing.
        let kind = if is_svg { "svg+xml" } else { kind(&bytes)? };
        self.left = left;
        Some(format!("data:image/{kind};base64,{}", encode_base64_standard(&bytes)))
    }
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = tail.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        match code.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) if *first == b'%' => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            _ => {
                bytes.push(*first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).ok()
}

/// Tags that only shape text. Every other tag goes, and its words stay.
const SAFE_TAGS: [&str; 45] = [
    "a", "b", "blockquote", "br", "caption", "center", "code", "dd", "del", "details", "div", "dl",
    "dt", "em", "figcaption", "figure", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "i", "img", "ins",
    "kbd", "li", "mark", "ol", "p", "pre", "s", "small", "span", "strong", "sub", "summary", "sup",
    "table", "td", "th", "tr", "u", "ul",
];

/// Raw HTML written anew from the known tags and attributes only.
fn clean_html(raw: &str, pictures: &mut Pictures<'_>) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(at) = rest.find('<') {
        push_words(&mut out, &rest[..at]);
        rest = &rest[at..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let is_tag = rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c));
        let Some(end) = tag_end(rest).filter(|_| is_tag) else {
            out.push_str("&lt;");
            rest = &rest[1..];
            continue;
        };
        push_tag(&mut out, &rest[1..end], pictures);
        rest = &rest[end + 1..];
    }
    push_words(&mut out, rest);
    out
}

/// Entities such as `&amp;` are already written as a page needs them.
fn push_words(out: &mut String, words: &str) {
    out.push_str(&words.replace('>', "&gt;"));
}

/// Where the tag closes, past any `>` inside a quoted value.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in tag.char_indices() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => {}
            None if c == '>' => return Some(at),
            None if c == '"' || c == '\'' => quote = Some(c),
            None => {}
        }
    }
    None
}

fn push_tag(out: &mut String, tag: &str, pictures: &mut Pictures<'_>) {
    let (closing, tag) = tag.strip_prefix('/').map_or(("", tag), |tag| ("/", tag));
    let split = tag.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(tag.len());
    let name = tag[..split].to_ascii_lowercase();
    if !SAFE_TAGS.contains(&name.as_str()) {
        return;
    }
    if !closing.is_empty() {
        let _ = write!(out, "</{name}>");
        return;
    }
    let attributes = attributes(&tag[split..]);
    let value = |wanted: &str| attributes.iter().find(|(n, _)| n == wanted).map(|(_, v)| v.as_str());
    if name == "img" {
        let alt = escape(value("alt").unwrap_or_default());
        match value("src").and_then(|src| pictures.embed(src)) {
            Some(data) => {
                let _ = write!(out, "<img src=\"{}\" alt=\"{alt}\"", escape(&data));
            }
            None => {
                let _ = write!(out, "<span class=\"missing\">{alt}</span>");
                return;
            }
        }
    } else {
        let _ = write!(out, "<{name}");
    }
    for (attribute, value) in &attributes {
        let is_size = || {
            let digits = value.strip_suffix('%').or(value.strip_suffix("px")).unwrap_or(value);
            (1..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
        };
        let keep = match attribute.as_str() {
            "align" => ["left", "right", "center"].contains(&value.as_str()),
            "dir" => ["ltr", "rtl", "auto"].contains(&value.as_str()),
            "width" | "height" => name == "img" && is_size(),
            "colspan" | "rowspan" | "start" => is_size(),
            "href" => name == "a" && is_safe_link(value),
            _ => false,
        };
        if keep {
            let _ = write!(out, " {attribute}=\"{}\"", escape(value));
        }
    }
    if value("style").is_some_and(|style| style.contains("page-break") || style.contains("break-")) {
        out.push_str(" class=\"page-break\"");
    }
    // Paper cannot be clicked open.
    out.push_str(if name == "details" { " open>" } else { ">" });
}

fn attributes(mut rest: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return found;
        }
        let end = rest.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'');
            (value, rest) = match quote {
                Some(quote) => after[1..].split_once(quote).unwrap_or((&after[1..], "")),
                None => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
            };
        }
        found.push((name, value.replace("&quot;", "\"").replace("&amp;", "&")));
    }
}

/// Relative links and ordinary web links only: `javascript:` runs when it is clicked.
fn is_safe_link(url: &str) -> bool {
    match url.split_once(':') {
        Some((scheme, _)) if !scheme.contains(['/', '?', '#']) => {
            ["http", "https", "mailto"].contains(&scheme.to_ascii_lowercase().as_str())
        }
        _ => true,
    }
}
