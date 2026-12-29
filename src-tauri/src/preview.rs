use std::fs::Metadata;
use std::path::Path;

use convert::{Kind, kind_of};
use doc_core::DocResult;
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::state::AppState;

const MAX_PREVIEW_IMAGE_BYTES: u64 = 60 * 1024 * 1024;
const MAX_PREVIEW_SHEET_BYTES: u64 = 5 * 1024 * 1024;
const PREVIEW_TEXT_BYTES: u64 = 64 * 1024;
const PREVIEW_ROWS: usize = 12;
const PREVIEW_COLUMNS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "text")]
pub enum Preview {
    None,
    /// The page loads it from `pinpane://…/`: `quick/<session id>` or `peek/<id>`.
    Image,
    Text(String),
    /// Needs the Office pack to run first, so it waits for a click.
    Office,
    Locked,
    /// Lives only in the cloud; reading it would start a download.
    Cloud,
}

/// Files kept online only (OneDrive and others) must not be downloaded for a mere preview.
#[cfg(windows)]
pub fn is_online_only(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(not(windows))]
pub const fn is_online_only(_: &Metadata) -> bool {
    false
}

/// What a file looks like: a picture as PNG, or its first lines. `run_office` may start the pack.
pub fn build(app: &AppHandle, path: &Path, width_px: u32, run_office: bool) -> (Preview, Vec<u8>) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (Preview::None, Vec::new());
    };
    if is_online_only(&meta) {
        return (Preview::Cloud, Vec::new());
    }
    let state = app.state::<AppState>();
    let size = meta.len();
    let text = |body: DocResult<String>| match body {
        Ok(body) if !body.trim().is_empty() => Preview::Text(body),
        _ => Preview::None,
    };
    let picture = |src: &Path| match convert::thumbnail(&state.pdf_actor, src, width_px) {
        Ok(png) => (Preview::Image, png),
        Err(err) if err.to_string().contains("PDF_PASSWORD_REQUIRED") => (Preview::Locked, Vec::new()),
        Err(_) => (Preview::None, Vec::new()),
    };
    match kind_of(path) {
        Some(Kind::Pdf | Kind::Audio | Kind::Video) => picture(path),
        Some(Kind::Image | Kind::Svg | Kind::Photo) if size <= MAX_PREVIEW_IMAGE_BYTES => {
            picture(path)
        }
        Some(Kind::Document) => {
            let cfg = state.office_convert_config();
            let pdf = if run_office {
                state.packs.office_pdf(path, &cfg, app).ok()
            } else {
                state.packs.cached_office_pdf(path, &cfg)
            };
            match pdf {
                Some(pdf) => picture(&pdf),
                None if !run_office && state.packs.office_ready() => (Preview::Office, Vec::new()),
                None => (Preview::None, Vec::new()),
            }
        }
        Some(Kind::Workbook | Kind::OldWorkbook | Kind::Table) if size <= MAX_PREVIEW_SHEET_BYTES => {
            let rows = engine_sheet::read_sheet_window(path, None, 0, PREVIEW_ROWS).map(|w| w.rows);
            let lines = rows.map(|rows| rows.iter().map(|r| r.join("  ")).collect::<Vec<_>>());
            (text(lines.map(|l| l.join("\n"))), Vec::new())
        }
        Some(Kind::Markdown | Kind::Text | Kind::Data) => (text(first_lines(path)), Vec::new()),
        _ => (Preview::None, Vec::new()),
    }
}

fn first_lines(path: &Path) -> DocResult<String> {
    use std::io::Read;
    let mut raw = Vec::new();
    std::fs::File::open(path)?.take(PREVIEW_TEXT_BYTES).read_to_end(&mut raw)?;
    // Cut at a line end: half a character at the end would make UTF-8 look like Windows-1256.
    if raw.len() as u64 == PREVIEW_TEXT_BYTES
        && let Some(end) = raw.iter().rposition(|b| *b == b'\n')
    {
        raw.truncate(end);
    }
    let text = engine_sheet::decode_csv_bytes(&raw);
    // Machine-made JSON is often one endless line.
    let short = |line: &str| line.chars().take(PREVIEW_COLUMNS).collect::<String>();
    Ok(text.lines().take(PREVIEW_ROWS).map(short).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_without_breaking_arabic() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane_quick_{}.txt", std::process::id()));
        std::fs::write(&path, "سطر عربي\n".repeat(20_000))?;
        let text = first_lines(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(text.lines().count(), PREVIEW_ROWS);
        assert!(text.lines().all(|l| l == "سطر عربي"));
        std::fs::write(&path, "س".repeat(20_000))?;
        let line = first_lines(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(line.chars().count(), PREVIEW_COLUMNS);
        Ok(())
    }
}
