use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use doc_core::{
    AtomicFileWriter, DocumentFormat, DocumentMeta, EditSessionMeta, EditSubFormat, FileFingerprint,
};
use engine_pdf::{
    PdfDocumentDiffSummary, PdfFormFieldInfo, PdfPageAnnotationInspection, PdfPageDiffResult,
    PdfPageTextInspection, PdfRedactionEdit, PdfTextMatchHit,
};
use pack_sdk::{
    PdfAnnotRemoval, PdfAnnotation, PdfAnnotationKind, PdfApplyStatus, PdfCompressPreset,
    PdfEditPlan, PdfFormFieldUpdate, PdfHeaderFooterSpec, PdfPageOp, PdfSearchableOcrLine,
    PdfTextReplacement, PdfWatermarkSpec,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::ocr::OcrCapabilities;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePdfResult {
    pub status: PdfApplyStatus,
    pub file_size_bytes: Option<u64>,
    pub page_count: Option<usize>,
    pub meta: Option<DocumentMeta>,
    pub session: Option<EditSessionMeta>,
    pub backup_created: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAsPdfResult {
    pub saved_path: String,
    pub file_size_bytes: u64,
    pub page_count: usize,
    pub rebound: bool,
    pub meta: Option<DocumentMeta>,
    pub session: Option<EditSessionMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExtractResult {
    pub saved_path: String,
    pub file_size_bytes: u64,
    pub page_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfSplitResult {
    pub created_paths: Vec<String>,
    pub part_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfExportImagesResult {
    pub created_paths: Vec<String>,
    pub exported_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfCompressCommandResult {
    pub saved_path: String,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub saved_bytes: u64,
    pub recompressed_images: usize,
    pub in_place: bool,
    pub meta: Option<DocumentMeta>,
    pub session: Option<EditSessionMeta>,
}

/// Inspect existing digital PDF text blocks (baseline, exact PDF rects, fonts, colors, background,
/// scanned hint) on a single page via Core's bundled PDFium actor.
#[tauri::command]
pub async fn inspect_pdf_page_text(
    doc_id: String,
    page_index: usize,
    state: State<'_, AppState>,
) -> Result<PdfPageTextInspection, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("inspect_pdf_page_text only supports native PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.inspect_page_text_blocks(doc_id, page_index)
    })
    .await
    .map_err(|e| format!("PDF text inspection task failed: {e}"))?
    .map_err(|e| e.to_string())
}

/// Report native OS OCR availability and installed recognition languages (e.g. `ar-SA`, `en-US`).
#[tauri::command]
pub async fn get_ocr_capabilities() -> Result<OcrCapabilities, String> {
    tauri::async_runtime::spawn_blocking(crate::ocr::get_ocr_capabilities)
        .await
        .map_err(|e| format!("OCR capability probe failed: {e}"))
}

/// Run native OS OCR on a single rendered PDF page and return editable `PdfTextBlock`s.
#[tauri::command]
pub async fn ocr_pdf_page(
    doc_id: String,
    page_index: usize,
    language_tag: Option<String>,
    state: State<'_, AppState>,
) -> Result<PdfPageTextInspection, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("ocr_pdf_page only supports native PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    let frame = tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.render_page_rgba(doc_id, page_index, 1920)
    })
    .await
    .map_err(|e| format!("PDF RGBA render task failed: {e}"))?
    .map_err(|e| e.to_string())?;

    tauri::async_runtime::spawn_blocking(move || {
        crate::ocr::recognize_rgba_page(&frame, page_index, language_tag.as_deref())
    })
    .await
    .map_err(|e| format!("OCR execution task failed: {e}"))?
}

/// Inspect existing PDF `/Annots` on a single page (used for Read-Mode Sticky Note popovers
/// and Edit-Mode annotation round-trip editing/deletion).
#[tauri::command]
pub async fn inspect_pdf_page_annotations(
    doc_id: String,
    page_index: usize,
    state: State<'_, AppState>,
) -> Result<PdfPageAnnotationInspection, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("inspect_pdf_page_annotations only supports native PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.inspect_page_annotations(doc_id, page_index)
    })
    .await
    .map_err(|e| format!("PDF annotation inspection task failed: {e}"))?
    .map_err(|e| e.to_string())
}

/// Inspect interactive AcroForm fields across all pages of a PDF document.
#[tauri::command]
pub async fn inspect_pdf_forms(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<PdfFormFieldInfo>, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("inspect_pdf_forms only supports native PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || pdf_actor.inspect_document_forms(doc_id))
        .await
        .map_err(|e| format!("PDF form inspection task failed: {e}"))?
        .map_err(|e| e.to_string())
}

/// Find all exact text occurrences across all PDF pages with normalized rects (Search & Redact All).
#[tauri::command]
pub async fn find_pdf_text_occurrences(
    doc_id: String,
    query: String,
    case_sensitive: bool,
    whole_word: bool,
    state: State<'_, AppState>,
) -> Result<Vec<PdfTextMatchHit>, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("find_pdf_text_occurrences only supports native PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.find_text_occurrences(doc_id, query, case_sensitive, whole_word)
    })
    .await
    .map_err(|e| format!("PDF text occurrence search task failed: {e}"))?
    .map_err(|e| e.to_string())
}

fn redaction_edit_to_replacement(ed: PdfRedactionEdit, final_page_index: usize) -> PdfTextReplacement {
    PdfTextReplacement {
        id: ed.id,
        page_index: final_page_index,
        orig_page_index: ed.page_index,
        orig_rect: ed.orig_rect,
        new_rect: ed.new_rect,
        remove_object_indices: Vec::new(),
        paint_cover: false,
        cover_color: "#ffffff".to_owned(),
        new_text: ed.new_text,
        rendered_png_base64: None,
        font_size_pt: Some(ed.font_size_pt),
        orig_pdf_rect: Some(ed.orig_pdf_rect),
        baseline_y_pt: Some(ed.baseline_y_pt),
        origin_x_pt: Some(ed.origin_x_pt),
        right_x_pt: Some(ed.right_x_pt),
        orig_font_name: Some(ed.orig_font_name),
        font_family: Some(ed.font_family),
        bold: Some(ed.bold),
        italic: Some(ed.italic),
        underline: Some(false),
        strikethrough: Some(false),
        color: Some(ed.color),
        fill_color: None,
        align: Some(if ed.is_rtl { "right" } else { "left" }.to_owned()),
        direction: Some(if ed.is_rtl { "rtl" } else { "ltr" }.to_owned()),
        line_height: Some(1.25),
        opacity: Some(1.0),
        moved_or_resized: Some(false),
    }
}

async fn append_redaction_survivors(
    doc_id: &str,
    annotations: &[PdfAnnotation],
    text_replacements: &mut Vec<PdfTextReplacement>,
    pdf_actor: engine_pdf::PdfActorHandle,
) {
    let mut redacts_by_orig_page: HashMap<usize, Vec<[f64; 4]>> = HashMap::new();
    let mut orig_to_final: HashMap<usize, usize> = HashMap::new();
    for ann in annotations {
        if ann.kind == PdfAnnotationKind::Redact
            && let Some(rect) = ann.rect
        {
            let orig_idx = ann.orig_page_index.unwrap_or(ann.page_index);
            redacts_by_orig_page.entry(orig_idx).or_default().push(rect);
            orig_to_final.insert(orig_idx, ann.page_index);
        }
    }
    if redacts_by_orig_page.is_empty() {
        return;
    }
    let doc_id_owned = doc_id.to_owned();
    if let Ok(Ok(planned)) = tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.plan_redaction_survivors(doc_id_owned, redacts_by_orig_page)
    })
    .await
    {
        for ed in planned {
            let final_idx = *orig_to_final.get(&ed.page_index).unwrap_or(&ed.page_index);
            text_replacements.push(redaction_edit_to_replacement(ed, final_idx));
        }
    }
}

/// Apply PDF page ops, surgical gradient-preserving vector text replacements, OCR searchable
/// layers & annotations in-place via the isolated `pinpane-pack-pdf` sidecar.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_pdf_edits(
    doc_id: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
    remove_annot_indices: Option<Vec<PdfAnnotRemoval>>,
    text_replacements: Option<Vec<PdfTextReplacement>>,
    ocr_text_layers: Option<Vec<PdfSearchableOcrLine>>,
    form_field_updates: Option<Vec<PdfFormFieldUpdate>>,
    flatten_forms: Option<bool>,
    watermark: Option<PdfWatermarkSpec>,
    header_footer: Option<PdfHeaderFooterSpec>,
    force_overwrite: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SavePdfResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("save_pdf_edits only supports native PDF documents".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let path = entry.original_path.clone();
    let baseline_opt = state
        .edit_sessions
        .read()
        .ok()
        .and_then(|guard| guard.get(&doc_id).map(|s| s.baseline.clone()));
    let settings = state.read_settings().map_err(|e| e.to_string())?;

    let mut compiled_replacements = text_replacements.unwrap_or_default();
    append_redaction_survivors(
        &doc_id,
        &annotations,
        &mut compiled_replacements,
        state.pdf_actor.clone(),
    )
    .await;

    let plan = PdfEditPlan {
        source_path: path.clone(),
        target_path: path.clone(),
        page_ops,
        annotations,
        remove_annot_indices: remove_annot_indices.unwrap_or_default(),
        text_replacements: compiled_replacements,
        ocr_text_layers: ocr_text_layers.unwrap_or_default(),
        form_field_updates: form_field_updates.unwrap_or_default(),
        flatten_forms: flatten_forms.unwrap_or(false),
        watermark,
        header_footer,
        source_password: entry.pdf_password.clone(),
        expected_baseline: baseline_opt,
        create_backup: settings.edit_create_backup,
        backup_policy: settings.edit_backup_policy,
        force_overwrite,
    };

    // Release PDFium's handle on Windows so AtomicFileWriter rename never hits a file lock.
    state.pdf_actor.close_document(doc_id.clone());

    let packs = Arc::clone(&state.packs);
    let app_clone = app.clone();
    let apply_res = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_apply_edits(plan, Some(&app_clone))
    })
    .await
    .map_err(|e| format!("PDF edit task failed: {e}"))?;

    let applied = match apply_res {
        Ok(res) => res,
        Err(err) => {
            let _ = state
                .pdf_actor
                .reload_document_with_password(doc_id, path, entry.pdf_password.clone());
            return Err(err);
        }
    };

    if applied.status != PdfApplyStatus::Saved {
        let _ = state
            .pdf_actor
            .reload_document_with_password(doc_id, path, entry.pdf_password.clone());
        return Ok(SavePdfResult {
            status: applied.status,
            file_size_bytes: applied.file_size_bytes,
            page_count: applied.page_count,
            meta: None,
            session: None,
            backup_created: false,
            detail: applied.detail,
        });
    }

    let pdf_actor = state.pdf_actor.clone();
    let reload_id = doc_id.clone();
    let reload_path = path.clone();
    let reload_pw = entry.pdf_password.clone();
    let reloaded = tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.reload_document_with_password(reload_id, reload_path, reload_pw)
    })
    .await
    .map_err(|e| format!("PDF reload task failed: {e}"))?
    .map_err(|e| e.to_string())?;

    let baseline = match applied.baseline {
        Some(fp) => fp,
        None => FileFingerprint::capture(&path).map_err(|e| e.to_string())?,
    };
    let page_count = reloaded.page_count;
    let file_size_bytes = reloaded.file_size_bytes;

    let (meta, session) = state
        .update_pdf_entry_after_save(&doc_id, reloaded, baseline)
        .map_err(|e| e.to_string())?;

    Ok(SavePdfResult {
        status: PdfApplyStatus::Saved,
        file_size_bytes: Some(file_size_bytes),
        page_count: Some(page_count),
        meta: Some(meta),
        session,
        backup_created: applied.backup_created,
        detail: None,
    })
}

/// Apply PDF page ops, vector text replacements, OCR searchable layers & annotations to a new path.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_pdf_edits_as(
    doc_id: String,
    target_path: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
    remove_annot_indices: Option<Vec<PdfAnnotRemoval>>,
    text_replacements: Option<Vec<PdfTextReplacement>>,
    ocr_text_layers: Option<Vec<PdfSearchableOcrLine>>,
    form_field_updates: Option<Vec<PdfFormFieldUpdate>>,
    flatten_forms: Option<bool>,
    watermark: Option<PdfWatermarkSpec>,
    header_footer: Option<PdfHeaderFooterSpec>,
    rebind_tab: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SaveAsPdfResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("save_pdf_edits_as only supports native PDF documents".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let target_buf = PathBuf::from(&target_path);
    if DocumentFormat::from_path(&target_buf) != Some(DocumentFormat::Pdf) {
        return Err(format!(
            "Target Save As file must have a .pdf extension: {target_path}"
        ));
    }
    if rebind_tab
        && let Some(existing) = state.find_entry_by_path(&target_buf)
        && existing.meta.id != doc_id
    {
        return Err("Target PDF is already open in another tab".to_owned());
    }

    let mut compiled_replacements = text_replacements.unwrap_or_default();
    append_redaction_survivors(
        &doc_id,
        &annotations,
        &mut compiled_replacements,
        state.pdf_actor.clone(),
    )
    .await;

    let same_target = target_buf == entry.original_path;
    if same_target {
        state.pdf_actor.close_document(doc_id.clone());
    }

    let plan = PdfEditPlan {
        source_path: entry.original_path.clone(),
        target_path: target_buf.clone(),
        page_ops,
        annotations,
        remove_annot_indices: remove_annot_indices.unwrap_or_default(),
        text_replacements: compiled_replacements,
        ocr_text_layers: ocr_text_layers.unwrap_or_default(),
        form_field_updates: form_field_updates.unwrap_or_default(),
        flatten_forms: flatten_forms.unwrap_or(false),
        watermark,
        header_footer,
        source_password: entry.pdf_password.clone(),
        expected_baseline: None,
        create_backup: false,
        backup_policy: "disabled".to_owned(),
        force_overwrite: true,
    };

    let packs = Arc::clone(&state.packs);
    let app_clone = app.clone();
    let applied = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_apply_edits(plan, Some(&app_clone))
    })
    .await
    .map_err(|e| format!("PDF Save As task failed: {e}"))??;

    if applied.status != PdfApplyStatus::Saved {
        if same_target {
            let _ = state
                .pdf_actor
                .reload_document(doc_id, entry.original_path.clone());
        }
        return Err(applied
            .detail
            .unwrap_or_else(|| "Failed saving PDF copy".to_owned()));
    }

    let file_size_bytes = applied.file_size_bytes.unwrap_or(0);
    let page_count = applied.page_count.unwrap_or(entry.meta.page_count);

    if rebind_tab {
        let pdf_actor = state.pdf_actor.clone();
        let reload_id = doc_id.clone();
        let reload_path = target_buf.clone();
        let reloaded = tauri::async_runtime::spawn_blocking(move || {
            pdf_actor.reload_document(reload_id, reload_path)
        })
        .await
        .map_err(|e| format!("PDF reload task failed: {e}"))?
        .map_err(|e| e.to_string())?;

        let baseline = match applied.baseline {
            Some(fp) => fp,
            None => FileFingerprint::capture(&target_buf).map_err(|e| e.to_string())?,
        };
        let mut new_caps = EditSubFormat::Pdf.capabilities();
        if EditSessionMeta::is_disk_read_only(&target_buf) {
            new_caps.can_save_in_place = false;
            new_caps.warnings.push("file_read_only_on_disk".to_owned());
        }
        let reloaded_pages = reloaded.page_count;
        let reloaded_size = reloaded.file_size_bytes;

        let (meta, session) = state
            .rebind_pdf_entry_path(&doc_id, &target_buf, reloaded, new_caps, baseline)
            .map_err(|e| e.to_string())?;

        Ok(SaveAsPdfResult {
            saved_path: meta.path.clone(),
            file_size_bytes: reloaded_size,
            page_count: reloaded_pages,
            rebound: true,
            meta: Some(meta),
            session: Some(session),
        })
    } else {
        if same_target {
            let _ = state
                .pdf_actor
                .reload_document(doc_id, entry.original_path.clone());
        }
        Ok(SaveAsPdfResult {
            saved_path: target_buf.to_string_lossy().into_owned(),
            file_size_bytes,
            page_count,
            rebound: false,
            meta: None,
            session: None,
        })
    }
}

/// Extract selected 0-based pages from an open PDF into a new standalone PDF file.
#[tauri::command]
pub async fn extract_pdf_pages(
    doc_id: String,
    target_path: String,
    page_indices: Vec<usize>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PdfExtractResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("extract_pdf_pages only supports native PDF documents".to_owned());
    }
    if page_indices.is_empty() {
        return Err("Select at least one page to extract".to_owned());
    }
    let target_buf = PathBuf::from(&target_path);
    if DocumentFormat::from_path(&target_buf) != Some(DocumentFormat::Pdf) {
        return Err(format!(
            "Extracted file must have a .pdf extension: {target_path}"
        ));
    }
    if target_buf == entry.original_path {
        return Err("Choose a new output file path different from the open PDF".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let source_path = entry.original_path.clone();
    let source_pw = entry.pdf_password.clone();
    let packs = Arc::clone(&state.packs);
    let app_clone = app.clone();
    let target_for_rpc = target_buf.clone();
    let applied = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_extract_pages(
            source_path,
            target_for_rpc,
            page_indices,
            source_pw,
            Some(&app_clone),
        )
    })
    .await
    .map_err(|e| format!("PDF extract task failed: {e}"))??;

    if applied.status != PdfApplyStatus::Saved {
        return Err(applied
            .detail
            .unwrap_or_else(|| "Failed extracting PDF pages".to_owned()));
    }

    Ok(PdfExtractResult {
        saved_path: target_buf.to_string_lossy().into_owned(),
        file_size_bytes: applied.file_size_bytes.unwrap_or(0),
        page_count: applied.page_count.unwrap_or(0),
    })
}

fn sanitize_split_base_name(raw: &str) -> String {
    let stripped = raw.trim().strip_suffix(".pdf").or_else(|| raw.trim().strip_suffix(".PDF")).unwrap_or(raw.trim());
    let cleaned: String = stripped
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !c.is_control())
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "document".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Split an open PDF into multiple standalone PDF files inside `output_dir`.
#[tauri::command]
pub async fn split_pdf_pages(
    doc_id: String,
    output_dir: String,
    base_name: String,
    ranges: Vec<Vec<usize>>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PdfSplitResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("split_pdf_pages only supports native PDF documents".to_owned());
    }
    if ranges.is_empty() || ranges.iter().any(Vec::is_empty) {
        return Err("Provide at least one non-empty page range to split".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let out_dir_buf = PathBuf::from(&output_dir);
    std::fs::create_dir_all(&out_dir_buf)
        .map_err(|e| format!("Failed creating output folder '{}': {e}", out_dir_buf.display()))?;

    let safe_base = sanitize_split_base_name(&base_name);
    let source_path = entry.original_path.clone();
    let mut planned_targets: Vec<(PathBuf, Vec<usize>)> = Vec::with_capacity(ranges.len());
    for (idx, pages) in ranges.into_iter().enumerate() {
        let part_path = out_dir_buf.join(format!("{safe_base}_part{:02}.pdf", idx + 1));
        if part_path == source_path {
            return Err("Split output path conflicts with the currently open source PDF".to_owned());
        }
        planned_targets.push((part_path, pages));
    }

    let packs = Arc::clone(&state.packs);
    let source_pw = entry.pdf_password.clone();
    let app_clone = app.clone();
    let created_paths = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>, String> {
        let mut created = Vec::with_capacity(planned_targets.len());
        for (target_path, page_indices) in planned_targets {
            let applied = packs.pdf_extract_pages(
                source_path.clone(),
                target_path.clone(),
                page_indices,
                source_pw.clone(),
                Some(&app_clone),
            )?;
            if applied.status != PdfApplyStatus::Saved {
                return Err(applied
                    .detail
                    .unwrap_or_else(|| "Failed writing split PDF part".to_owned()));
            }
            created.push(target_path.to_string_lossy().into_owned());
        }
        Ok(created)
    })
    .await
    .map_err(|e| format!("PDF split task failed: {e}"))??;

    let part_count = created_paths.len();
    Ok(PdfSplitResult {
        created_paths,
        part_count,
    })
}

/// Export selected 0-based PDF pages to crisp PNG or JPEG images at `dpi` (150/300 DPI).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn export_pdf_pages_as_images(
    doc_id: String,
    output_dir: String,
    base_name: String,
    page_indices: Vec<usize>,
    format: String,
    dpi: u16,
    jpeg_quality: Option<u8>,
    state: State<'_, AppState>,
) -> Result<PdfExportImagesResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("export_pdf_pages_as_images only supports native PDF documents".to_owned());
    }
    if page_indices.is_empty() {
        return Err("Select at least one page to export".to_owned());
    }
    let out_dir_buf = PathBuf::from(&output_dir);
    std::fs::create_dir_all(&out_dir_buf)
        .map_err(|e| format!("Failed creating output folder '{}': {e}", out_dir_buf.display()))?;

    let safe_base = sanitize_split_base_name(&base_name);
    let is_jpeg = format.eq_ignore_ascii_case("jpeg") || format.eq_ignore_ascii_case("jpg");
    let ext = if is_jpeg { "jpg" } else { "png" };
    let fmt_norm = if is_jpeg { "jpeg" } else { "png" }.to_owned();
    let quality = jpeg_quality.unwrap_or(88).clamp(60, 100);
    let pdf_actor = state.pdf_actor.clone();

    let created_paths = tauri::async_runtime::spawn_blocking(move || -> Result<Vec<String>, String> {
        let mut created = Vec::with_capacity(page_indices.len());
        for page_idx in page_indices {
            let bytes = pdf_actor
                .export_page_image(doc_id.clone(), page_idx, dpi, fmt_norm.clone(), quality)
                .map_err(|e| e.to_string())?;
            let out_path = out_dir_buf.join(format!("{safe_base}_page_{:03}.{ext}", page_idx + 1));
            AtomicFileWriter::write_atomic(&out_path, &bytes, false).map_err(|e| e.to_string())?;
            created.push(out_path.to_string_lossy().into_owned());
        }
        Ok(created)
    })
    .await
    .map_err(|e| format!("PDF image export task failed: {e}"))??;

    let exported_count = created_paths.len();
    Ok(PdfExportImagesResult {
        created_paths,
        exported_count,
    })
}

/// Compress and optimize a PDF either in-place (`target_path = None`) or to a new copy.
#[tauri::command]
pub async fn compress_pdf_document(
    doc_id: String,
    target_path: Option<String>,
    preset: PdfCompressPreset,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PdfCompressCommandResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("compress_pdf_document only supports native PDF documents".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let source_path = entry.original_path.clone();
    let target_buf = match target_path {
        Some(ref p) if !p.trim().is_empty() => {
            let tb = PathBuf::from(p);
            if DocumentFormat::from_path(&tb) != Some(DocumentFormat::Pdf) {
                return Err(format!("Target file must have a .pdf extension: {p}"));
            }
            tb
        }
        _ => source_path.clone(),
    };
    let in_place = target_buf == source_path;
    if in_place {
        state.pdf_actor.close_document(doc_id.clone());
    }

    let packs = Arc::clone(&state.packs);
    let app_clone = app.clone();
    let source_pw = entry.pdf_password.clone();
    let target_rpc = target_buf.clone();
    let comp_res = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_compress(source_path, target_rpc, preset, source_pw, Some(&app_clone))
    })
    .await
    .map_err(|e| format!("PDF compress task failed: {e}"))?;

    let applied = match comp_res {
        Ok(r) => r,
        Err(err) => {
            if in_place {
                let _ = state.pdf_actor.reload_document_with_password(
                    doc_id,
                    entry.original_path.clone(),
                    entry.pdf_password.clone(),
                );
            }
            return Err(err);
        }
    };

    if applied.status != PdfApplyStatus::Saved {
        if in_place {
            let _ = state.pdf_actor.reload_document_with_password(
                doc_id,
                entry.original_path.clone(),
                entry.pdf_password.clone(),
            );
        }
        return Err(applied
            .detail
            .unwrap_or_else(|| "Failed compressing PDF".to_owned()));
    }

    if in_place {
        let pdf_actor = state.pdf_actor.clone();
        let reload_id = doc_id.clone();
        let reload_path = target_buf.clone();
        let reload_pw = entry.pdf_password.clone();
        let reloaded = tauri::async_runtime::spawn_blocking(move || {
            pdf_actor.reload_document_with_password(reload_id, reload_path, reload_pw)
        })
        .await
        .map_err(|e| format!("PDF reload after compress failed: {e}"))?
        .map_err(|e| e.to_string())?;
        let baseline = match applied.baseline {
            Some(fp) => fp,
            None => FileFingerprint::capture(&target_buf).map_err(|e| e.to_string())?,
        };
        let (meta, session) = state
            .update_pdf_entry_after_save(&doc_id, reloaded, baseline)
            .map_err(|e| e.to_string())?;
        Ok(PdfCompressCommandResult {
            saved_path: target_buf.to_string_lossy().into_owned(),
            before_bytes: applied.before_bytes,
            after_bytes: applied.after_bytes,
            saved_bytes: applied.saved_bytes,
            recompressed_images: applied.recompressed_images,
            in_place: true,
            meta: Some(meta),
            session,
        })
    } else {
        Ok(PdfCompressCommandResult {
            saved_path: target_buf.to_string_lossy().into_owned(),
            before_bytes: applied.before_bytes,
            after_bytes: applied.after_bytes,
            saved_bytes: applied.saved_bytes,
            recompressed_images: applied.recompressed_images,
            in_place: false,
            meta: None,
            session: None,
        })
    }
}

/// Save an AES-256 password-protected copy of an open PDF.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn protect_pdf_document(
    doc_id: String,
    target_path: String,
    user_password: String,
    owner_password: Option<String>,
    allow_print: bool,
    allow_copy: bool,
    allow_modify: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PdfExtractResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("protect_pdf_document only supports native PDF documents".to_owned());
    }
    if user_password.is_empty() {
        return Err("Password cannot be empty".to_owned());
    }
    let target_buf = PathBuf::from(&target_path);
    if DocumentFormat::from_path(&target_buf) != Some(DocumentFormat::Pdf) {
        return Err(format!("Target file must have a .pdf extension: {target_path}"));
    }
    if target_buf == entry.original_path {
        return Err("Choose a new output file path different from the open PDF".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let packs = Arc::clone(&state.packs);
    let source_path = entry.original_path.clone();
    let current_pw = entry.pdf_password.clone();
    let app_clone = app.clone();
    let target_rpc = target_buf.clone();
    let applied = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_protect(
            source_path,
            target_rpc,
            current_pw,
            user_password,
            owner_password,
            allow_print,
            allow_copy,
            allow_modify,
            Some(&app_clone),
        )
    })
    .await
    .map_err(|e| format!("PDF protect task failed: {e}"))??;

    if applied.status != PdfApplyStatus::Saved {
        return Err(applied
            .detail
            .unwrap_or_else(|| "Failed protecting PDF".to_owned()));
    }
    Ok(PdfExtractResult {
        saved_path: target_buf.to_string_lossy().into_owned(),
        file_size_bytes: applied.file_size_bytes.unwrap_or(0),
        page_count: applied.page_count.unwrap_or(entry.meta.page_count),
    })
}

/// Remove password protection and write an unlocked copy of an open PDF.
#[tauri::command]
pub async fn unlock_pdf_document(
    doc_id: String,
    target_path: String,
    password: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PdfExtractResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("unlock_pdf_document only supports native PDF documents".to_owned());
    }
    let target_buf = PathBuf::from(&target_path);
    if DocumentFormat::from_path(&target_buf) != Some(DocumentFormat::Pdf) {
        return Err(format!("Target file must have a .pdf extension: {target_path}"));
    }
    if target_buf == entry.original_path {
        return Err("Choose a new output file path different from the open PDF".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let eff_pw = if password.is_empty() {
        entry.pdf_password.clone().unwrap_or_default()
    } else {
        password
    };
    let packs = Arc::clone(&state.packs);
    let source_path = entry.original_path.clone();
    let app_clone = app.clone();
    let target_rpc = target_buf.clone();
    let applied = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_unlock(source_path, target_rpc, eff_pw, Some(&app_clone))
    })
    .await
    .map_err(|e| format!("PDF unlock task failed: {e}"))??;

    if applied.status != PdfApplyStatus::Saved {
        return Err(applied
            .detail
            .unwrap_or_else(|| "Failed unlocking PDF".to_owned()));
    }
    Ok(PdfExtractResult {
        saved_path: target_buf.to_string_lossy().into_owned(),
        file_size_bytes: applied.file_size_bytes.unwrap_or(0),
        page_count: applied.page_count.unwrap_or(entry.meta.page_count),
    })
}

/// Check whether an open PDF is currently password-protected.
#[tauri::command]
pub fn is_pdf_protected(doc_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    Ok(entry.pdf_password.is_some())
}

/// Compare all overlapping pages of two open PDF documents for Visual PDF Diff.
#[tauri::command]
pub async fn compare_pdf_documents_summary(
    left_doc_id: String,
    right_doc_id: String,
    state: State<'_, AppState>,
) -> Result<PdfDocumentDiffSummary, String> {
    let left = state.get_entry(&left_doc_id).map_err(|e| e.to_string())?;
    let right = state.get_entry(&right_doc_id).map_err(|e| e.to_string())?;
    if left.meta.format != DocumentFormat::Pdf || right.meta.format != DocumentFormat::Pdf {
        return Err("Visual PDF Diff requires two open PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.compare_documents_summary(left_doc_id, right_doc_id)
    })
    .await
    .map_err(|e| format!("PDF diff summary task failed: {e}"))?
    .map_err(|e| e.to_string())
}

/// Render a transparent PNG pixel-diff overlay for a single page pair of two open PDFs.
#[tauri::command]
pub async fn render_pdf_page_diff(
    left_doc_id: String,
    right_doc_id: String,
    page_index: usize,
    target_width_px: u32,
    state: State<'_, AppState>,
) -> Result<PdfPageDiffResult, String> {
    let left = state.get_entry(&left_doc_id).map_err(|e| e.to_string())?;
    let right = state.get_entry(&right_doc_id).map_err(|e| e.to_string())?;
    if left.meta.format != DocumentFormat::Pdf || right.meta.format != DocumentFormat::Pdf {
        return Err("Visual PDF Diff requires two open PDF documents".to_owned());
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.render_page_diff(left_doc_id, right_doc_id, page_index, target_width_px)
    })
    .await
    .map_err(|e| format!("PDF page diff task failed: {e}"))?
    .map_err(|e| e.to_string())
}
