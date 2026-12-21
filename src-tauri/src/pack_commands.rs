use pack_sdk::PackStatusInfo;
use tauri::{AppHandle, State};

use crate::state::AppState;

#[tauri::command]
pub fn list_packs(state: State<'_, AppState>) -> Result<Vec<PackStatusInfo>, String> {
    Ok(state.packs.list_packs())
}

#[tauri::command]
pub async fn refresh_pack_catalog(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<PackStatusInfo>, String> {
    let token = state
        .read_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();
    state.packs.refresh_catalog(&token, Some(&app)).await
}

#[tauri::command]
pub async fn install_pack(
    pack_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    let token = state
        .read_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();
    state.packs.install_pack(&pack_id, &token, &app).await
}

#[tauri::command]
pub fn uninstall_pack(
    pack_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    state.packs.uninstall_pack(&pack_id, &app)
}

#[tauri::command]
pub fn set_pack_enabled(
    pack_id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    state.packs.set_pack_enabled(&pack_id, enabled, &app)
}

#[tauri::command]
pub fn stop_pack_runtime(
    pack_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    state.packs.stop_pack_runtime(&pack_id, &app)
}
