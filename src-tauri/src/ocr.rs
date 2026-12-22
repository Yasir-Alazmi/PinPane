use engine_pdf::{PdfPageTextInspection, RenderedRgbaFrame};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrLanguageInfo {
    pub tag: String,
    pub display_name: String,
    pub native_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrCapabilities {
    pub available: bool,
    pub engine: String,
    pub languages: Vec<OcrLanguageInfo>,
    pub default_language: Option<String>,
}

#[cfg(target_os = "windows")]
mod imp {
    use engine_pdf::{
        PdfPageTextInspection, PdfTextBlock, RenderedRgbaFrame, sample_foreground_fg_hex,
        sample_perimeter_bg_hex, text_has_rtl,
    };
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    use super::{OcrCapabilities, OcrLanguageInfo};

    fn ensure_winrt_initialized() {
        // Ignore errors when the thread is already initialized in STA or MTA.
        #[allow(unsafe_code)]
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
    }

    pub fn get_ocr_capabilities() -> OcrCapabilities {
        ensure_winrt_initialized();

        let mut languages = Vec::new();
        if let Ok(list) = OcrEngine::AvailableRecognizerLanguages()
            && let Ok(count) = list.Size()
        {
            for idx in 0..count {
                if let Ok(lang) = list.GetAt(idx) {
                    let tag = lang
                        .LanguageTag()
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    if tag.is_empty() {
                        continue;
                    }
                    let display_name = lang
                        .DisplayName()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|_| tag.clone());
                    let native_name = lang
                        .NativeName()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|_| display_name.clone());
                    languages.push(OcrLanguageInfo {
                        tag,
                        display_name,
                        native_name,
                    });
                }
            }
        }

        let default_language = languages
            .iter()
            .find(|l| l.tag.eq_ignore_ascii_case("ar-SA"))
            .or_else(|| {
                languages
                    .iter()
                    .find(|l| l.tag.to_ascii_lowercase().starts_with("ar"))
            })
            .or_else(|| languages.iter().find(|l| l.tag.eq_ignore_ascii_case("en-US")))
            .or_else(|| {
                languages
                    .iter()
                    .find(|l| l.tag.to_ascii_lowercase().starts_with("en"))
            })
            .or_else(|| languages.first())
            .map(|l| l.tag.clone());

        OcrCapabilities {
            available: !languages.is_empty(),
            engine: "windows-winrt".to_owned(),
            languages,
            default_language,
        }
    }

    fn create_engine(language_tag: Option<&str>) -> Result<OcrEngine, String> {
        if let Some(tag) = language_tag.map(str::trim).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("auto")) {
            let h = HSTRING::from(tag);
            let lang = Language::CreateLanguage(&h)
                .map_err(|e| format!("Invalid OCR language tag '{tag}': {e}"))?;
            return OcrEngine::TryCreateFromLanguage(&lang).map_err(|e| {
                format!("Windows OCR language '{tag}' is not installed on this device: {e}")
            });
        }

        // Auto mode: prefer Arabic recognizer when installed (recognizes both Arabic + English/digits),
        // then fall back to user profile languages or first available language.
        let caps = get_ocr_capabilities();
        if let Some(ref def_tag) = caps.default_language
            && let Ok(lang) = Language::CreateLanguage(&HSTRING::from(def_tag.as_str()))
            && let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang)
        {
            return Ok(engine);
        }

        OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
            format!("No Windows OCR language pack available. Install an OCR language in Windows Settings: {e}")
        })
    }

    pub fn recognize_rgba_page(
        frame: &RenderedRgbaFrame,
        page_index: usize,
        language_tag: Option<&str>,
    ) -> Result<PdfPageTextInspection, String> {
        ensure_winrt_initialized();

        if frame.width == 0 || frame.height == 0 {
            return Err("Cannot run OCR on an empty rendered page".to_owned());
        }
        let expected_len = usize::try_from(frame.width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(frame.height).unwrap_or(0))
            .saturating_mul(4);
        if frame.rgba.len() < expected_len {
            return Err("Rendered RGBA frame buffer is shorter than expected".to_owned());
        }

        let engine = create_engine(language_tag)?;

        // Convert RGBA -> BGRA for universal Windows 10 & 11 SoftwareBitmap compatibility.
        let mut bgra = Vec::with_capacity(expected_len);
        for px in frame.rgba[..expected_len].as_chunks::<4>().0 {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(px[3]);
        }

        let writer = DataWriter::new().map_err(|e| format!("WinRT DataWriter failed: {e}"))?;
        writer
            .WriteBytes(&bgra)
            .map_err(|e| format!("WinRT DataWriter::WriteBytes failed: {e}"))?;
        let buffer = writer
            .DetachBuffer()
            .map_err(|e| format!("WinRT DataWriter::DetachBuffer failed: {e}"))?;

        let width_i32 = i32::try_from(frame.width).map_err(|_| "Image width overflow".to_owned())?;
        let height_i32 =
            i32::try_from(frame.height).map_err(|_| "Image height overflow".to_owned())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &buffer,
            BitmapPixelFormat::Bgra8,
            width_i32,
            height_i32,
        )
        .map_err(|e| format!("WinRT SoftwareBitmap creation failed: {e}"))?;

        let op = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("Windows OCR RecognizeAsync failed: {e}"))?;
        let result = op
            .join()
            .map_err(|e| format!("Windows OCR recognition failed: {e}"))?;

        let lines = result
            .Lines()
            .map_err(|e| format!("Failed reading OCR lines: {e}"))?;
        let line_count = lines.Size().unwrap_or(0);

        let img_w = f64::from(frame.width).max(1.0);
        let img_h = f64::from(frame.height).max(1.0);
        let mut blocks = Vec::new();

        for idx in 0..line_count {
            let Ok(line) = lines.GetAt(idx) else {
                continue;
            };
            let raw_text = line.Text().map(|s| s.to_string()).unwrap_or_default();
            let text = raw_text.trim().to_owned();
            if text.is_empty() {
                continue;
            }

            let Ok(words) = line.Words() else {
                continue;
            };
            let word_count = words.Size().unwrap_or(0);
            if word_count == 0 {
                continue;
            }

            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for w_idx in 0..word_count {
                if let Ok(word) = words.GetAt(w_idx)
                    && let Ok(rect) = word.BoundingRect()
                {
                    let x0 = f64::from(rect.X);
                    let y0 = f64::from(rect.Y);
                    let x1 = x0 + f64::from(rect.Width).max(1.0);
                    let y1 = y0 + f64::from(rect.Height).max(1.0);
                    min_x = min_x.min(x0);
                    min_y = min_y.min(y0);
                    max_x = max_x.max(x1);
                    max_y = max_y.max(y1);
                }
            }

            if !min_x.is_finite() || !min_y.is_finite() || max_x <= min_x || max_y <= min_y {
                continue;
            }

            let nx = (min_x / img_w).clamp(0.0, 0.995);
            let ny = (min_y / img_h).clamp(0.0, 0.995);
            let nw = ((max_x - min_x) / img_w).clamp(0.005, 1.0 - nx);
            let nh = ((max_y - min_y) / img_h).clamp(0.005, 1.0 - ny);
            let norm_rect = [nx, ny, nw, nh];

            let bg_color = sample_perimeter_bg_hex(&frame.rgba, frame.width, frame.height, norm_rect);
            let color =
                sample_foreground_fg_hex(&frame.rgba, frame.width, frame.height, norm_rect, &bg_color);
            let is_rtl = text_has_rtl(&text);
            let font_size_pt = (nh * frame.page_height_pt * 0.78).clamp(7.0, 72.0);

            let pdf_x0 = nx * frame.page_width_pt;
            let pdf_x1 = (nx + nw) * frame.page_width_pt;
            let pdf_y1 = frame.page_height_pt * (1.0 - ny);
            let pdf_y0 = frame.page_height_pt * (1.0 - (ny + nh));
            let baseline_y_pt = pdf_y0 + (pdf_y1 - pdf_y0) * 0.22;
            let fam = if is_rtl {
                "IBM Plex Sans Arabic".to_owned()
            } else {
                "Segoe UI".to_owned()
            };

            blocks.push(PdfTextBlock {
                id: format!("ocr-p{page_index}-{idx}"),
                page_index,
                source: "ocr".to_owned(),
                text,
                rect: norm_rect,
                font_size_pt,
                orig_font_name: fam.clone(),
                font_family: fam,
                bold: false,
                italic: false,
                color,
                bg_color,
                is_rtl,
                object_indices: Vec::new(),
                needs_background_patch: true,
                pdf_rect: [pdf_x0, pdf_y0, pdf_x1, pdf_y1],
                baseline_y_pt,
                origin_x_pt: pdf_x0,
                right_x_pt: pdf_x1,
                angle_deg: 0.0,
            });
        }

        Ok(PdfPageTextInspection {
            page_index,
            page_width_pt: frame.page_width_pt,
            page_height_pt: frame.page_height_pt,
            is_scanned_hint: false,
            blocks,
        })
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use engine_pdf::{PdfPageTextInspection, RenderedRgbaFrame};

    use super::OcrCapabilities;

    pub fn get_ocr_capabilities() -> OcrCapabilities {
        OcrCapabilities {
            available: false,
            engine: "none".to_owned(),
            languages: Vec::new(),
            default_language: None,
        }
    }

    pub fn recognize_rgba_page(
        _frame: &RenderedRgbaFrame,
        _page_index: usize,
        _language_tag: Option<&str>,
    ) -> Result<PdfPageTextInspection, String> {
        Err("Native OS OCR is currently available on Windows 10/11. Cross-platform OCR pack is planned in v0.5.1.".to_owned())
    }
}

pub fn get_ocr_capabilities() -> OcrCapabilities {
    imp::get_ocr_capabilities()
}

pub fn recognize_rgba_page(
    frame: &RenderedRgbaFrame,
    page_index: usize,
    language_tag: Option<&str>,
) -> Result<PdfPageTextInspection, String> {
    imp::recognize_rgba_page(frame, page_index, language_tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_capabilities_and_blank_page_do_not_panic() {
        let caps = get_ocr_capabilities();
        #[cfg(target_os = "windows")]
        {
            assert_eq!(caps.engine, "windows-winrt");
            if caps.available {
                let frame = RenderedRgbaFrame {
                    width: 64,
                    height: 32,
                    page_width_pt: 595.0,
                    page_height_pt: 842.0,
                    rgba: vec![255u8; 64 * 32 * 4],
                };
                let res = recognize_rgba_page(&frame, 0, None);
                assert!(res.is_ok(), "OCR on blank white page should succeed: {res:?}");
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert!(!caps.available);
        }
    }
}
