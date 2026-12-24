//! Web pages made from text, Markdown and tables. Nothing in the source can become code.

use std::fmt::Write as _;

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, html};

use crate::SheetRows;

/// `plaintext` makes every paragraph and cell choose its own direction.
const STYLE: &str = "body{font:15px/1.7 'Segoe UI',Tahoma,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;color:#1b1d21;background:#fff}\
h1,h2,h3,h4,h5,h6,p,li,td,th,pre,blockquote{unicode-bidi:plaintext;text-align:start}\
pre{white-space:pre-wrap;overflow-wrap:anywhere;font-family:Consolas,'Segoe UI',monospace}\
.text{font-family:inherit}\
pre:not(.text){background:#f4f5f7;padding:.8rem;border-radius:6px}\
table{border-collapse:collapse;margin:1rem 0}\
td,th{border:1px solid #c9ccd3;padding:.3rem .6rem;vertical-align:top;overflow-wrap:anywhere}\
th{background:#eef0f3}tr{break-inside:avoid}img{max-width:100%}\
blockquote{border-inline-start:3px solid #c9ccd3;margin-inline:0;padding-inline-start:1rem}\
@media print{body{margin:0;padding:0;max-width:none;font-size:11px}}";

fn document(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html dir=\"{}\">\n<head>\n<meta charset=\"utf-8\">\n<title>{}</title>\n\
         <style>{STYLE}</style>\n</head>\n<body>\n{body}\n</body>\n</html>\n",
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

pub fn from_text(title: &str, text: &str) -> String {
    document(title, &format!("<pre class=\"text\">{}</pre>", escape(text)))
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
    document(title, &body)
}

pub fn from_markdown(title: &str, text: &str) -> String {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut inside_tag = false;
    let safe = Parser::new_ext(text, options).map(|event| match event {
        // Raw HTML loses its tags and keeps its words.
        Event::Html(raw) => {
            let mut words = String::new();
            for c in raw.chars() {
                match c {
                    '<' => inside_tag = true,
                    '>' if inside_tag => inside_tag = false,
                    _ if !inside_tag => words.push(c),
                    _ => {}
                }
            }
            Event::Text(words.into())
        }
        Event::InlineHtml(raw) if raw.to_ascii_lowercase().starts_with("<br") => Event::HardBreak,
        Event::InlineHtml(_) => Event::Text(CowStr::Borrowed("")),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
            let dest_url = if is_safe_link(&dest_url) { dest_url } else { "#".into() };
            Event::Start(Tag::Link { link_type, dest_url, title, id })
        }
        other => other,
    });
    let mut body = String::new();
    html::push_html(&mut body, safe);
    document(title, &body)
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
