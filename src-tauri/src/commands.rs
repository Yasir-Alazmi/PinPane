#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use doc_core::{DocumentFormat, DocumentMeta, SheetWindow};
use overlay_os::{OverlayState, WindowPreset};
use tauri::ipc::Response as IpcResponse;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::main_window;
use crate::settings::{
    PinPaneSettings, SavedSessionState, WindowStateInfo, clear_saved_session as clear_session_file,
    load_saved_session, save_session_state as write_session_file,
};
use crate::state::{AppState, DocEntry, apply_preset_on_window};
use crate::updater::{self, UpdateCheckResult};

#[tauri::command]
pub async fn open_document(
    path: String,
    password: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DocumentMeta, String> {
    let path_buf = PathBuf::from(&path);
    if !path_buf.is_file() {
        return Err(format!("File does not exist: {path}"));
    }

    if let Some(existing) = state.find_entry_by_path(&path_buf) {
        return Ok(existing.meta);
    }

    let format = DocumentFormat::from_path(&path_buf)
        .ok_or_else(|| format!("Unsupported file format: {path}"))?;

    let doc_id = state.allocate_doc_id();
    let pdf_actor = state.pdf_actor.clone();
    let packs = Arc::clone(&state.packs);
    let sheet_cache = state.sheet_cache.clone();
    let office_cfg = state.office_convert_config();

    let pw_clone = password.clone();
    let (meta, render_pdf_path, canonical_path) = tauri::async_runtime::spawn_blocking(move || {
        let canonical = std::fs::canonicalize(&path_buf).unwrap_or_else(|_| path_buf.clone());
        let (meta, render_pdf_path) = match format {
            DocumentFormat::Pdf => {
                let meta = pdf_actor
                    .open_document_with_password(doc_id.clone(), path_buf.clone(), pw_clone)
                    .map_err(|e| e.to_string())?;
                (meta, Some(path_buf.clone()))
            }
            DocumentFormat::Xlsx | DocumentFormat::Xls | DocumentFormat::Ods | DocumentFormat::Csv => {
                let meta =
                    engine_sheet::inspect_spreadsheet_cached(&sheet_cache, &doc_id, &path_buf)
                        .map_err(|e| e.to_string())?;
                (meta, None)
            }
            DocumentFormat::Docx
            | DocumentFormat::Pptx
            | DocumentFormat::Doc
            | DocumentFormat::Ppt => {
                packs.open_office_document(&doc_id, &path_buf, &office_cfg, &pdf_actor, Some(&app))?
            }
            DocumentFormat::Image | DocumentFormat::Markdown | DocumentFormat::PlainText => {
                let file_size_bytes = fs::metadata(&path_buf).map_err(|e| e.to_string())?.len();
                let title = path_buf
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("File")
                    .to_owned();
                let meta = DocumentMeta {
                    id: doc_id.clone(),
                    path,
                    title,
                    format,
                    page_count: 1,
                    sheet_names: Vec::new(),
                    is_rtl_hint: false,
                    file_size_bytes,
                    page_dimensions: Vec::new(),
                };
                (meta, None)
            }
        };
        Ok::<_, String>((meta, render_pdf_path, canonical))
    })
    .await
    .map_err(|e| format!("Failed opening document task: {e}"))??;

    // Re-check canonical dedup in case two parallel open requests raced on startup.
    if let Some(existing) = state.find_entry_by_path(&canonical_path) {
        if matches!(
            format,
            DocumentFormat::Pdf | DocumentFormat::Docx | DocumentFormat::Pptx
        ) {
            state.pdf_actor.close_document(meta.id);
        }
        state.sheet_cache.evict_doc(&canonical_path.to_string_lossy());
        return Ok(existing.meta);
    }

    state
        .insert_entry(DocEntry {
            meta: meta.clone(),
            original_path: PathBuf::from(&meta.path),
            canonical_path,
            render_pdf_path,
        })
        .map_err(|e| e.to_string())?;

    Ok(meta)
}

#[tauri::command]
pub fn close_document(doc_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state.pdf_actor.close_document(doc_id.clone());
    state.remove_entry(&doc_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn read_sheet_window(
    doc_id: String,
    sheet_name: Option<String>,
    start_row: usize,
    limit: usize,
    state: State<'_, AppState>,
) -> Result<SheetWindow, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let sheet_cache = state.sheet_cache.clone();
    let clamped_limit = limit.min(500);

    tauri::async_runtime::spawn_blocking(move || {
        engine_sheet::read_sheet_window_cached(
            &sheet_cache,
            &doc_id,
            &entry.original_path,
            sheet_name.as_deref(),
            start_row,
            clamped_limit,
        )
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Sheet window read failed: {e}"))?
}

#[tauri::command]
pub async fn read_markdown_text(
    doc_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let packs = Arc::clone(&state.packs);

    tauri::async_runtime::spawn_blocking(move || {
        if matches!(entry.meta.format, DocumentFormat::Doc | DocumentFormat::Ppt) {
            return packs.extract_office_text(&entry.original_path, Some(&app));
        }
        fs::read_to_string(&entry.original_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Text read failed: {e}"))?
}

#[tauri::command]
pub async fn search_pdf_page(
    doc_id: String,
    page_index: usize,
    query: String,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    if query.trim().is_empty() {
        return Ok(false);
    }
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let text = pdf_actor
            .extract_page_text(doc_id, page_index)
            .map_err(|e| e.to_string())?;
        Ok(text.to_lowercase().contains(&query.to_lowercase()))
    })
    .await
    .map_err(|e| format!("PDF page search failed: {e}"))?
}

#[tauri::command]
pub async fn search_document_pages(
    doc_id: String,
    query: String,
    state: State<'_, AppState>,
) -> Result<Vec<usize>, String> {
    let pdf_actor = state.pdf_actor.clone();
    tauri::async_runtime::spawn_blocking(move || {
        pdf_actor
            .search_document_pages(doc_id, query)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("PDF search failed: {e}"))?
}

#[tauri::command]
pub async fn export_sheet_markdown(
    doc_id: String,
    sheet_name: Option<String>,
    start_row: usize,
    limit: usize,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let sheet_cache = state.sheet_cache.clone();
    let clamped_limit = limit.min(200);

    tauri::async_runtime::spawn_blocking(move || {
        let window = engine_sheet::read_sheet_window_cached(
            &sheet_cache,
            &doc_id,
            &entry.original_path,
            sheet_name.as_deref(),
            start_row,
            clamped_limit,
        )
        .map_err(|e| e.to_string())?;
        Ok(engine_sheet::rows_to_markdown(&window.rows))
    })
    .await
    .map_err(|e| format!("Markdown export failed: {e}"))?
}

#[tauri::command]
pub fn get_overlay_state(state: State<'_, AppState>) -> Result<OverlayState, String> {
    state.read_overlay().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_always_on_top(
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .set_always_on_top_and_persist(&app, enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_no_activate(
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.no_activate = enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_ghost_mode(
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.ghost_mode = enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_opacity(
    opacity: f32,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.opacity = opacity.clamp(0.20, 1.0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_search_focus_override(
    active: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.search_focus_override = active)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_settings_focus_override(
    active: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<OverlayState, String> {
    state
        .update_overlay(&app, |s| s.settings_focus_override = active)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_saved_session(state: State<'_, AppState>) -> Result<SavedSessionState, String> {
    if let Some(live) = state.live_session.lock().ok().and_then(|live| live.clone()) {
        return Ok(live);
    }
    let settings = state.read_settings().map_err(|e| e.to_string())?;
    if !settings.restore_last_session {
        return Ok(SavedSessionState::default());
    }
    Ok(load_saved_session(&state.config_dir))
}

#[tauri::command]
pub fn save_session_state(
    session: SavedSessionState,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if let Ok(mut live) = state.live_session.lock() {
        *live = Some(session.clone());
    }
    let settings = state.read_settings().map_err(|e| e.to_string())?;
    if !settings.restore_last_session {
        return Ok(());
    }
    write_session_file(&state.config_dir, &session).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_saved_session(state: State<'_, AppState>) -> Result<(), String> {
    clear_session_file(&state.config_dir).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn take_pending_open_paths(state: State<'_, AppState>) -> Vec<String> {
    state
        .pending_open_paths
        .lock()
        .map(|mut paths| std::mem::take(&mut *paths))
        .unwrap_or_default()
}

#[tauri::command]
pub fn take_pending_settings_tab(state: State<'_, AppState>) -> Option<String> {
    state.pending_settings_tab.lock().ok().and_then(|mut tab| tab.take())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<PinPaneSettings, String> {
    state.read_settings().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_settings(
    settings: PinPaneSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PinPaneSettings, String> {
    let prev = state.read_settings().ok();
    let was_remembering = prev.as_ref().map(|s| s.remember_window_bounds).unwrap_or(true);
    let was_always_on_top = prev.as_ref().map(|s| s.default_always_on_top);
    let saved = state
        .update_settings_and_persist(&app, settings)
        .map_err(|e| e.to_string())?;
    if was_always_on_top != Some(saved.default_always_on_top) {
        let _ = state.update_overlay(&app, |o| o.always_on_top = saved.default_always_on_top);
    }
    if !was_remembering
        && saved.remember_window_bounds
        && let Some(window) = app.get_webview_window("main")
    {
        crate::state::persist_window_bounds_now(&app, &window);
    }
    Ok(saved)
}

#[tauri::command]
pub fn reset_settings(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PinPaneSettings, String> {
    let defaults = PinPaneSettings::default();
    let saved = state
        .update_settings_and_persist(&app, defaults)
        .map_err(|e| e.to_string())?;
    let _ = state.update_overlay(&app, |o| {
        o.always_on_top = saved.default_always_on_top;
        o.no_activate = saved.default_no_activate;
        o.opacity = saved.default_opacity;
    });
    Ok(saved)
}

#[tauri::command]
pub async fn clear_office_cache(state: State<'_, AppState>) -> Result<u64, String> {
    let packs = Arc::clone(&state.packs);
    tauri::async_runtime::spawn_blocking(move || packs.clear_office_cache().map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("Cache clear task failed: {e}"))?
}

#[tauri::command]
pub fn get_window_state(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateInfo, String> {
    let mut info = state.read_window_state().map_err(|e| e.to_string())?;
    if let Some(window) = app.get_webview_window("main") {
        info.is_maximized = window.is_maximized().unwrap_or(info.is_maximized);
        info.is_fullscreen = window.is_fullscreen().unwrap_or(info.is_fullscreen);
    }
    Ok(info)
}

#[tauri::command]
pub fn apply_window_preset(
    preset: WindowPreset,
    app: AppHandle,
) -> Result<WindowStateInfo, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_owned())?;
    apply_preset_on_window(&app, &window, preset).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_owned())?;
    window.minimize().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn window_toggle_maximize(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateInfo, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_owned())?;

    let next_maximized = !window.is_maximized().unwrap_or(false);
    if next_maximized {
        state.snapshot_normal_bounds(&window);
    }

    let emitted = {
        let _guard = state.activate_preset_guard();
        if window.is_fullscreen().unwrap_or(false) {
            let _ = window.set_fullscreen(false);
        }

        if next_maximized {
            window.maximize().map_err(|e| e.to_string())?;
        } else {
            window.unmaximize().map_err(|e| e.to_string())?;
        }

        let is_maximized = window.is_maximized().unwrap_or(next_maximized);
        let info = WindowStateInfo {
            is_maximized,
            is_fullscreen: false,
            active_preset: if is_maximized {
                WindowPreset::Maximized
            } else {
                WindowPreset::Standard
            },
        };
        state
            .set_window_state_and_emit(&app, info)
            .map_err(|e| e.to_string())?
    };

    crate::state::persist_window_bounds_now(&app, &window);
    Ok(emitted)
}

#[tauri::command]
pub fn window_toggle_fullscreen(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<WindowStateInfo, String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window unavailable".to_owned())?;
    let next_fullscreen = !window.is_fullscreen().unwrap_or(false);
    if next_fullscreen {
        state.snapshot_normal_bounds(&window);
    }

    let emitted = {
        let _guard = state.activate_preset_guard();
        window
            .set_fullscreen(next_fullscreen)
            .map_err(|e| e.to_string())?;

        let is_maximized = window.is_maximized().unwrap_or(false);
        let active_preset = if next_fullscreen {
            WindowPreset::Fullscreen
        } else if is_maximized {
            WindowPreset::Maximized
        } else {
            WindowPreset::Standard
        };

        let info = WindowStateInfo {
            is_maximized,
            is_fullscreen: next_fullscreen,
            active_preset,
        };
        state
            .set_window_state_and_emit(&app, info)
            .map_err(|e| e.to_string())?
    };

    crate::state::persist_window_bounds_now(&app, &window);
    Ok(emitted)
}

/// Shared exit helper honoring dirty Edit Mode tabs across close button, tray Quit, and OS close.
pub fn request_graceful_exit(app: &AppHandle, quit: bool) -> bool {
    let state = app.state::<AppState>();
    state.quitting.store(quit, Ordering::SeqCst);
    let confirm = state
        .read_settings()
        .map(|s| s.edit_confirm_before_discard)
        .unwrap_or(true);
    let dirty_ids = state.list_dirty_doc_ids();

    if confirm && !dirty_ids.is_empty() {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            crate::state::recover_window_visibility(&window);
            let _ = window.set_focus();
        }
        let _ = state.update_overlay(app, |o| {
            o.ghost_mode = false;
            o.edit_focus_override = true;
        });
        let _ = app.emit("app://confirm-close-dirty", dirty_ids);
        return false;
    }

    if let Some(window) = app.get_webview_window("main") {
        crate::state::persist_window_bounds_now(app, &window);
    }
    state.packs.shutdown_all();
    true
}

#[tauri::command]
pub fn window_close(app: AppHandle) -> Result<(), String> {
    if request_graceful_exit(&app, false) {
        main_window::leave(&app);
    }
    Ok(())
}

#[tauri::command]
pub fn force_window_close(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        crate::state::persist_window_bounds_now(&app, &window);
    }
    app.state::<AppState>().packs.shutdown_all();
    main_window::leave(&app);
    Ok(())
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<UpdateCheckResult, String> {
    Ok(updater::check_github_update(&app, &state).await)
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    updater::install_pending_update(&app, &state).await
}

/// `None` where the system does not let `PinPane` count it.
#[tauri::command(async)]
pub fn memory_now() -> Option<serde_json::Value> {
    #[cfg(windows)]
    return serde_json::to_value(overlay_os::memory::memory_now()).ok();
    #[cfg(not(windows))]
    None
}

/// The text file with the licences of `PinPane` and everything built into it.
#[tauri::command]
pub fn licenses_path(app: AppHandle) -> Result<String, String> {
    let file = app
        .path()
        .resolve("resources/LICENSES.txt", BaseDirectory::Resource)
        .map_err(|e| e.to_string())?;
    if !file.is_file() {
        return Err(format!("Missing file: {}", file.display()));
    }
    Ok(file.to_string_lossy().into_owned())
}

/// Zero-Base64 2 MiB binary IPC benchmark command used to validate `T03` (< 15 ms).
#[tauri::command]
pub fn benchmark_binary_frame() -> IpcResponse {
    IpcResponse::new(vec![0x7Fu8; 2 * 1024 * 1024])
}
