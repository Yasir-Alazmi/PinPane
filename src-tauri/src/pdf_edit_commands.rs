use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use doc_core::{DocumentFormat, DocumentMeta, EditSessionMeta, EditSubFormat, FileFingerprint};
use engine_pdf::PdfPageTextInspection;
use pack_sdk::{
    PdfAnnotation, PdfAnnotationKind, PdfApplyStatus, PdfEditPlan, PdfPageOp, PdfSearchableOcrLine,
    PdfTextReplacement,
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

/// Inspect existing digital PDF text blocks (positions, fonts, colors, background, scanned hint)
/// on a single page via Core's bundled PDFium actor.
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

struct StripTargets {
    removals_by_page: HashMap<usize, Vec<usize>>,
    redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>>,
}

fn collect_strip_targets(
    text_replacements: &[PdfTextReplacement],
    annotations: &[PdfAnnotation],
) -> StripTargets {
    let mut removals_by_page: HashMap<usize, Vec<usize>> = HashMap::new();
    for rep in text_replacements {
        if !rep.remove_object_indices.is_empty() {
            removals_by_page
                .entry(rep.orig_page_index)
                .or_default()
                .extend_from_slice(&rep.remove_object_indices);
        }
    }

    let mut redact_rects_by_page: HashMap<usize, Vec<[f64; 4]>> = HashMap::new();
    for ann in annotations {
        if ann.kind == PdfAnnotationKind::Redact
            && let Some(rect) = ann.rect
        {
            let orig_idx = ann.orig_page_index.unwrap_or(ann.page_index);
            redact_rects_by_page
                .entry(orig_idx)
                .or_default()
                .push(rect);
        }
    }

    StripTargets {
        removals_by_page,
        redact_rects_by_page,
    }
}

fn make_temp_strip_path() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("pinpane-strip-{}-{nanos}.pdf", std::process::id()))
}

/// Apply PDF page ops, true text replacements, OCR searchable layers & annotations in-place via
/// Core PDFium pre-strip + isolated `pinpane-pack-pdf` sidecar.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_pdf_edits(
    doc_id: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
    text_replacements: Option<Vec<PdfTextReplacement>>,
    ocr_text_layers: Option<Vec<PdfSearchableOcrLine>>,
    force_overwrite: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SavePdfResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("save_pdf_edits only supports native PDF documents".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let text_replacements = text_replacements.unwrap_or_default();
    let ocr_text_layers = ocr_text_layers.unwrap_or_default();

    let path = entry.original_path.clone();
    let baseline_opt = state
        .edit_sessions
        .read()
        .ok()
        .and_then(|guard| guard.get(&doc_id).map(|s| s.baseline.clone()));
    let settings = state.read_settings().map_err(|e| e.to_string())?;

    // Step 1: If any digital text objects are being replaced/deleted/redacted, strip them
    // cleanly via PDFium into a temporary staging file before releasing the file handle.
    let StripTargets {
        removals_by_page,
        redact_rects_by_page,
    } = collect_strip_targets(&text_replacements, &annotations);
    let mut temp_strip_path: Option<PathBuf> = None;
    let source_path = if !removals_by_page.is_empty() || !redact_rects_by_page.is_empty() {
        let staging = make_temp_strip_path();
        let pdf_actor = state.pdf_actor.clone();
        let strip_doc_id = doc_id.clone();
        let staging_clone = staging.clone();
        tauri::async_runtime::spawn_blocking(move || {
            pdf_actor.strip_text_objects_to_temp(
                strip_doc_id,
                removals_by_page,
                redact_rects_by_page,
                staging_clone,
            )
        })
        .await
        .map_err(|e| format!("PDF text-strip task failed: {e}"))?
        .map_err(|e| e.to_string())?;
        temp_strip_path = Some(staging.clone());
        staging
    } else {
        path.clone()
    };

    let plan = PdfEditPlan {
        source_path,
        target_path: path.clone(),
        page_ops,
        annotations,
        text_replacements,
        ocr_text_layers,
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
    .map_err(|e| format!("PDF edit task failed: {e}"));

    if let Some(ref tmp) = temp_strip_path {
        let _ = std::fs::remove_file(tmp);
    }

    let applied = match apply_res? {
        Ok(res) => res,
        Err(err) => {
            let _ = state.pdf_actor.reload_document(doc_id, path);
            return Err(err);
        }
    };

    if applied.status != PdfApplyStatus::Saved {
        let _ = state.pdf_actor.reload_document(doc_id, path);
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
    let reloaded = tauri::async_runtime::spawn_blocking(move || {
        pdf_actor.reload_document(reload_id, reload_path)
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

/// Apply PDF page ops, text replacements, OCR searchable layers & annotations to a new target path.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn save_pdf_edits_as(
    doc_id: String,
    target_path: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
    text_replacements: Option<Vec<PdfTextReplacement>>,
    ocr_text_layers: Option<Vec<PdfSearchableOcrLine>>,
    rebind_tab: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<SaveAsPdfResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("save_pdf_edits_as only supports native PDF documents".to_owned());
    }
    state.packs.ensure_pdf_ready()?;

    let text_replacements = text_replacements.unwrap_or_default();
    let ocr_text_layers = ocr_text_layers.unwrap_or_default();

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

    let StripTargets {
        removals_by_page,
        redact_rects_by_page,
    } = collect_strip_targets(&text_replacements, &annotations);
    let mut temp_strip_path: Option<PathBuf> = None;
    let source_path = if !removals_by_page.is_empty() || !redact_rects_by_page.is_empty() {
        let staging = make_temp_strip_path();
        let pdf_actor = state.pdf_actor.clone();
        let strip_doc_id = doc_id.clone();
        let staging_clone = staging.clone();
        tauri::async_runtime::spawn_blocking(move || {
            pdf_actor.strip_text_objects_to_temp(
                strip_doc_id,
                removals_by_page,
                redact_rects_by_page,
                staging_clone,
            )
        })
        .await
        .map_err(|e| format!("PDF text-strip task failed: {e}"))?
        .map_err(|e| e.to_string())?;
        temp_strip_path = Some(staging.clone());
        staging
    } else {
        entry.original_path.clone()
    };

    let same_target = target_buf == entry.original_path;
    if same_target {
        state.pdf_actor.close_document(doc_id.clone());
    }

    let plan = PdfEditPlan {
        source_path,
        target_path: target_buf.clone(),
        page_ops,
        annotations,
        text_replacements,
        ocr_text_layers,
        expected_baseline: None,
        create_backup: false,
        backup_policy: "disabled".to_owned(),
        force_overwrite: true,
    };

    let packs = Arc::clone(&state.packs);
    let app_clone = app.clone();
    let apply_res = tauri::async_runtime::spawn_blocking(move || {
        packs.pdf_apply_edits(plan, Some(&app_clone))
    })
    .await
    .map_err(|e| format!("PDF Save As task failed: {e}"));

    if let Some(ref tmp) = temp_strip_path {
        let _ = std::fs::remove_file(tmp);
    }

    let applied = apply_res??;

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
