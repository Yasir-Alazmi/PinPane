use std::path::Path;

use bytes::Bytes;
use serde::{Deserialize, Serialize};

use crate::error::DocResult;

/// Supported document formats across PinPane viewing and editing pipelines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    Pdf,
    Docx,
    Pptx,
    Xlsx,
    Xls,
    Ods,
    Csv,
    Doc,
    Ppt,
    Image,
    Markdown,
    PlainText,
}

impl DocumentFormat {
    /// Detect document format from a file path extension (case-insensitive).
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "pdf" => Some(Self::Pdf),
            "docx" => Some(Self::Docx),
            "pptx" => Some(Self::Pptx),
            "xlsx" | "xlsm" | "xlsb" => Some(Self::Xlsx),
            "xls" => Some(Self::Xls),
            "ods" => Some(Self::Ods),
            "csv" | "tsv" => Some(Self::Csv),
            "doc" => Some(Self::Doc),
            "ppt" => Some(Self::Ppt),
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => Some(Self::Image),
            "md" | "markdown" => Some(Self::Markdown),
            "txt" | "json" | "toml" | "yaml" | "yml" | "log" | "ini" | "conf" => {
                Some(Self::PlainText)
            }
            _ => None,
        }
    }

    /// Returns true if the format is an OOXML ZIP container.
    #[must_use]
    pub const fn is_ooxml_archive(self) -> bool {
        matches!(self, Self::Docx | Self::Pptx | Self::Xlsx)
    }
}

/// Physical page dimensions in PDF points (1 pt = 1/72 inch).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDimension {
    pub page_index: usize,
    pub width_pt: f32,
    pub height_pt: f32,
}

/// Metadata produced when opening a document tab.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMeta {
    pub id: String,
    pub path: String,
    pub title: String,
    pub format: DocumentFormat,
    pub page_count: usize,
    pub sheet_names: Vec<String>,
    pub is_rtl_hint: bool,
    pub file_size_bytes: u64,
    #[serde(default)]
    pub page_dimensions: Vec<PageDimension>,
}

/// Binary rendered page frame transferred via Zero-Base64 IPC / custom protocol.
#[derive(Debug, Clone)]
pub struct RenderedFrame {
    pub width: u32,
    pub height: u32,
    pub mime: String,
    pub data: Bytes,
}

/// Request parameters for rendering a page at a target scale and generation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderRequest {
    pub page_index: usize,
    pub scale: f32,
    pub generation: u64,
}

/// Windowed spreadsheet slice returned for virtualized 60fps UI tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetWindow {
    pub sheet_name: String,
    pub total_rows: usize,
    pub total_cols: usize,
    pub start_row: usize,
    pub rows: Vec<Vec<String>>,
    pub is_rtl_hint: bool,
}

/// Shared engine contract implemented by document backends.
pub trait DocumentEngine: Send + Sync {
    fn supports(&self, format: DocumentFormat) -> bool;
    fn inspect(&self, doc_id: &str, path: &Path) -> DocResult<DocumentMeta>;
}
