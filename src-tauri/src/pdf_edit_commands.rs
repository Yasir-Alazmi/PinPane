use std::path::PathBuf;
use std::sync::Arc;

use doc_core::{DocumentFormat, DocumentMeta, EditSessionMeta, EditSubFormat, FileFingerprint};
use pack_sdk::{PdfAnnotation, PdfApplyStatus, PdfEditPlan, PdfPageOp};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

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

/// Apply PDF page ops & annotations in-place via the isolated `pinpane-pack-pdf` sidecar,
/// releasing the PDFium file handle on Windows before atomic replacement and reloading immediately.
#[tauri::command]
pub async fn save_pdf_edits(
    doc_id: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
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

    let plan = PdfEditPlan {
        source_path: path.clone(),
        target_path: path.clone(),
        page_ops,
        annotations,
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
            // Reopen original document so the viewer remains usable.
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

/// Apply PDF page ops & annotations to a new target path, optionally rebinding the active tab.
#[tauri::command]
pub async fn save_pdf_edits_as(
    doc_id: String,
    target_path: String,
    page_ops: Vec<PdfPageOp>,
    annotations: Vec<PdfAnnotation>,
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

    let same_target = target_buf == entry.original_path;
    if same_target {
        state.pdf_actor.close_document(doc_id.clone());
    }

    let plan = PdfEditPlan {
        source_path: entry.original_path.clone(),
        target_path: target_buf.clone(),
        page_ops,
        annotations,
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
