use doc_core::DocumentFormat;
use engine_pdf::{
    PdfDocumentDiffSummary, PdfPageAnnotationInspection, PdfPageDiffResult, PdfPageTextInspection,
};
use tauri::State;

use crate::state::AppState;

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

/// Inspect existing PDF `/Annots` on a single page (used for Read-Mode Sticky Note popovers).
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
