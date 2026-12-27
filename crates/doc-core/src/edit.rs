use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::atomic::FileFingerprint;

/// Fine-grained format classification so unsafe containers (`.xlsm`, `.xlsb`, `.doc`)
/// are never mutated blindly through coarse viewer `DocumentFormat` variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditSubFormat {
    Docx,
    Pptx,
    Doc,
    Ppt,
    Xlsx,
    Xlsm,
    Xlsb,
    Xls,
    Ods,
    Csv,
    Tsv,
    Png,
    Jpg,
    Webp,
    Bmp,
    Gif,
    Markdown,
    PlainText,
    Pdf,
}

impl EditSubFormat {
    /// Detect exact editable container sub-format from a path extension.
    #[must_use]
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "docx" => Some(Self::Docx),
            "pptx" => Some(Self::Pptx),
            "doc" => Some(Self::Doc),
            "ppt" => Some(Self::Ppt),
            "xlsx" => Some(Self::Xlsx),
            "xlsm" => Some(Self::Xlsm),
            "xlsb" => Some(Self::Xlsb),
            "xls" => Some(Self::Xls),
            "ods" => Some(Self::Ods),
            "csv" => Some(Self::Csv),
            "tsv" => Some(Self::Tsv),
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpg),
            "webp" => Some(Self::Webp),
            "bmp" => Some(Self::Bmp),
            "gif" => Some(Self::Gif),
            "md" | "markdown" => Some(Self::Markdown),
            "pdf" => Some(Self::Pdf),
            "txt" | "json" | "toml" | "yaml" | "yml" | "log" | "ini" | "conf" => {
                Some(Self::PlainText)
            }
            _ => None,
        }
    }

    /// Derive honest editing capabilities without invoking heavy document parsers.
    #[must_use]
    pub fn capabilities(self) -> EditCapabilities {
        let str_list = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        match self {
            Self::Markdown => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["md", "txt"]),
                warnings: Vec::new(),
            },
            Self::Pdf => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["pdf"]),
                warnings: Vec::new(),
            },
            Self::PlainText => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["txt", "json", "md"]),
                warnings: Vec::new(),
            },
            Self::Csv | Self::Tsv => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["csv", "tsv", "xlsx"]),
                warnings: Vec::new(),
            },
            Self::Xlsx => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["xlsx", "csv"]),
                warnings: Vec::new(),
            },
            Self::Xlsm => EditCapabilities {
                capability: EditCapability::ConvertOnly,
                sub_format: self,
                can_save_in_place: false,
                can_save_as: true,
                save_as_extensions: str_list(&["xlsx", "csv"]),
                warnings: str_list(&["xlsm_macros_read_only"]),
            },
            Self::Xlsb | Self::Xls | Self::Ods => EditCapabilities {
                capability: EditCapability::ConvertOnly,
                sub_format: self,
                can_save_in_place: false,
                can_save_as: true,
                save_as_extensions: str_list(&["xlsx", "csv"]),
                warnings: str_list(&["legacy_sheet_save_as_xlsx"]),
            },
            Self::Png | Self::Jpg | Self::Webp | Self::Bmp => EditCapabilities {
                capability: EditCapability::FullNative,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["png", "jpg", "webp", "bmp"]),
                warnings: if self == Self::Webp {
                    str_list(&["webp_lossless_size_note"])
                } else {
                    Vec::new()
                },
            },
            Self::Gif => EditCapabilities {
                capability: EditCapability::ConvertOnly,
                sub_format: self,
                can_save_in_place: false,
                can_save_as: true,
                save_as_extensions: str_list(&["png", "webp", "jpg"]),
                warnings: str_list(&["gif_flattens_to_static"]),
            },
            Self::Docx => EditCapabilities {
                capability: EditCapability::TargetedTextPatch,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["docx", "pdf", "md"]),
                warnings: str_list(&["ooxml_text_patch_preserves_layout"]),
            },
            Self::Pptx => EditCapabilities {
                capability: EditCapability::TargetedTextPatch,
                sub_format: self,
                can_save_in_place: true,
                can_save_as: true,
                save_as_extensions: str_list(&["pptx", "pdf"]),
                warnings: str_list(&["ooxml_text_patch_preserves_layout"]),
            },
            Self::Doc | Self::Ppt => EditCapabilities {
                capability: EditCapability::ConvertOnly,
                sub_format: self,
                can_save_in_place: false,
                can_save_as: true,
                save_as_extensions: str_list(&["md", "txt"]),
                warnings: str_list(&["legacy_office_export_text_only"]),
            },
        }
    }
}

/// Strategy tier indicating how a file format supports mutations safely.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditCapability {
    FullNative,
    TargetedTextPatch,
    ConvertOnly,
}

/// Capabilities metadata returned immediately when probing or entering Edit Mode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditCapabilities {
    pub capability: EditCapability,
    pub sub_format: EditSubFormat,
    pub can_save_in_place: bool,
    pub can_save_as: bool,
    pub save_as_extensions: Vec<String>,
    pub warnings: Vec<String>,
}

/// Lightweight per-tab Edit Mode state stored in `AppState` ONLY while Edit Mode is active.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditSessionMeta {
    pub doc_id: String,
    pub path: PathBuf,
    pub capabilities: EditCapabilities,
    pub baseline: FileFingerprint,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl EditSessionMeta {
    /// Check lightweight read-only safety hints (e.g. read-only attribute on disk).
    #[must_use]
    pub fn is_disk_read_only(path: &Path) -> bool {
        fs::metadata(path)
            .map(|m| m.permissions().readonly())
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_unsafe_excel_and_gif_subformats() {
        let xlsx = EditSubFormat::from_path(Path::new("budget.xlsx")).map(EditSubFormat::capabilities);
        assert_eq!(xlsx.as_ref().map(|c| c.can_save_in_place), Some(true));
        assert_eq!(xlsx.as_ref().map(|c| c.capability), Some(EditCapability::FullNative));

        let xlsm = EditSubFormat::from_path(Path::new("macro.xlsm")).map(EditSubFormat::capabilities);
        assert_eq!(xlsm.as_ref().map(|c| c.can_save_in_place), Some(false));
        assert_eq!(xlsm.as_ref().map(|c| c.capability), Some(EditCapability::ConvertOnly));

        let xlsb = EditSubFormat::from_path(Path::new("binary.xlsb")).map(EditSubFormat::capabilities);
        assert_eq!(xlsb.as_ref().map(|c| c.can_save_in_place), Some(false));

        let gif = EditSubFormat::from_path(Path::new("anim.gif")).map(EditSubFormat::capabilities);
        assert_eq!(gif.as_ref().map(|c| c.can_save_in_place), Some(false));

        let json = EditSubFormat::from_path(Path::new("config.json"));
        assert_eq!(json, Some(EditSubFormat::PlainText));

        assert_eq!(
            EditSubFormat::from_path(Path::new("a.pdf")),
            Some(EditSubFormat::Pdf)
        );
        assert_eq!(EditSubFormat::from_path(Path::new("a.zip")), None);
    }
}
