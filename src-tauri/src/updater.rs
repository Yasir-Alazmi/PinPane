use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;
use url::Url;

use crate::state::AppState;

const GITHUB_OWNER: &str = "Yasir-Alazmi";
const GITHUB_REPO: &str = "PinPane";
const PUBLIC_UPDATER_MANIFEST_URL: &str =
    "https://github.com/Yasir-Alazmi/PinPane/releases/latest/download/latest.json";
const UPDATER_USER_AGENT: &str = "PinPane-Updater/0.1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStatusKind {
    UpToDate,
    Available,
    AuthRequired,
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
    pub auth_source: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgressEvent {
    pub phase: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    url: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    draft: bool,
    assets: Vec<GithubAsset>,
}

/// Resolve an explicitly configured GitHub authentication token without spawning external CLIs.
/// Priority: user settings token -> `PINPANE_GITHUB_TOKEN` / `GITHUB_TOKEN` env var.
/// Returns `(None, "public")` when no explicit token is configured so callers try the public endpoint first.
#[must_use]
pub fn resolve_github_token(settings_token: &str) -> (Option<String>, &'static str) {
    resolve_explicit_token_with_env(settings_token, |key| std::env::var(key).ok())
}

fn resolve_explicit_token_with_env<F>(
    settings_token: &str,
    mut get_env: F,
) -> (Option<String>, &'static str)
where
    F: FnMut(&str) -> Option<String>,
{
    let trimmed = settings_token.trim();
    if !trimmed.is_empty() {
        return (Some(trimmed.to_owned()), "settings");
    }

    for env_key in ["PINPANE_GITHUB_TOKEN", "GITHUB_TOKEN"] {
        if let Some(val) = get_env(env_key) {
            let clean = val.trim();
            if !clean.is_empty() {
                return (Some(clean.to_owned()), "env");
            }
        }
    }

    (None, "public")
}

const fn is_auth_or_not_found_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::NOT_FOUND
    )
}

fn is_auth_or_not_found_message(msg: &str) -> bool {
    msg.contains("404") || msg.contains("401") || msg.contains("403")
}

const fn should_fallback_to_gh_cli(result: &UpdateCheckResult) -> bool {
    matches!(result.status, UpdateStatusKind::AuthRequired)
}

fn configured_public_updater_url(app: &AppHandle) -> &str {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|cfg| cfg.get("endpoints"))
        .and_then(|eps| eps.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(PUBLIC_UPDATER_MANIFEST_URL)
}

async fn probe_public_manifest_http_status(manifest_url: &str) -> Option<StatusCode> {
    let client = reqwest::Client::builder()
        .user_agent(UPDATER_USER_AGENT)
        .timeout(Duration::from_secs(10))
        .build()
        .ok()?;
    let resp = client
        .get(manifest_url)
        .header("Accept", "application/json")
        .send()
        .await
        .ok()?;
    Some(resp.status())
}

fn read_gh_cli_token() -> Option<String> {
    #[cfg(windows)]
    let candidates = ["gh", r"C:\Program Files\GitHub CLI\gh.exe"];
    #[cfg(not(windows))]
    let candidates = ["gh", "/opt/homebrew/bin/gh", "/usr/local/bin/gh"];

    for bin in candidates {
        let mut cmd = Command::new(bin);
        cmd.args(["auth", "token"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        if let Ok(out) = cmd.output()
            && out.status.success()
        {
            let token = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if !token.is_empty() {
                return Some(token);
            }
        }
    }
    None
}

fn match_release_asset_api_url<'a>(
    assets: &'a [GithubAsset],
    download_url: &Url,
) -> Option<&'a str> {
    let raw_url = download_url.as_str();
    if let Some(exact) = assets.iter().find(|a| a.browser_download_url == raw_url) {
        return Some(exact.url.as_str());
    }

    let filename = download_url
        .path_segments()
        .and_then(|mut segs| segs.next_back())
        .unwrap_or_default();
    if filename.is_empty() {
        return None;
    }
    let space_decoded = filename.replace("%20", " ");

    assets
        .iter()
        .find(|a| a.name == filename || a.name == space_decoded)
        .map(|a| a.url.as_str())
}

async fn fetch_latest_github_release(
    client: &reqwest::Client,
    token: &str,
) -> Result<Option<GithubRelease>, (UpdateStatusKind, String)> {
    let latest_url = format!(
        "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest"
    );
    let resp = client
        .get(&latest_url)
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| (UpdateStatusKind::Error, format!("GitHub API request failed: {e}")))?;

    if resp.status().is_success() {
        let release = resp
            .json::<GithubRelease>()
            .await
            .map_err(|e| (UpdateStatusKind::Error, format!("Invalid GitHub release JSON: {e}")))?;
        return Ok(Some(release));
    }

    if matches!(resp.status(), StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
        return Err((
            UpdateStatusKind::AuthRequired,
            format!("GitHub API authentication failed (HTTP {})", resp.status().as_u16()),
        ));
    }

    if resp.status() == StatusCode::NOT_FOUND {
        // Distinguish between inaccessible private repo vs accessible repo with no releases yet.
        let repo_url = format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}");
        let repo_resp = client
            .get(&repo_url)
            .bearer_auth(token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|e| (UpdateStatusKind::Error, format!("GitHub repo check failed: {e}")))?;

        if !repo_resp.status().is_success() {
            return Err((
                UpdateStatusKind::AuthRequired,
                "Repository is private or token lacks read access".to_owned(),
            ));
        }

        let list_url = format!(
            "https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases?per_page=10"
        );
        let list_resp = client
            .get(&list_url)
            .bearer_auth(token)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|e| (UpdateStatusKind::Error, format!("GitHub releases list failed: {e}")))?;

        if list_resp.status().is_success() {
            let releases = list_resp
                .json::<Vec<GithubRelease>>()
                .await
                .map_err(|e| (UpdateStatusKind::Error, format!("Invalid releases JSON: {e}")))?;
            let newest = releases.into_iter().find(|r| !r.draft);
            return Ok(newest);
        }
        return Ok(None);
    }

    Err((
        UpdateStatusKind::Error,
        format!("GitHub API returned HTTP {}", resp.status().as_u16()),
    ))
}

pub async fn check_github_update(app: &AppHandle, state: &AppState) -> UpdateCheckResult {
    let current_version = app.package_info().version.to_string();
    let settings_token = state
        .settings
        .read()
        .map(|s| s.github_update_token.clone())
        .unwrap_or_default();

    let (token_opt, auth_source) = resolve_github_token(&settings_token);

    if let Some(token) = token_opt {
        return check_authenticated_release(app, state, current_version, &token, auth_source).await;
    }

    // Try the unauthenticated public endpoint first to avoid spawning `gh` on public launches.
    let public_result = check_public_release(app, state, current_version.clone()).await;
    if should_fallback_to_gh_cli(&public_result)
        && let Ok(Some(gh_token)) = tauri::async_runtime::spawn_blocking(read_gh_cli_token).await
    {
        return check_authenticated_release(app, state, current_version, &gh_token, "gh-cli")
            .await;
    }

    public_result
}

async fn check_authenticated_release(
    app: &AppHandle,
    state: &AppState,
    current_version: String,
    token: &str,
    auth_source: &str,
) -> UpdateCheckResult {
    let client = match reqwest::Client::builder()
        .user_agent(UPDATER_USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(c) => c,
        Err(err) => {
            return UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                auth_source: auth_source.to_owned(),
                message: Some(format!("HTTP client initialization failed: {err}")),
            };
        }
    };

    let release = match fetch_latest_github_release(&client, token).await {
        Ok(Some(rel)) => rel,
        Ok(None) => {
            state.set_pending_update(None);
            return UpdateCheckResult {
                status: UpdateStatusKind::UpToDate,
                current_version: current_version.clone(),
                latest_version: Some(current_version),
                notes: None,
                pub_date: None,
                auth_source: auth_source.to_owned(),
                message: Some("no_releases_published".to_owned()),
            };
        }
        Err((kind, msg)) => {
            state.set_pending_update(None);
            return UpdateCheckResult {
                status: kind,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                auth_source: auth_source.to_owned(),
                message: Some(msg),
            };
        }
    };

    let Some(manifest_asset) = release.assets.iter().find(|a| a.name == "latest.json") else {
        state.set_pending_update(None);
        return UpdateCheckResult {
            status: UpdateStatusKind::UpToDate,
            current_version,
            latest_version: Some(release.tag_name),
            notes: None,
            pub_date: None,
            auth_source: auth_source.to_owned(),
            message: Some("missing_updater_manifest".to_owned()),
        };
    };

    let Ok(manifest_url) = Url::parse(&manifest_asset.url) else {
        return UpdateCheckResult {
            status: UpdateStatusKind::Error,
            current_version,
            latest_version: None,
            notes: None,
            pub_date: None,
            auth_source: auth_source.to_owned(),
            message: Some("Invalid updater manifest asset URL".to_owned()),
        };
    };

    let builder = match app.updater_builder().timeout(Duration::from_secs(25)).endpoints(vec![manifest_url]) {
        Ok(b) => b,
        Err(err) => {
            return UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                auth_source: auth_source.to_owned(),
                message: Some(err.to_string()),
            };
        }
    };

    let updater_res = builder
        .header("Authorization", format!("Bearer {token}"))
        .and_then(|b| b.header("Accept", "application/octet-stream"))
        .and_then(|b| b.header("X-GitHub-Api-Version", "2022-11-28"))
        .and_then(|b| b.header("User-Agent", UPDATER_USER_AGENT))
        .and_then(|b| b.build());

    let updater = match updater_res {
        Ok(u) => u,
        Err(err) => {
            return UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                auth_source: auth_source.to_owned(),
                message: Some(err.to_string()),
            };
        }
    };

    match updater.check().await {
        Ok(Some(mut update)) => {
            if let Some(asset_api_url) = match_release_asset_api_url(&release.assets, &update.download_url)
                && let Ok(parsed) = Url::parse(asset_api_url)
            {
                update.download_url = parsed;
            }
            let result = UpdateCheckResult {
                status: UpdateStatusKind::Available,
                current_version,
                latest_version: Some(update.version.clone()),
                notes: update.body.clone(),
                pub_date: update.date.map(|d| d.to_string()),
                auth_source: auth_source.to_owned(),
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
                auth_source: auth_source.to_owned(),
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
                auth_source: auth_source.to_owned(),
                message: Some(err.to_string()),
            }
        }
    }
}

async fn check_public_release(
    app: &AppHandle,
    state: &AppState,
    current_version: String,
) -> UpdateCheckResult {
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
                auth_source: "public".to_owned(),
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
                auth_source: "public".to_owned(),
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
                auth_source: "public".to_owned(),
                message: None,
            }
        }
        Err(err) => {
            state.set_pending_update(None);
            let msg = err.to_string();
            let (status, final_msg) = if is_auth_or_not_found_message(&msg) {
                (UpdateStatusKind::AuthRequired, msg)
            } else if matches!(err, tauri_plugin_updater::Error::ReleaseNotFound) {
                // `tauri-plugin-updater` maps non-2xx HTTP responses to `ReleaseNotFound` without
                // embedding the HTTP status code; probe once to distinguish 401/403/404 from 5xx.
                match probe_public_manifest_http_status(configured_public_updater_url(app)).await {
                    Some(code) if is_auth_or_not_found_status(code) => (
                        UpdateStatusKind::AuthRequired,
                        format!("Public update endpoint returned HTTP {}", code.as_u16()),
                    ),
                    Some(code) => (
                        UpdateStatusKind::Error,
                        format!("Public update endpoint returned HTTP {}", code.as_u16()),
                    ),
                    None => (UpdateStatusKind::Error, msg),
                }
            } else {
                (UpdateStatusKind::Error, msg)
            };

            UpdateCheckResult {
                status,
                current_version,
                latest_version: None,
                notes: None,
                pub_date: None,
                auth_source: "public".to_owned(),
                message: Some(final_msg),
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

    #[test]
    fn matches_asset_api_url_from_browser_download_url_or_encoded_name()
    -> Result<(), Box<dyn std::error::Error>> {
        let assets = vec![
            GithubAsset {
                name: "latest.json".to_owned(),
                url: "https://api.github.com/repos/Yasir-Alazmi/PinPane/releases/assets/101"
                    .to_owned(),
                browser_download_url:
                    "https://github.com/Yasir-Alazmi/PinPane/releases/download/v0.1.1/latest.json"
                        .to_owned(),
            },
            GithubAsset {
                name: "PinPane Setup.exe".to_owned(),
                url: "https://api.github.com/repos/Yasir-Alazmi/PinPane/releases/assets/102"
                    .to_owned(),
                browser_download_url:
                    "https://github.com/Yasir-Alazmi/PinPane/releases/download/v0.1.1/PinPane%20Setup.exe"
                        .to_owned(),
            },
        ];

        let encoded = Url::parse(
            "https://github.com/Yasir-Alazmi/PinPane/releases/download/v0.1.1/PinPane%20Setup.exe",
        )?;
        assert_eq!(
            match_release_asset_api_url(&assets, &encoded),
            Some("https://api.github.com/repos/Yasir-Alazmi/PinPane/releases/assets/102")
        );

        let fallback = Url::parse("https://example.org/other/path/latest.json")?;
        assert_eq!(
            match_release_asset_api_url(&assets, &fallback),
            Some("https://api.github.com/repos/Yasir-Alazmi/PinPane/releases/assets/101")
        );
        Ok(())
    }

    #[test]
    fn resolves_explicit_settings_token_before_fallbacks() {
        let (token, source) =
            resolve_explicit_token_with_env("  ghp_example_token_value  ", |_| {
                Some("env_should_not_override".to_owned())
            });
        assert_eq!(token.as_deref(), Some("ghp_example_token_value"));
        assert_eq!(source, "settings");
    }

    #[test]
    fn prefers_public_source_when_no_explicit_token_configured() {
        let (token, source) = resolve_explicit_token_with_env("   ", |_| None);
        assert_eq!(token, None);
        assert_eq!(source, "public");

        let (env_token, env_source) = resolve_explicit_token_with_env("", |key| {
            if key == "PINPANE_GITHUB_TOKEN" {
                Some("  env_pat_value  ".to_owned())
            } else {
                None
            }
        });
        assert_eq!(env_token.as_deref(), Some("env_pat_value"));
        assert_eq!(env_source, "env");
    }

    #[test]
    fn gh_cli_fallback_only_triggers_on_401_403_404() {
        assert!(is_auth_or_not_found_status(StatusCode::UNAUTHORIZED));
        assert!(is_auth_or_not_found_status(StatusCode::FORBIDDEN));
        assert!(is_auth_or_not_found_status(StatusCode::NOT_FOUND));
        assert!(!is_auth_or_not_found_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(!is_auth_or_not_found_status(StatusCode::OK));

        assert!(is_auth_or_not_found_message("HTTP status client error (404 Not Found)"));
        assert!(is_auth_or_not_found_message("HTTP 401 unauthorized"));
        assert!(is_auth_or_not_found_message("HTTP 403 forbidden"));
        assert!(!is_auth_or_not_found_message("connection timed out"));

        let make_result = |status| UpdateCheckResult {
            status,
            current_version: "0.2.0".to_owned(),
            latest_version: None,
            notes: None,
            pub_date: None,
            auth_source: "public".to_owned(),
            message: None,
        };
        assert!(should_fallback_to_gh_cli(&make_result(UpdateStatusKind::AuthRequired)));
        assert!(!should_fallback_to_gh_cli(&make_result(UpdateStatusKind::Error)));
        assert!(!should_fallback_to_gh_cli(&make_result(UpdateStatusKind::UpToDate)));
        assert!(!should_fallback_to_gh_cli(&make_result(UpdateStatusKind::Available)));
    }
}
