use doc_core::{EditCapabilities, EditSessionMeta, EditSubFormat, FileFingerprint};
use overlay_os::OverlayState;
use tauri::{AppHandle, State};

use crate::state::AppState;

/// Inspect editing capabilities for an open document without invoking heavy mutating parsers.
#[tauri::command]
pub fn probe_edit_capabilities(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<EditCapabilities, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let sub_format = EditSubFormat::from_path(&entry.original_path).ok_or_else(|| {
        format!(
            "Unsupported file extension for Edit Mode: {}",
            entry.original_path.display()
        )
    })?;
    let mut caps = sub_format.capabilities();
    if EditSessionMeta::is_disk_read_only(&entry.original_path) {
        caps.can_save_in_place = false;
        caps.warnings.push("file_read_only_on_disk".to_owned());
    }
    Ok(caps)
}

/// Lazily initialize an opt-in Edit Mode session for `doc_id` and yield OS `no_activate` focus.
#[tauri::command]
pub async fn enter_edit_mode(
    doc_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EditSessionMeta, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let path = entry.original_path.clone();
    let sub_format = EditSubFormat::from_path(&path)
        .ok_or_else(|| format!("Unsupported format for editing: {}", path.display()))?;
    if matches!(sub_format, EditSubFormat::Markdown | EditSubFormat::PlainText)
        && !state.packs.is_text_editor_enabled()
    {
        return Err("PACK_DISABLED:text-editor".to_owned());
    }
    if matches!(sub_format, EditSubFormat::Pdf) {
        state.packs.ensure_pdf_ready()?;
    }

    let existing = {
        let guard = state
            .edit_sessions
            .read()
            .map_err(|_| "edit session lock poisoned".to_owned())?;
        guard.get(&doc_id).cloned()
    };

    let session = if let Some(saved) = existing {
        saved
    } else {
        let mut caps = sub_format.capabilities();
        if EditSessionMeta::is_disk_read_only(&path) {
            caps.can_save_in_place = false;
            caps.warnings.push("file_read_only_on_disk".to_owned());
        }

        let id_clone = doc_id.clone();
        let path_clone = path.clone();
        let created = tauri::async_runtime::spawn_blocking(move || -> Result<EditSessionMeta, String> {
            let baseline = FileFingerprint::capture(&path_clone).map_err(|e| e.to_string())?;
            Ok(EditSessionMeta {
                doc_id: id_clone,
                path: path_clone,
                capabilities: caps,
                baseline,
                dirty: false,
                can_undo: false,
                can_redo: false,
            })
        })
        .await
        .map_err(|e| format!("Failed starting edit session: {e}"))??;

        let mut guard = state
            .edit_sessions
            .write()
            .map_err(|_| "edit session lock poisoned".to_owned())?;
        guard.insert(doc_id.clone(), created.clone());
        created
    };

    let _ = state.update_overlay(&app, |o| {
        if o.ghost_mode {
            o.ghost_mode = false;
        }
        o.edit_focus_override = true;
    });

    Ok(session)
}

/// Exit Edit Mode for a single document tab; refuses to drop unsaved edits unless `discard_changes == true`.
#[tauri::command]
pub fn exit_edit_mode(
    doc_id: String,
    discard_changes: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let was_dirty = {
        let mut guard = state
            .edit_sessions
            .write()
            .map_err(|_| "edit session lock poisoned".to_owned())?;
        let dirty = guard.get(&doc_id).is_some_and(|s| s.dirty);
        if dirty && !discard_changes {
            return Err("UNSAVED_CHANGES".to_owned());
        }
        guard.remove(&doc_id);
        dirty
    };

    if let Ok(mut text_guard) = state.text_edit_meta.write() {
        text_guard.remove(&doc_id);
    }
    if let Ok(entry) = state.get_entry(&doc_id) {
        let draft_path = state.draft_path_for(&entry.canonical_path);
        if exit_deletes_draft(was_dirty) && draft_path.exists() {
            let _ = std::fs::remove_file(draft_path);
        }
    }

    let keep_override = state.has_any_edit_sessions();
    let _ = state.update_overlay(&app, |o| {
        o.edit_focus_override = keep_override;
    });
    Ok(())
}

/// Leaving with unsaved edits means the user chose to discard them. Without edits, a draft on disk
/// is an older one the user has not decided about yet, so it stays.
fn exit_deletes_draft(was_dirty: bool) -> bool {
    was_dirty
}

/// Synchronize UI dirty/undo flags with Rust's authoritative close-guard registry.
#[tauri::command]
pub fn set_edit_dirty(
    doc_id: String,
    dirty: bool,
    can_undo: bool,
    can_redo: bool,
    state: State<'_, AppState>,
) -> Result<EditSessionMeta, String> {
    let mut guard = state
        .edit_sessions
        .write()
        .map_err(|_| "edit session lock poisoned".to_owned())?;
    let session = guard
        .get_mut(&doc_id)
        .ok_or_else(|| format!("Edit session not active for {doc_id}"))?;
    session.dirty = dirty;
    session.can_undo = can_undo;
    session.can_redo = can_redo;
    Ok(session.clone())
}

/// Temporarily allow or suspend `no_activate` focus override when switching tabs or focusing inputs.
#[tauri::command]
pub fn sync_edit_focus_override(
    active: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.edit_focus_override = active)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_dirty_doc_ids(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.list_dirty_doc_ids())
}
