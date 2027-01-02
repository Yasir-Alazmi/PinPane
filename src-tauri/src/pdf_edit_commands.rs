//! PDF editing. The add-on applies the whole list of changes to a private copy of the file each
//! time, and the viewer shows the result, so undo is a shorter list and the user's file is only
//! written by [`save_pdf_edits`].

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use doc_core::{
    AtomicFileWriter, BackupPolicy, DocError, DocumentFormat, DocumentMeta, EditSessionMeta,
    FileFingerprint,
};
use engine_pdf::PdfPageContent;
use pack_sdk::{PdfEditOp, PdfField, PdfPart};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::pdf_drafts::{self, BASE_NAME, FoundDraft};
use crate::state::AppState;

static RESULT_SEQ: AtomicU64 = AtomicU64::new(1);
/// Ends the name of a result that text was taken out of for good.
const REDACTED: &str = "-redacted.pdf";

fn result_name(seq: u64, ops: &[PdfEditOp]) -> String {
    if pdf_drafts::redacts(ops) {
        format!("{seq}{REDACTED}")
    } else {
        format!("{seq}.pdf")
    }
}

/// Saving over the file keeps no copy of what it was when that would keep the redacted text.
fn may_keep_a_backup(shown: &Path) -> bool {
    !shown.to_string_lossy().ends_with(REDACTED)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SavePdfStatus {
    Saved,
    ExternalConflict,
    ReadOnly,
    FileLocked,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePdfResult {
    pub status: SavePdfStatus,
    pub file_size_bytes: Option<u64>,
}

/// Not `fs::copy`, which would carry a read-only mark over to the copy.
fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    AtomicFileWriter::write_with(to, false, |out| {
        std::io::copy(&mut File::open(from)?, out).map(|_| ())
    })
    .map(|_| ())
    .map_err(|e| e.to_string())
}

fn is_same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// The file as it was when editing began; every list of changes starts from it, also after a save.
fn base_copy(dir: &Path, original: &Path) -> Result<PathBuf, String> {
    let base = dir.join(BASE_NAME);
    if !base.is_file() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        copy_file(original, &base)?;
    }
    Ok(base)
}

/// Write the edited copy `shown` over `target` unless the file changed since `baseline`.
fn write_result(
    shown: &Path,
    target: &Path,
    baseline: Option<&FileFingerprint>,
    backup: BackupPolicy,
    force: bool,
) -> Result<(SavePdfStatus, Option<FileFingerprint>), String> {
    if EditSessionMeta::is_disk_read_only(target) {
        return Ok((SavePdfStatus::ReadOnly, None));
    }
    let written = AtomicFileWriter::write_with_policy(target, baseline, backup, force, |out| {
        std::io::copy(&mut File::open(shown)?, out).map(|_| ())
    });
    match written {
        Ok(fingerprint) => Ok((SavePdfStatus::Saved, Some(fingerprint))),
        Err(DocError::ExternalConflict { .. }) => Ok((SavePdfStatus::ExternalConflict, None)),
        Err(DocError::FileLocked { .. }) => Ok((SavePdfStatus::FileLocked, None)),
        Err(other) => Err(other.to_string()),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownPdf {
    #[serde(flatten)]
    pub meta: DocumentMeta,
    /// Fonts of edited text that another font stands in for.
    pub stand_in_fonts: Vec<String>,
    pub fields: Vec<PdfField>,
    pub has_form_programs: bool,
    /// Redacted text may still be in a bookmark, a comment, a link or an attached file.
    pub redacted_text_elsewhere: bool,
    /// The changes are shown, but would not come back after a crash.
    pub draft_failed: bool,
}

/// The text and the pictures of a page, as shown now, that can be edited.
#[tauri::command]
pub async fn pdf_page_content(
    doc_id: String,
    page_index: usize,
    state: State<'_, AppState>,
) -> Result<PdfPageContent, String> {
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || pdf_actor.extract_page_content(doc_id, page_index))
        .await
        .map_err(|e| format!("PDF content task failed: {e}"))?
        .map_err(|e| e.to_string())
}

/// Show the PDF with `ops` applied and return what the viewer needs to know about it. With
/// `unsaved`, the list is also kept for after a crash.
#[tauri::command]
pub async fn apply_pdf_edits(
    doc_id: String,
    ops: Vec<PdfEditOp>,
    unsaved: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ShownPdf, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if entry.meta.format != DocumentFormat::Pdf {
        return Err("Only PDF documents can be edited here".to_owned());
    }
    let dir = state.pdf_edit_dir(&doc_id);
    if ops.iter().any(|op| {
        matches!(op, PdfEditOp::InsertFile { source, .. } if source.parent() != Some(dir.as_path()))
    }) {
        return Err("Pages are only added from a staged file".to_owned());
    }
    let packs = Arc::clone(&state.packs);
    let pdf_actor = state.pdf_actor.clone();
    let id = doc_id.clone();
    let original = entry.original_path.clone();
    let document = entry.canonical_path.clone();
    let root = state.pdf_edit_root();
    let baseline = baseline_of(&state, &doc_id);
    let (opened, shown, edited, draft_failed) = tauri::async_runtime::spawn_blocking(move || {
        let base = base_copy(&dir, &original)?;
        if pdf_drafts::redacts(&ops) {
            pdf_drafts::forbid(&root, &dir, &document)?;
        }
        // A new name each time: a large file stays open in the viewer until the next one is.
        let seq = RESULT_SEQ.fetch_add(1, Ordering::Relaxed);
        let shown = dir.join(result_name(seq, &ops));
        // Without changes too: the add-on says here whether this file can be edited at all.
        let edited = packs.edit_pdf(&base, &shown, ops.clone(), Some(&app))?;
        let opened = pdf_actor
            .open_document(id, shown.clone())
            .map_err(|e| e.to_string())?;
        let kept = match baseline.filter(|_| unsaved) {
            Some(file) => pdf_drafts::write(&dir, &document, file, ops),
            None => pdf_drafts::drop_draft(&dir, &document).map_err(|e| e.to_string()),
        };
        if let Err(err) = &kept {
            tracing::warn!(error = %err, "changes to a PDF could not be kept for after a crash");
        }
        Ok::<_, String>((opened, shown, edited, kept.is_err()))
    })
    .await
    .map_err(|e| format!("PDF edit task failed: {e}"))??;

    if let Some(old) = entry
        .render_pdf_path
        .filter(|old| old.starts_with(state.pdf_edit_dir(&doc_id)))
    {
        let _ = fs::remove_file(old);
    }
    let meta = state
        .show_pdf_file(&doc_id, &opened, shown)
        .map_err(|e| e.to_string())?;
    Ok(ShownPdf {
        meta,
        stand_in_fonts: edited.stand_in_fonts,
        fields: edited.fields,
        has_form_programs: edited.has_form_programs,
        redacted_text_elsewhere: edited.redacted_text_elsewhere,
        draft_failed,
    })
}

fn baseline_of(state: &AppState, doc_id: &str) -> Option<FileFingerprint> {
    let sessions = state.edit_sessions.read().ok()?;
    sessions.get(doc_id).map(|session| session.baseline.clone())
}

/// Run `step` with the folder of all drafts, the folder of this document and its path.
async fn with_drafts<T: Send + 'static>(
    doc_id: &str,
    state: &AppState,
    step: impl FnOnce(&Path, &Path, &Path) -> T + Send + 'static,
) -> Result<T, String> {
    let document = state.get_entry(doc_id).map_err(|e| e.to_string())?.canonical_path;
    let (root, live) = (state.pdf_edit_root(), state.pdf_edit_dir(doc_id));
    tauri::async_runtime::spawn_blocking(move || step(&root, &live, &document))
        .await
        .map_err(|e| format!("PDF draft task failed: {e}"))
}

/// Changes to this PDF that were not saved when `PinPane` stopped.
#[tauri::command]
pub async fn find_pdf_draft(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<Option<FoundDraft>, String> {
    with_drafts(&doc_id, &state, pdf_drafts::find).await
}

/// Before the first [`apply_pdf_edits`]: editing starts from the copy the draft started from.
#[tauri::command]
pub async fn restore_pdf_draft(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<PdfEditOp>, String> {
    with_drafts(&doc_id, &state, pdf_drafts::restore).await?
}

#[tauri::command]
pub async fn discard_pdf_draft(doc_id: String, state: State<'_, AppState>) -> Result<(), String> {
    with_drafts(&doc_id, &state, pdf_drafts::discard).await?
}

/// A private copy of a PDF whose pages are being added: undo and redo read it again.
#[tauri::command]
pub async fn stage_pdf_insert(
    doc_id: String,
    path: PathBuf,
    state: State<'_, AppState>,
) -> Result<PathBuf, String> {
    let dir = state.pdf_edit_dir(&doc_id);
    tauri::async_runtime::spawn_blocking(move || {
        let seq = RESULT_SEQ.fetch_add(1, Ordering::Relaxed);
        let staged = dir.join(format!("insert-{seq}.pdf"));
        copy_file(&path, &staged)?;
        Ok(staged)
    })
    .await
    .map_err(|e| format!("PDF insert task failed: {e}"))?
}

/// `folder/stem 3-5.pdf`, or the next free name after it.
fn part_path(folder: &Path, stem: &str, pages: &[usize]) -> PathBuf {
    let number = |page: Option<&usize>| page.map_or(0, |p| p.saturating_add(1));
    let (first, last) = (number(pages.first()), number(pages.last()));
    let name = if first == last {
        format!("{stem} {first}")
    } else {
        format!("{stem} {first}-{last}")
    };
    let plain = folder.join(format!("{name}.pdf"));
    std::iter::once(plain.clone())
        .chain((2..=999).map(|n| folder.join(format!("{name} ({n}).pdf"))))
        .find(|path| !path.exists())
        .unwrap_or(plain)
}

/// Write some pages, as shown now, to new files: one part to the file `target`, several into the
/// folder `target`. Returns the files.
#[tauri::command]
pub async fn extract_pdf_pages(
    doc_id: String,
    parts: Vec<Vec<usize>>,
    target: PathBuf,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<PathBuf>, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let dir = state.pdf_edit_dir(&doc_id);
    let shown = entry
        .render_pdf_path
        .filter(|path| path.starts_with(&dir))
        .ok_or_else(|| "This PDF is not being edited".to_owned())?;
    let original = entry.original_path;
    let one_file = parts.len() == 1;
    if one_file && is_same_file(&target, &original) {
        return Err("PDF_SAME_FILE".to_owned());
    }
    let packs = Arc::clone(&state.packs);
    tauri::async_runtime::spawn_blocking(move || {
        let seq = RESULT_SEQ.fetch_add(1, Ordering::Relaxed);
        let parts: Vec<PdfPart> = parts
            .into_iter()
            .enumerate()
            .map(|(i, pages)| PdfPart {
                pages,
                target: dir.join(format!("part-{seq}-{i}.pdf")),
            })
            .collect();
        let made = packs.extract_pdf(&shown, parts.clone(), Some(&app));
        let stem = original
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let written = made.and_then(|()| {
            parts
                .iter()
                .map(|part| {
                    let to = if one_file {
                        target.clone()
                    } else {
                        part_path(&target, &stem, &part.pages)
                    };
                    copy_file(&part.target, &to)?;
                    Ok(to)
                })
                .collect()
        });
        for part in &parts {
            let _ = fs::remove_file(&part.target);
        }
        written
    })
    .await
    .map_err(|e| format!("PDF pages task failed: {e}"))?
}

/// Write the document, as shown now, to `target` as a Word document. Gives how many letters the
/// PDF draws without saying which they are: U+FFFD stands in their place.
#[tauri::command]
pub async fn pdf_to_word(
    doc_id: String,
    target: PathBuf,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let dir = state.pdf_edit_dir(&doc_id);
    let shown = entry
        .render_pdf_path
        .filter(|path| path.starts_with(&dir))
        .ok_or_else(|| "This PDF is not being edited".to_owned())?;
    if is_same_file(&target, &entry.original_path) {
        return Err("PDF_SAME_FILE".to_owned());
    }
    let packs = Arc::clone(&state.packs);
    tauri::async_runtime::spawn_blocking(move || {
        let made = dir.join(format!("word-{}.docx", RESULT_SEQ.fetch_add(1, Ordering::Relaxed)));
        let written = packs
            .pdf_to_word(&shown, &made, Some(&app))
            .and_then(|nameless| copy_file(&made, &target).map(|()| nameless));
        let _ = fs::remove_file(&made);
        written
    })
    .await
    .map_err(|e| format!("PDF to Word task failed: {e}"))?
}

/// Save what the viewer shows to the document's own file, or a copy of it to `copy_to`.
#[tauri::command]
pub async fn save_pdf_edits(
    doc_id: String,
    copy_to: Option<PathBuf>,
    force_overwrite: bool,
    state: State<'_, AppState>,
) -> Result<SavePdfResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let shown = entry
        .render_pdf_path
        .filter(|path| path.starts_with(state.pdf_edit_dir(&doc_id)))
        .ok_or_else(|| "This PDF has no changes to save".to_owned())?;
    let settings = state.read_settings().map_err(|e| e.to_string())?;
    let baseline = baseline_of(&state, &doc_id);
    let in_place = copy_to
        .as_ref()
        .is_none_or(|path| *path == entry.original_path);
    let backup = if in_place && may_keep_a_backup(&shown) {
        BackupPolicy::from_settings(settings.edit_create_backup, &settings.edit_backup_policy)
    } else {
        BackupPolicy::Disabled
    };
    let original = entry.original_path;
    let (status, fingerprint) = tauri::async_runtime::spawn_blocking(move || {
        match copy_to.filter(|_| !in_place) {
            // The save dialog already asked before replacing another file.
            Some(copy) => write_result(&shown, &copy, None, backup, true),
            None => write_result(
                &shown,
                &original,
                baseline.as_ref(),
                backup,
                force_overwrite,
            ),
        }
    })
    .await
    .map_err(|e| format!("PDF save task failed: {e}"))??;

    let file_size_bytes = fingerprint.as_ref().map(|f| f.size_bytes);
    if let Some(fingerprint) = fingerprint.filter(|_| in_place) {
        // Saved already; if it stays, the next start asks about it as a draft of a changed file.
        let _ = pdf_drafts::drop_draft(&state.pdf_edit_dir(&doc_id), &entry.canonical_path);
        state
            .update_entry_after_save(&doc_id, fingerprint.size_bytes, fingerprint, None)
            .map_err(|e| e.to_string())?;
    }
    Ok(SavePdfResult {
        status,
        file_size_bytes,
    })
}

/// Stop editing: show the document's own file again and drop the private copies.
#[tauri::command]
pub async fn close_pdf_edits(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<DocumentMeta, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let dir = state.pdf_edit_dir(&doc_id);
    if !entry
        .render_pdf_path
        .is_some_and(|path| path.starts_with(&dir))
    {
        // Editing did not begin, so the next time has to start from the file as it is then.
        tauri::async_runtime::spawn_blocking(move || fs::remove_dir_all(dir))
            .await
            .map_err(|e| format!("PDF close task failed: {e}"))?
            .or_else(|err| if err.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(err) })
            .map_err(|e| e.to_string())?;
        return Ok(entry.meta);
    }
    let pdf_actor = state.pdf_actor.clone();
    let id = doc_id.clone();
    let original = entry.original_path;
    let (opened, original) = tauri::async_runtime::spawn_blocking(move || {
        let opened = pdf_actor
            .open_document(id, original.clone())
            .map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(dir);
        Ok::<_, String>((opened, original))
    })
    .await
    .map_err(|e| format!("PDF close task failed: {e}"))??;
    state
        .show_pdf_file(&doc_id, &opened, original)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_part_is_named_by_its_pages_and_never_replaces_a_file() -> TestResult {
        let root = std::env::temp_dir().join(format!("pinpane-pdf-parts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root)?;
        assert_eq!(part_path(&root, "كتاب", &[4]), root.join("كتاب 5.pdf"));
        let first = part_path(&root, "a", &[0, 1, 2]);
        assert_eq!(first, root.join("a 1-3.pdf"));
        fs::write(&first, "kept")?;
        assert!(is_same_file(&root.join(".").join("a 1-3.pdf"), &first));
        let second = part_path(&root, "a", &[0, 1, 2]);
        assert_eq!(second, root.join("a 1-3 (2).pdf"));
        fs::write(&second, "kept")?;
        assert_eq!(part_path(&root, "a", &[0, 1, 2]), root.join("a 1-3 (3).pdf"));
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn a_redacted_result_is_saved_without_a_backup_of_the_text() {
        let turn = PdfEditOp::RotatePages { pages: vec![0], degrees: 90 };
        let redact = PdfEditOp::Redact { page: 0, rects: vec![[0.1, 0.1, 0.2, 0.1]] };
        assert!(may_keep_a_backup(Path::new(&result_name(1, std::slice::from_ref(&turn)))));
        assert!(!may_keep_a_backup(&Path::new("dir").join(result_name(2, &[redact, turn]))));
    }

    #[test]
    fn the_original_is_only_replaced_when_nobody_else_changed_it() -> TestResult {
        let root = std::env::temp_dir().join(format!("pinpane-pdf-edit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root)?;
        let original = root.join("paper.pdf");
        fs::write(&original, "first")?;
        let baseline = FileFingerprint::capture(&original)?;

        let base = base_copy(&root.join("doc"), &original)?;
        fs::write(&original, "changed by another program")?;
        assert_eq!(base_copy(&root.join("doc"), &original)?, base);
        assert_eq!(fs::read(&base)?, b"first", "the copy keeps what was opened");

        let shown = root.join("shown.pdf");
        fs::write(&shown, "edited")?;
        let save = |force| {
            write_result(
                &shown,
                &original,
                Some(&baseline),
                BackupPolicy::Disabled,
                force,
            )
        };
        assert_eq!(save(false)?.0, SavePdfStatus::ExternalConflict);
        assert_eq!(fs::read(&original)?, b"changed by another program");
        assert_eq!(save(true)?.0, SavePdfStatus::Saved);
        assert_eq!(fs::read(&original)?, b"edited");
        fs::remove_dir_all(&root)?;
        Ok(())
    }
}
