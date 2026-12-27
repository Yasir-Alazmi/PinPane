use std::sync::Arc;

use pack_sdk::PackStatusInfo;
use tauri::{AppHandle, State};

use crate::packs::PackManager;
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
pub async fn pack_guide_images(
    pack_id: String,
    locale: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let token = state
        .read_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();
    state.packs.guide_images(&pack_id, &locale, &token).await
}

#[tauri::command]
pub async fn pack_sample_path(
    pack_id: String,
    locale: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let token = state
        .read_settings()
        .map(|s| s.github_update_token)
        .unwrap_or_default();
    let path = state.packs.sample_path(&pack_id, &locale, &token).await?;
    Ok(path.to_string_lossy().into_owned())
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
pub async fn uninstall_pack(
    pack_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    run_blocking(&state, move |packs| packs.uninstall_pack(&pack_id, Some(&app))).await
}

#[tauri::command]
pub async fn set_pack_enabled(
    pack_id: String,
    enabled: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    run_blocking(&state, move |packs| packs.set_pack_enabled(&pack_id, enabled, Some(&app))).await
}

#[tauri::command]
pub async fn stop_pack_runtime(
    pack_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PackStatusInfo, String> {
    run_blocking(&state, move |packs| packs.stop_pack_runtime(&pack_id, Some(&app))).await
}

/// These calls wait for the sidecar process to die, so they stay off the main thread.
async fn run_blocking(
    state: &AppState,
    task: impl FnOnce(&PackManager) -> Result<PackStatusInfo, String> + Send + 'static,
) -> Result<PackStatusInfo, String> {
    let packs = Arc::clone(&state.packs);
    tauri::async_runtime::spawn_blocking(move || task(&packs))
        .await
        .map_err(|e| format!("Pack task failed: {e}"))?
}
