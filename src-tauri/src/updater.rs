use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatusKind {
    UpToDate,
    Available,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub status: UpdateStatusKind,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
    pub pub_date: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

pub async fn check_github_update(app: &AppHandle, state: &AppState) -> UpdateCheckResult {
    let current_version = app.package_info().version.to_string();
    let updater = match app
        .updater_builder()
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(u) => u,
        Err(err) => {
            return UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                message: Some(err.to_string()),
            };
        }
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let result = UpdateCheckResult {
                status: UpdateStatusKind::Available,
                current_version,
                latest_version: Some(update.version.clone()),
                notes: update.body.clone(),
                pub_date: update.date.map(|d| d.to_string()),
                message: None,
            };
            state.set_pending_update(Some(update));
            result
        }
        Ok(None) => {
            state.set_pending_update(None);
            UpdateCheckResult {
                status: UpdateStatusKind::UpToDate,
                current_version: current_version.clone(),
                latest_version: Some(current_version),
                notes: None,
                pub_date: None,
                message: None,
            }
        }
        Err(err) => {
            state.set_pending_update(None);
            UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                message: Some(err.to_string()),
            }
        }
    }
}

pub async fn install_pending_update(app: &AppHandle, state: &AppState) -> Result<(), String> {
    ensure_no_dirty(&state.list_dirty_doc_ids())?;
    let mut pending = state.take_pending_update();
    if pending.is_none() {
        let check = check_github_update(app, state).await;
        if check.status != UpdateStatusKind::Available {
            return Err(check
                .message
                .unwrap_or_else(|| "No newer version is currently available".to_owned()));
        }
        pending = state.take_pending_update();
    }

    let update = pending.ok_or_else(|| "No update package staged".to_owned())?;
    let downloaded = AtomicU64::new(0);
    let last_emitted = AtomicU64::new(0);

    let app_for_chunk = app.clone();
    let app_for_finish = app.clone();

    let package = update
        .download(
            move |chunk_len, total_bytes| {
                let total_dl =
                    downloaded.fetch_add(chunk_len as u64, Ordering::Relaxed) + chunk_len as u64;
                let prev = last_emitted.load(Ordering::Relaxed);
                let finished = total_bytes.is_some_and(|t| total_dl >= t);
                if total_dl.saturating_sub(prev) >= 65_536 || finished {
                    last_emitted.store(total_dl, Ordering::Relaxed);
                    let _ = app_for_chunk.emit(
                        "app://update-progress",
                        UpdateProgressEvent {
                            phase: "downloading".to_owned(),
                            downloaded_bytes: total_dl,
                            total_bytes,
                        },
                    );
                }
            },
            move || {
                let _ = app_for_finish.emit(
                    "app://update-progress",
                    UpdateProgressEvent {
                        phase: "installing".to_owned(),
                        downloaded_bytes: 0,
                        total_bytes: None,
                    },
                );
            },
        )
        .await
        .map_err(|e| format!("Update download failed: {e}"))?;

    // On Windows `install` closes the app, and the user may have typed during the download.
    if let Err(blocked) = ensure_no_dirty(&state.list_dirty_doc_ids()) {
        state.set_pending_update(Some(update));
        return Err(blocked);
    }
    // The Windows installer ends the app without `RunEvent::Exit`, so stop the sidecars here.
    state.packs.shutdown_all();
    if let Err(err) = update.install(package) {
        state.packs.cancel_shutdown();
        return Err(format!("Update install failed: {err}"));
    }

    let _ = app.emit(
        "app://update-progress",
        UpdateProgressEvent {
            phase: "completed".to_owned(),
            downloaded_bytes: 0,
            total_bytes: None,
        },
    );

    #[cfg(not(target_os = "windows"))]
    {
        app.restart();
    }

    #[cfg(target_os = "windows")]
    Ok(())
}

fn ensure_no_dirty(dirty_doc_ids: &[String]) -> Result<(), String> {
    if dirty_doc_ids.is_empty() {
        Ok(())
    } else {
        Err("UPDATE_BLOCKED_DIRTY".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_edits_block_the_update() {
        assert!(ensure_no_dirty(&[]).is_ok());
        assert_eq!(
            ensure_no_dirty(&["doc".to_owned()]),
            Err("UPDATE_BLOCKED_DIRTY".to_owned())
        );
    }
}
