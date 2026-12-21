use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use doc_core::{AtomicFileWriter, DocError, DocResult, DocumentFormat, DocumentMeta, SafeArchiveGuard};
use pack_sdk::{
    FORMAT_CONVERTER_PACK_ID, IMAGE_STUDIO_PACK_ID, OFFICE_PACK_ID, OfficeConvertConfig,
    OfficeConvertResult, OfficeExtractTextResult, PDF_STUDIO_PACK_ID, PROTOCOL_VERSION,
    PackHandshake, PackKind, PackMethod, PackProgressEvent, PackProgressPhase, PackRequest,
    PackResponse, PackRuntimeState, PackStatusInfo, PacksManifest, SHEET_EDITOR_PACK_ID,
    TEXT_EDITOR_PACK_ID, current_platform_key,
    office_cache_key_for_path, office_cached_pdf_path, platform_binary_name, verify_sha256_hex,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

const GITHUB_OWNER: &str = "Yasir-Alazmi";
const GITHUB_REPO: &str = "PinPane";
const PACKS_HTTP_USER_AGENT: &str = "PinPane-Packs/0.3";
const SIDECAR_IDLE_TIMEOUT: Duration = Duration::from_secs(15);
const WATCHDOG_POLL_INTERVAL: Duration = Duration::from_secs(2);
const MAX_UNPACKED_PACK_BYTES: u64 = 512 * 1024 * 1024;
const PROGRESS_EMIT_INTERVAL_BYTES: u64 = 65_536;
const REGISTRY_FILENAME: &str = "installed-packs.json";
const OFFICE_BINARY_BASE: &str = "pinpane-pack-office";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledSidecarRecord {
    pub version: String,
    pub enabled: bool,
    pub binary_path: PathBuf,
    pub installed_bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub supported_extensions: Vec<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PackRegistryFile {
    pub text_editor_enabled: bool,
    pub office_sideload_enabled: bool,
    pub office_pack: Option<InstalledSidecarRecord>,
}

impl Default for PackRegistryFile {
    fn default() -> Self {
        Self {
            text_editor_enabled: true,
            office_sideload_enabled: true,
            office_pack: None,
        }
    }
}

struct SidecarRuntime {
    child: Child,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_req_id: u64,
    last_used_at: Instant,
    pid: u32,
}

impl SidecarRuntime {
    fn spawn(bin_path: &Path) -> Result<Self, String> {
        let mut cmd = Command::new(bin_path);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        configure_background_command(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| {
            format!(
                "Failed spawning Office sidecar at {}: {err}",
                bin_path.display()
            )
        })?;
        let pid = child.id();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Office sidecar stdin pipe unavailable".to_owned())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Office sidecar stdout pipe unavailable".to_owned())?;

        let mut runtime = Self {
            child,
            stdin: BufWriter::new(stdin),
            stdout: BufReader::new(stdout),
            next_req_id: 1,
            last_used_at: Instant::now(),
            pid,
        };

        let handshake: PackHandshake = runtime.call(PackMethod::Handshake)?;
        if handshake.pack_id != OFFICE_PACK_ID || handshake.protocol_version != PROTOCOL_VERSION {
            runtime.shutdown_best_effort();
            return Err(format!(
                "Incompatible Office sidecar handshake (id={}, protocol={})",
                handshake.pack_id, handshake.protocol_version
            ));
        }

        runtime.last_used_at = Instant::now();
        Ok(runtime)
    }

    fn call<T: serde::de::DeserializeOwned>(&mut self, method: PackMethod) -> Result<T, String> {
        self.last_used_at = Instant::now();
        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.saturating_add(1);

        let request = PackRequest { id: req_id, method };
        serde_json::to_writer(&mut self.stdin, &request)
            .map_err(|e| format!("Failed serializing sidecar RPC request: {e}"))?;
        self.stdin
            .write_all(b"\n")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("Failed writing to Office sidecar stdin: {e}"))?;

        let mut line = String::new();
        let read = self
            .stdout
            .read_line(&mut line)
            .map_err(|e| format!("Failed reading from Office sidecar stdout: {e}"))?;
        if read == 0 {
            return Err("Office sidecar exited before sending RPC response".to_owned());
        }

        let resp: PackResponse = serde_json::from_str(line.trim())
            .map_err(|e| format!("Invalid JSON-RPC response from Office sidecar: {e}"))?;
        if resp.id != req_id {
            return Err(format!(
                "Sidecar RPC ID mismatch: expected {req_id}, got {}",
                resp.id
            ));
        }

        self.last_used_at = Instant::now();

        if !resp.ok {
            let detail = resp
                .error
                .map_or_else(|| "Unknown sidecar RPC error".to_owned(), |e| e.message);
            return Err(detail);
        }

        let result_val = resp
            .result
            .ok_or_else(|| "Sidecar RPC succeeded with empty result".to_owned())?;
        serde_json::from_value(result_val)
            .map_err(|e| format!("Failed decoding sidecar RPC payload: {e}"))
    }

    fn shutdown_best_effort(&mut self) {
        let req = PackRequest {
            id: self.next_req_id,
            method: PackMethod::Shutdown,
        };
        if serde_json::to_writer(&mut self.stdin, &req).is_ok()
            && self.stdin.write_all(b"\n").is_ok()
            && self.stdin.flush().is_ok()
        {
            let mut line = String::new();
            let _ = self.stdout.read_line(&mut line);
        }

        for _ in 0..10 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug, Clone)]
enum OfficeResolution {
    Missing,
    Disabled,
    Ready { binary_path: PathBuf },
}

pub struct PackManager {
    core_version: String,
    config_dir: PathBuf,
    packs_dir: PathBuf,
    pub office_cache_dir: PathBuf,
    exe_dir: Option<PathBuf>,
    registry: RwLock<PackRegistryFile>,
    remote_catalog: RwLock<Option<PacksManifest>>,
    office_downloading: AtomicBool,
    office_last_error: RwLock<Option<String>>,
    office_runtime: Arc<Mutex<Option<SidecarRuntime>>>,
    watchdog_active: Arc<AtomicBool>,
    install_lock: tauri::async_runtime::Mutex<()>,
}

impl PackManager {
    #[must_use]
    pub fn initialize(
        core_version: String,
        config_dir: PathBuf,
        app_data_dir: PathBuf,
        office_cache_dir: PathBuf,
    ) -> Self {
        let registry = load_registry(&config_dir);
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Self {
            core_version,
            config_dir,
            packs_dir: app_data_dir.join("packs"),
            office_cache_dir,
            exe_dir,
            registry: RwLock::new(registry),
            remote_catalog: RwLock::new(None),
            office_downloading: AtomicBool::new(false),
            office_last_error: RwLock::new(None),
            office_runtime: Arc::new(Mutex::new(None)),
            watchdog_active: Arc::new(AtomicBool::new(false)),
            install_lock: tauri::async_runtime::Mutex::new(()),
        }
    }

    #[must_use]
    pub fn is_text_editor_enabled(&self) -> bool {
        self.registry
            .read()
            .map(|r| r.text_editor_enabled)
            .unwrap_or(true)
    }

    /// Return ordered pack status entries for the UI Packs Manager and pre-flight gates.
    #[must_use]
    pub fn list_packs(&self) -> Vec<PackStatusInfo> {
        let reg = self
            .registry
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let catalog = self
            .remote_catalog
            .read()
            .map(|g| g.clone())
            .unwrap_or(None);
        let office_error = self
            .office_last_error
            .read()
            .map(|g| g.clone())
            .unwrap_or(None);
        let office_pid = self
            .office_runtime
            .lock()
            .ok()
            .and_then(|mut g| {
                if let Some(rt) = g.as_mut() {
                    if let Ok(Some(_)) = rt.child.try_wait() {
                        *g = None;
                        return None;
                    }
                    Some(rt.pid)
                } else {
                    None
                }
            });

        let office_remote = catalog
            .as_ref()
            .and_then(|m| m.find_pack(OFFICE_PACK_ID))
            .cloned();
        let office_artifact = office_remote
            .as_ref()
            .and_then(|e| e.platforms.get(current_platform_key()));

        let managed_office = reg
            .office_pack
            .as_ref()
            .filter(|rec| rec.binary_path.is_file());
        let sideloaded_office = if managed_office.is_none() {
            self.find_sideloaded_office_binary()
        } else {
            None
        };

        let (office_installed, office_enabled, office_version, office_bytes, office_exts, office_caps) =
            if let Some(rec) = managed_office {
                (
                    true,
                    rec.enabled,
                    Some(rec.version.clone()),
                    rec.installed_bytes,
                    non_empty_or(rec.supported_extensions.clone(), default_office_exts()),
                    non_empty_or(rec.capabilities.clone(), default_office_caps()),
                )
            } else if let Some((_path, bytes)) = sideloaded_office {
                (
                    true,
                    reg.office_sideload_enabled,
                    Some("sideload".to_owned()),
                    bytes,
                    default_office_exts(),
                    default_office_caps(),
                )
            } else {
                (
                    false,
                    false,
                    None,
                    0,
                    default_office_exts(),
                    default_office_caps(),
                )
            };

        let office_downloading = self.office_downloading.load(Ordering::SeqCst);
        let office_state = if office_downloading {
            PackRuntimeState::Downloading
        } else if !office_installed {
            if office_error.is_some() {
                PackRuntimeState::Error
            } else {
                PackRuntimeState::NotInstalled
            }
        } else if !office_enabled {
            PackRuntimeState::Disabled
        } else if office_pid.is_some() {
            PackRuntimeState::Running
        } else if office_error.is_some() {
            PackRuntimeState::Error
        } else {
            PackRuntimeState::InstalledIdle
        };

        vec![
            PackStatusInfo {
                id: TEXT_EDITOR_PACK_ID.to_owned(),
                kind: PackKind::BuiltinLazy,
                version: Some(self.core_version.clone()),
                remote_version: None,
                installed: true,
                enabled: reg.text_editor_enabled,
                state: if reg.text_editor_enabled {
                    PackRuntimeState::InstalledIdle
                } else {
                    PackRuntimeState::Disabled
                },
                pid: None,
                installed_bytes: 0,
                download_bytes: None,
                supported_extensions: vec![
                    "md", "markdown", "txt", "json", "toml", "yaml", "yml", "log", "ini", "conf",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
                capabilities: vec![
                    "codemirror6",
                    "bidi",
                    "splitMarkdown",
                    "jsonValidation",
                    "safeWorkingCopy",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
                error: None,
            },
            PackStatusInfo {
                id: OFFICE_PACK_ID.to_owned(),
                kind: PackKind::SidecarBinary,
                version: office_version,
                remote_version: office_remote.as_ref().map(|e| e.version.clone()),
                installed: office_installed,
                enabled: office_enabled,
                state: office_state,
                pid: office_pid,
                installed_bytes: office_bytes,
                download_bytes: office_artifact.map(|a| a.download_bytes),
                supported_extensions: office_exts,
                capabilities: office_caps,
                error: office_error,
            },
            coming_soon_pack(
                PDF_STUDIO_PACK_ID,
                &["pdf"],
                &["annotations", "pageReorder", "mergeSplit", "redaction"],
            ),
            coming_soon_pack(
                SHEET_EDITOR_PACK_ID,
                &["xlsx", "xlsm", "xlsb", "xls", "ods", "csv", "tsv"],
                &["cellEdit", "formulaBar", "xlsxSave"],
            ),
            coming_soon_pack(
                IMAGE_STUDIO_PACK_ID,
                &["png", "jpg", "jpeg", "webp", "bmp", "gif"],
                &["crop", "rotateSave", "draw", "ocr"],
            ),
            coming_soon_pack(
                FORMAT_CONVERTER_PACK_ID,
                &["pdf", "docx", "pptx", "xlsx", "png", "jpg", "webp", "md", "html"],
                &["offlineBatchConvert", "pdfExport"],
            ),
        ]
    }

    /// Fetch `packs-manifest.json` from GitHub Releases (`v<core>` with fallback to `latest`).
    pub async fn refresh_catalog(
        &self,
        settings_token: &str,
        app: Option<&AppHandle>,
    ) -> Result<Vec<PackStatusInfo>, String> {
        let client = reqwest::Client::builder()
            .user_agent(PACKS_HTTP_USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("HTTP client initialization failed: {e}"))?;

        let version_url = format!(
            "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/download/v{}/packs-manifest.json",
            self.core_version
        );
        let latest_url = format!(
            "https://github.com/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest/download/packs-manifest.json"
        );

        let (explicit_token, _) = crate::updater::resolve_github_token(settings_token);
        let manifest = fetch_manifest_with_fallback(
            &client,
            &[version_url.as_str(), latest_url.as_str()],
            explicit_token.as_deref(),
        )
        .await?;

        if let Ok(mut guard) = self.remote_catalog.write() {
            *guard = Some(manifest);
        }
        self.clear_office_error();

        let packs = self.list_packs();
        if let Some(app_handle) = app {
            let _ = app_handle.emit("app://packs-changed", &packs);
        }
        Ok(packs)
    }

    /// Download, verify SHA-256, safely extract, healthcheck, and register an optional pack.
    pub async fn install_pack(
        &self,
        pack_id: &str,
        settings_token: &str,
        app: &AppHandle,
    ) -> Result<PackStatusInfo, String> {
        if pack_id == TEXT_EDITOR_PACK_ID {
            return self
                .find_pack_status(TEXT_EDITOR_PACK_ID)
                .ok_or_else(|| "Text editor pack status missing".to_owned());
        }
        if pack_id != OFFICE_PACK_ID {
            return Err(format!("Pack '{pack_id}' is not installable yet."));
        }

        let _install_guard = self.install_lock.lock().await;
        self.office_downloading.store(true, Ordering::SeqCst);
        self.clear_office_error();
        self.emit_packs_changed(app);

        let res = self.install_office_pack_inner(settings_token, app).await;
        self.office_downloading.store(false, Ordering::SeqCst);

        match res {
            Ok(status) => {
                self.emit_packs_changed(app);
                Ok(status)
            }
            Err(err) => {
                self.set_office_error(Some(err.clone()));
                emit_progress(
                    app,
                    OFFICE_PACK_ID,
                    PackProgressPhase::Error,
                    0,
                    None,
                    Some(err.clone()),
                );
                self.emit_packs_changed(app);
                Err(err)
            }
        }
    }

    async fn install_office_pack_inner(
        &self,
        settings_token: &str,
        app: &AppHandle,
    ) -> Result<PackStatusInfo, String> {
        let remote_entry = {
            let existing = self
                .remote_catalog
                .read()
                .ok()
                .and_then(|g| g.as_ref().and_then(|m| m.find_pack(OFFICE_PACK_ID).cloned()));
            if let Some(found) = existing {
                found
            } else {
                let _ = self.refresh_catalog(settings_token, Some(app)).await?;
                self.remote_catalog
                    .read()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|m| m.find_pack(OFFICE_PACK_ID).cloned()))
                    .ok_or_else(|| {
                        format!("Pack '{OFFICE_PACK_ID}' not found in remote pack catalog")
                    })?
            }
        };

        if remote_entry.protocol_version != PROTOCOL_VERSION {
            return Err(format!(
                "Incompatible remote pack protocol version {} (expected {PROTOCOL_VERSION})",
                remote_entry.protocol_version
            ));
        }

        let platform = current_platform_key();
        let artifact = remote_entry.platforms.get(platform).cloned().ok_or_else(|| {
            format!("No '{OFFICE_PACK_ID}' binary artifact available for platform '{platform}'")
        })?;

        let pack_root = self.packs_dir.join(OFFICE_PACK_ID);
        fs::create_dir_all(&pack_root)
            .map_err(|e| format!("Failed creating packs directory: {e}"))?;

        let part_path = pack_root.join(format!(".download-{}.zip.part", remote_entry.version));
        let staging_dir = pack_root.join(format!(".staging-{}", remote_entry.version));
        if staging_dir.exists() {
            let _ = fs::remove_dir_all(&staging_dir);
        }

        emit_progress(
            app,
            OFFICE_PACK_ID,
            PackProgressPhase::Downloading,
            0,
            Some(artifact.download_bytes),
            None,
        );

        let dl_res = download_pack_zip_to_part(
            &artifact.url,
            &part_path,
            artifact.download_bytes,
            settings_token,
            app,
        )
        .await;
        if let Err(err) = dl_res {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }

        let downloaded_total = fs::metadata(&part_path)
            .map(|m| m.len())
            .unwrap_or(artifact.download_bytes);
        emit_progress(
            app,
            OFFICE_PACK_ID,
            PackProgressPhase::Verifying,
            downloaded_total,
            Some(downloaded_total),
            None,
        );

        let part_verify = part_path.clone();
        let expected_sha = artifact.sha256.clone();
        let verified_sha = tauri::async_runtime::spawn_blocking(move || {
            verify_sha256_hex(&part_verify, &expected_sha).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("SHA-256 verification task failed: {e}"))?;
        let verified_sha = match verified_sha {
            Ok(sha) => sha,
            Err(err) => {
                let _ = fs::remove_file(&part_path);
                return Err(err);
            }
        };

        emit_progress(
            app,
            OFFICE_PACK_ID,
            PackProgressPhase::Extracting,
            downloaded_total,
            Some(downloaded_total),
            None,
        );

        let part_extract = part_path.clone();
        let staging_extract = staging_dir.clone();
        let expected_bin = artifact.binary_name.clone();
        let extract_res = tauri::async_runtime::spawn_blocking(move || {
            extract_and_verify_sidecar(&part_extract, &staging_extract, &expected_bin)
        })
        .await
        .map_err(|e| format!("Extraction task failed: {e}"))?;

        let _ = fs::remove_file(&part_path);
        let (staged_bin_rel, installed_bytes, handshake) = match extract_res {
            Ok(ok) => ok,
            Err(err) => {
                let _ = fs::remove_dir_all(&staging_dir);
                return Err(err);
            }
        };

        self.stop_office_sidecar_internal();

        let final_version_dir = pack_root.join(&remote_entry.version);
        if final_version_dir.exists() {
            fs::remove_dir_all(&final_version_dir)
                .map_err(|e| format!("Failed replacing existing pack version dir: {e}"))?;
        }
        fs::rename(&staging_dir, &final_version_dir)
            .map_err(|e| format!("Failed activating extracted pack directory: {e}"))?;

        // Clean any older version folders under packs/office-engine.
        if let Ok(entries) = fs::read_dir(&pack_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path != final_version_dir && path.is_dir() {
                    let _ = fs::remove_dir_all(path);
                }
            }
        }

        let final_bin_path = final_version_dir.join(staged_bin_rel);
        let record = InstalledSidecarRecord {
            version: remote_entry.version,
            enabled: true,
            binary_path: final_bin_path,
            installed_bytes,
            sha256: verified_sha,
            supported_extensions: non_empty_or(
                handshake.supported_extensions,
                non_empty_or(remote_entry.supported_extensions, default_office_exts()),
            ),
            capabilities: non_empty_or(
                handshake.capabilities,
                non_empty_or(remote_entry.capabilities, default_office_caps()),
            ),
        };

        self.update_and_persist_registry(|reg| {
            reg.office_pack = Some(record);
            reg.office_sideload_enabled = true;
        })?;

        emit_progress(
            app,
            OFFICE_PACK_ID,
            PackProgressPhase::Ready,
            downloaded_total,
            Some(downloaded_total),
            None,
        );

        self.find_pack_status(OFFICE_PACK_ID)
            .ok_or_else(|| "Installed Office pack status unavailable".to_owned())
    }

    pub fn uninstall_pack(&self, pack_id: &str, app: &AppHandle) -> Result<PackStatusInfo, String> {
        if pack_id == TEXT_EDITOR_PACK_ID {
            return Err("Built-in text editor pack cannot be uninstalled; disable it instead.".to_owned());
        }
        if pack_id != OFFICE_PACK_ID {
            return Err(format!("Pack '{pack_id}' is not installed."));
        }

        self.stop_office_sidecar_internal();
        let pack_root = self.packs_dir.join(OFFICE_PACK_ID);
        if pack_root.exists() {
            fs::remove_dir_all(&pack_root)
                .map_err(|e| format!("Failed removing installed pack files: {e}"))?;
        }

        self.update_and_persist_registry(|reg| {
            reg.office_pack = None;
        })?;
        self.clear_office_error();
        self.emit_packs_changed(app);

        self.find_pack_status(OFFICE_PACK_ID)
            .ok_or_else(|| "Office pack status unavailable".to_owned())
    }

    pub fn set_pack_enabled(
        &self,
        pack_id: &str,
        enabled: bool,
        app: &AppHandle,
    ) -> Result<PackStatusInfo, String> {
        match pack_id {
            TEXT_EDITOR_PACK_ID => {
                self.update_and_persist_registry(|reg| {
                    reg.text_editor_enabled = enabled;
                })?;
                self.emit_packs_changed(app);
                self.find_pack_status(TEXT_EDITOR_PACK_ID)
                    .ok_or_else(|| "Text editor pack status missing".to_owned())
            }
            OFFICE_PACK_ID => {
                let has_managed = self
                    .registry
                    .read()
                    .ok()
                    .and_then(|r| r.office_pack.as_ref().map(|p| p.binary_path.is_file()))
                    .unwrap_or(false);
                let has_sideload = self.find_sideloaded_office_binary().is_some();

                if !has_managed && !has_sideload {
                    return Err("PACK_REQUIRED:office-engine".to_owned());
                }

                if !enabled {
                    self.stop_office_sidecar_internal();
                }

                self.update_and_persist_registry(|reg| {
                    if let Some(rec) = reg.office_pack.as_mut() {
                        rec.enabled = enabled;
                    }
                    reg.office_sideload_enabled = enabled;
                })?;
                self.clear_office_error();
                self.emit_packs_changed(app);
                self.find_pack_status(OFFICE_PACK_ID)
                    .ok_or_else(|| "Office pack status missing".to_owned())
            }
            _ => Err(format!("Pack '{pack_id}' cannot be toggled yet.")),
        }
    }

    pub fn stop_pack_runtime(&self, pack_id: &str, app: &AppHandle) -> Result<PackStatusInfo, String> {
        if pack_id != OFFICE_PACK_ID {
            return self
                .find_pack_status(pack_id)
                .ok_or_else(|| format!("Unknown pack '{pack_id}'"));
        }
        self.stop_office_sidecar_internal();
        self.emit_packs_changed(app);
        self.find_pack_status(OFFICE_PACK_ID)
            .ok_or_else(|| "Office pack status unavailable".to_owned())
    }

    /// Cleanly terminate any running pack sidecars (window close, tray Quit, Drop).
    pub fn shutdown_all(&self) {
        self.stop_office_sidecar_internal();
    }

    /// Clear Core's converted Office PDF cache directory without loading `engine-office`.
    pub fn clear_office_cache(&self) -> DocResult<u64> {
        if !self.office_cache_dir.exists() {
            return Ok(0);
        }
        let mut freed: u64 = 0;
        for entry in fs::read_dir(&self.office_cache_dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_file() && fs::remove_file(entry.path()).is_ok() {
                freed = freed.saturating_add(meta.len());
            }
        }
        Ok(freed)
    }

    /// Inspect and optionally convert an Office file using cache-first Core lookup or lazy sidecar RPC.
    pub fn open_office_document(
        &self,
        doc_id: &str,
        path: &Path,
        cfg: &OfficeConvertConfig,
        pdf_actor: &engine_pdf::PdfActorHandle,
        app: Option<&AppHandle>,
    ) -> Result<(DocumentMeta, Option<PathBuf>), String> {
        let format = DocumentFormat::from_path(path).ok_or_else(|| {
            format!(
                "Unsupported Office file format: {}",
                path.display()
            )
        })?;
        if !matches!(
            format,
            DocumentFormat::Docx | DocumentFormat::Pptx | DocumentFormat::Doc | DocumentFormat::Ppt
        ) {
            return Err(format!("Not an Office format: {format:?}"));
        }

        let sidecar_bin = match self.resolve_office_execution() {
            OfficeResolution::Missing => return Err("PACK_REQUIRED:office-engine".to_owned()),
            OfficeResolution::Disabled => return Err("PACK_DISABLED:office-engine".to_owned()),
            OfficeResolution::Ready { binary_path } => binary_path,
        };

        if format.is_ooxml_archive() {
            SafeArchiveGuard::default()
                .validate_path(path)
                .map_err(|e| e.to_string())?;

            // Cache-first fast path: if converted PDF already exists on disk, skip spawning sidecar!
            if let Ok(cache_key) = office_cache_key_for_path(path, cfg) {
                let cached_pdf = office_cached_pdf_path(&self.office_cache_dir, &cache_key);
                if cached_pdf.is_file() {
                    let pdf_meta = pdf_actor
                        .open_document(doc_id.to_owned(), cached_pdf.clone())
                        .map_err(|e| e.to_string())?;
                    let is_rtl_hint = pdf_actor
                        .extract_page_text(doc_id.to_owned(), 0)
                        .ok()
                        .is_some_and(|txt| {
                            txt.chars()
                                .take(500)
                                .any(|c| ('\u{0590}'..='\u{06FF}').contains(&c))
                        });
                    let file_size_bytes = fs::metadata(path).map_err(|e| e.to_string())?.len();
                    let title = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Document")
                        .to_owned();
                    let meta = DocumentMeta {
                        id: doc_id.to_owned(),
                        path: path.to_string_lossy().into_owned(),
                        title,
                        format,
                        page_count: pdf_meta.page_count,
                        sheet_names: Vec::new(),
                        is_rtl_hint,
                        file_size_bytes,
                        page_dimensions: pdf_meta.page_dimensions,
                    };
                    return Ok((meta, Some(cached_pdf)));
                }
            }

            let mut meta: DocumentMeta = self.call_office_rpc(
                &sidecar_bin,
                PackMethod::OfficeInspect {
                    doc_id: doc_id.to_owned(),
                    path: path.to_path_buf(),
                },
                app,
            )?;
            let convert_res: OfficeConvertResult = self.call_office_rpc(
                &sidecar_bin,
                PackMethod::OfficeConvertToPdf {
                    path: path.to_path_buf(),
                    cache_dir: self.office_cache_dir.clone(),
                    config: cfg.clone(),
                },
                app,
            )?;
            if let Ok(pdf_meta) = pdf_actor.open_document(doc_id.to_owned(), convert_res.pdf_path.clone())
            {
                meta.page_count = pdf_meta.page_count;
                meta.page_dimensions = pdf_meta.page_dimensions;
            }
            return Ok((meta, Some(convert_res.pdf_path)));
        }

        let meta: DocumentMeta = self.call_office_rpc(
            &sidecar_bin,
            PackMethod::OfficeInspect {
                doc_id: doc_id.to_owned(),
                path: path.to_path_buf(),
            },
            app,
        )?;
        Ok((meta, None))
    }

    pub fn extract_office_text(
        &self,
        path: &Path,
        app: Option<&AppHandle>,
    ) -> Result<String, String> {
        let sidecar_bin = match self.resolve_office_execution() {
            OfficeResolution::Missing => return Err("PACK_REQUIRED:office-engine".to_owned()),
            OfficeResolution::Disabled => return Err("PACK_DISABLED:office-engine".to_owned()),
            OfficeResolution::Ready { binary_path } => binary_path,
        };
        let res: OfficeExtractTextResult = self.call_office_rpc(
            &sidecar_bin,
            PackMethod::OfficeExtractText {
                path: path.to_path_buf(),
            },
            app,
        )?;
        Ok(res.text)
    }

    fn call_office_rpc<T: serde::de::DeserializeOwned>(
        &self,
        bin_path: &Path,
        method: PackMethod,
        app: Option<&AppHandle>,
    ) -> Result<T, String> {
        let mut spawned_now = false;
        let result = {
            let mut guard = self
                .office_runtime
                .lock()
                .map_err(|_| "Office sidecar lock poisoned".to_owned())?;

            let needs_spawn = match guard.as_mut() {
                Some(rt) => matches!(rt.child.try_wait(), Ok(Some(_))),
                None => true,
            };
            if needs_spawn {
                *guard = Some(SidecarRuntime::spawn(bin_path)?);
                spawned_now = true;
            }

            let rt = guard
                .as_mut()
                .ok_or_else(|| "Office sidecar unavailable".to_owned())?;
            let call_res = rt.call(method);
            if call_res.is_err() {
                rt.shutdown_best_effort();
                *guard = None;
            }
            call_res
        };

        if spawned_now && let Some(app_handle) = app {
            self.emit_packs_changed(app_handle);
            self.ensure_idle_watchdog(app_handle.clone());
        }
        if result.is_err()
            && let Some(app_handle) = app
        {
            self.emit_packs_changed(app_handle);
        }

        result
    }

    fn ensure_idle_watchdog(&self, app: AppHandle) {
        if self.watchdog_active.swap(true, Ordering::SeqCst) {
            return;
        }
        let runtime_arc = Arc::clone(&self.office_runtime);
        let active_flag = Arc::clone(&self.watchdog_active);

        std::thread::spawn(move || {
            loop {
                std::thread::sleep(WATCHDOG_POLL_INTERVAL);
                let mut did_shutdown = false;
                let mut should_exit = false;

                if let Ok(mut guard) = runtime_arc.try_lock() {
                    if let Some(rt) = guard.as_mut() {
                        if let Ok(Some(_)) = rt.child.try_wait() {
                            *guard = None;
                            did_shutdown = true;
                            should_exit = true;
                        } else if rt.last_used_at.elapsed() >= SIDECAR_IDLE_TIMEOUT {
                            rt.shutdown_best_effort();
                            *guard = None;
                            did_shutdown = true;
                            should_exit = true;
                        }
                    } else {
                        should_exit = true;
                    }
                }

                if did_shutdown {
                    use tauri::Manager as _;
                    if let Some(state) = app.try_state::<crate::state::AppState>() {
                        let packs = state.packs.list_packs();
                        let _ = app.emit("app://packs-changed", packs);
                    }
                }
                if should_exit {
                    active_flag.store(false, Ordering::SeqCst);
                    // Re-check once in case a concurrent spawn set runtime right before clearing flag.
                    let rearmed = runtime_arc
                        .try_lock()
                        .map(|g| g.is_some())
                        .unwrap_or(false);
                    if rearmed && !active_flag.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    break;
                }
            }
        });
    }

    fn stop_office_sidecar_internal(&self) {
        if let Ok(mut guard) = self.office_runtime.lock()
            && let Some(mut rt) = guard.take()
        {
            rt.shutdown_best_effort();
        }
    }

    fn resolve_office_execution(&self) -> OfficeResolution {
        let reg = self
            .registry
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        if let Some(rec) = reg.office_pack
            && rec.binary_path.is_file()
        {
            if rec.enabled {
                return OfficeResolution::Ready {
                    binary_path: rec.binary_path,
                };
            }
            return OfficeResolution::Disabled;
        }

        if let Some((path, _)) = self.find_sideloaded_office_binary() {
            if reg.office_sideload_enabled {
                return OfficeResolution::Ready { binary_path: path };
            }
            return OfficeResolution::Disabled;
        }

        OfficeResolution::Missing
    }

    #[must_use]
    fn find_sideloaded_office_binary(&self) -> Option<(PathBuf, u64)> {
        let bin_name = platform_binary_name(OFFICE_BINARY_BASE);
        let mut candidates = Vec::new();
        if let Some(env_dir) = std::env::var_os("PINPANE_PACKS_DIR") {
            let base = PathBuf::from(env_dir);
            candidates.push(base.join(OFFICE_PACK_ID).join(&bin_name));
            candidates.push(base.join(&bin_name));
        }
        if let Some(exe_dir) = &self.exe_dir {
            let base = exe_dir.join("packs");
            candidates.push(base.join(OFFICE_PACK_ID).join(&bin_name));
            candidates.push(base.join(&bin_name));
        }
        for path in candidates {
            if path.is_file()
                && let Ok(meta) = fs::metadata(&path)
            {
                return Some((path, meta.len()));
            }
        }
        None
    }

    fn find_pack_status(&self, pack_id: &str) -> Option<PackStatusInfo> {
        self.list_packs().into_iter().find(|p| p.id == pack_id)
    }

    fn emit_packs_changed(&self, app: &AppHandle) {
        let _ = app.emit("app://packs-changed", self.list_packs());
    }

    fn clear_office_error(&self) {
        self.set_office_error(None);
    }

    fn set_office_error(&self, err: Option<String>) {
        if let Ok(mut guard) = self.office_last_error.write() {
            *guard = err;
        }
    }

    fn update_and_persist_registry<F>(&self, mutator: F) -> Result<(), String>
    where
        F: FnOnce(&mut PackRegistryFile),
    {
        let snapshot = {
            let mut guard = self
                .registry
                .write()
                .map_err(|_| "Pack registry lock poisoned".to_owned())?;
            mutator(&mut guard);
            guard.clone()
        };
        save_registry(&self.config_dir, &snapshot).map_err(|e| e.to_string())
    }
}

impl Drop for PackManager {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

fn coming_soon_pack(id: &str, exts: &[&str], caps: &[&str]) -> PackStatusInfo {
    PackStatusInfo {
        id: id.to_owned(),
        kind: PackKind::ComingSoon,
        version: None,
        remote_version: None,
        installed: false,
        enabled: false,
        state: PackRuntimeState::NotInstalled,
        pid: None,
        installed_bytes: 0,
        download_bytes: None,
        supported_extensions: exts.iter().map(|s| (*s).to_owned()).collect(),
        capabilities: caps.iter().map(|s| (*s).to_owned()).collect(),
        error: None,
    }
}

fn default_office_exts() -> Vec<String> {
    ["docx", "pptx", "doc", "ppt"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn default_office_caps() -> Vec<String> {
    ["inspect", "convertToPdf", "extractText"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn non_empty_or(items: Vec<String>, fallback: Vec<String>) -> Vec<String> {
    if items.is_empty() { fallback } else { items }
}

fn registry_path(config_dir: &Path) -> PathBuf {
    config_dir.join(REGISTRY_FILENAME)
}

fn load_registry(config_dir: &Path) -> PackRegistryFile {
    let path = registry_path(config_dir);
    let Ok(raw) = fs::read_to_string(path) else {
        return PackRegistryFile::default();
    };
    serde_json::from_str::<PackRegistryFile>(&raw).unwrap_or_default()
}

fn save_registry(config_dir: &Path, registry: &PackRegistryFile) -> DocResult<()> {
    fs::create_dir_all(config_dir)?;
    let path = registry_path(config_dir);
    let json = serde_json::to_string_pretty(registry).map_err(|e| DocError::EngineFailure {
        detail: format!("Failed serializing pack registry: {e}"),
    })?;
    AtomicFileWriter::write_atomic(&path, json.as_bytes(), false)?;
    Ok(())
}

fn configure_background_command(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

fn emit_progress(
    app: &AppHandle,
    pack_id: &str,
    phase: PackProgressPhase,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    message: Option<String>,
) {
    let _ = app.emit(
        "app://pack-progress",
        PackProgressEvent {
            pack_id: pack_id.to_owned(),
            phase,
            downloaded_bytes,
            total_bytes,
            message,
        },
    );
}

async fn fetch_manifest_with_fallback(
    client: &reqwest::Client,
    urls: &[&str],
    explicit_token: Option<&str>,
) -> Result<PacksManifest, String> {
    let mut last_err = String::from("No pack catalog endpoints configured");
    for url in urls {
        let mut req = client.get(*url).header("Accept", "application/json");
        if let Some(tok) = explicit_token {
            req = req.bearer_auth(tok);
        }
        match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                return resp
                    .json::<PacksManifest>()
                    .await
                    .map_err(|e| format!("Invalid pack catalog JSON: {e}"));
            }
            Ok(resp) => {
                last_err = format!(
                    "Pack catalog endpoint {} returned HTTP {}",
                    url,
                    resp.status().as_u16()
                );
            }
            Err(err) => {
                last_err = format!("Pack catalog request failed: {err}");
            }
        }
    }
    Err(last_err)
}

async fn download_pack_zip_to_part(
    url: &str,
    part_path: &Path,
    expected_bytes: u64,
    settings_token: &str,
    app: &AppHandle,
) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent(PACKS_HTTP_USER_AGENT)
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP download client failed: {e}"))?;

    let mut resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Pack download request failed: {e}"))?;

    if matches!(
        resp.status(),
        reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN | reqwest::StatusCode::NOT_FOUND
    ) {
        let (token_opt, _) = crate::updater::resolve_github_token(settings_token);
        if let Some(tok) = token_opt {
            resp = client
                .get(url)
                .bearer_auth(tok)
                .send()
                .await
                .map_err(|e| format!("Authenticated pack download failed: {e}"))?;
        }
    }

    if !resp.status().is_success() {
        return Err(format!(
            "Pack download failed with HTTP {}",
            resp.status().as_u16()
        ));
    }

    let total_bytes = resp.content_length().or(Some(expected_bytes));
    let mut out = File::create(part_path)
        .map_err(|e| format!("Failed creating partial pack download: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_emitted: u64 = 0;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Error reading pack download stream: {e}"))?
    {
        out.write_all(&chunk)
            .map_err(|e| format!("Failed writing partial pack file: {e}"))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if downloaded.saturating_sub(last_emitted) >= PROGRESS_EMIT_INTERVAL_BYTES {
            last_emitted = downloaded;
            emit_progress(
                app,
                OFFICE_PACK_ID,
                PackProgressPhase::Downloading,
                downloaded,
                total_bytes,
                None,
            );
        }
    }

    out.flush()
        .map_err(|e| format!("Failed flushing downloaded pack file: {e}"))?;
    emit_progress(
        app,
        OFFICE_PACK_ID,
        PackProgressPhase::Downloading,
        downloaded,
        total_bytes,
        None,
    );
    Ok(())
}

fn extract_and_verify_sidecar(
    zip_path: &Path,
    staging_dir: &Path,
    expected_bin_name: &str,
) -> Result<(PathBuf, u64, PackHandshake), String> {
    fs::create_dir_all(staging_dir)
        .map_err(|e| format!("Failed creating pack staging directory: {e}"))?;

    let file = File::open(zip_path).map_err(|e| format!("Failed opening pack archive: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Invalid pack ZIP archive: {e}"))?;

    let mut total_unpacked: u64 = 0;
    for idx in 0..archive.len() {
        let mut entry = archive
            .by_index(idx)
            .map_err(|e| format!("Corrupted pack ZIP entry: {e}"))?;

        if let Some(mode) = entry.unix_mode()
            && (mode & 0o17_0000) == 0o12_0000
        {
            return Err("Security check rejected symlink inside pack archive".to_owned());
        }

        let Some(rel_path) = entry.enclosed_name() else {
            return Err("Security check rejected unsafe path inside pack archive".to_owned());
        };
        let target_path = staging_dir.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&target_path)
                .map_err(|e| format!("Failed creating pack directory: {e}"))?;
            continue;
        }

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating parent pack directory: {e}"))?;
        }

        let remaining = MAX_UNPACKED_PACK_BYTES.saturating_sub(total_unpacked);
        if entry.size() > remaining {
            return Err("Pack archive exceeds maximum safe unpacked size limit".to_owned());
        }

        let mut out_file = File::create(&target_path)
            .map_err(|e| format!("Failed extracting pack file {}: {e}", target_path.display()))?;
        let copied = std::io::copy(&mut entry.by_ref().take(remaining.saturating_add(1)), &mut out_file)
            .map_err(|e| format!("Failed writing extracted pack file: {e}"))?;
        total_unpacked = total_unpacked.saturating_add(copied);
        if total_unpacked > MAX_UNPACKED_PACK_BYTES {
            return Err("Pack archive decompressed payload exceeded safety limit".to_owned());
        }
    }

    let expected_name = if expected_bin_name.trim().is_empty() {
        platform_binary_name(OFFICE_BINARY_BASE)
    } else {
        expected_bin_name.to_owned()
    };
    let bin_rel = locate_binary_rel(staging_dir, &expected_name)?;
    let bin_abs = staging_dir.join(&bin_rel);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mut perms = fs::metadata(&bin_abs)
            .map_err(|e| format!("Failed reading binary permissions: {e}"))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&bin_abs, perms)
            .map_err(|e| format!("Failed marking pack binary executable: {e}"))?;
    }

    let handshake = run_healthcheck(&bin_abs)?;
    Ok((bin_rel, total_unpacked, handshake))
}

fn locate_binary_rel(staging_dir: &Path, expected_name: &str) -> Result<PathBuf, String> {
    let direct = staging_dir.join(expected_name);
    if direct.is_file() {
        return Ok(PathBuf::from(expected_name));
    }

    for entry in fs::read_dir(staging_dir)
        .map_err(|e| format!("Failed scanning extracted pack directory: {e}"))?
        .flatten()
    {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(expected_name) {
            return Ok(PathBuf::from(expected_name));
        }
        if p.is_dir() {
            let nested = p.join(expected_name);
            if nested.is_file()
                && let Ok(rel) = nested.strip_prefix(staging_dir)
            {
                return Ok(rel.to_path_buf());
            }
        }
    }

    Err(format!(
        "Extracted pack archive is missing expected binary '{expected_name}'"
    ))
}

fn run_healthcheck(bin_path: &Path) -> Result<PackHandshake, String> {
    let mut cmd = Command::new(bin_path);
    cmd.arg("--healthcheck")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_background_command(&mut cmd);

    let output = cmd
        .output()
        .map_err(|e| format!("Failed running pack healthcheck: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "Pack healthcheck exited with status {}: {}",
            output.status,
            stderr.trim()
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let handshake: PackHandshake = serde_json::from_str(stdout.trim())
        .map_err(|e| format!("Invalid pack healthcheck JSON: {e}"))?;
    if handshake.pack_id != OFFICE_PACK_ID {
        return Err(format!(
            "Unexpected pack ID from healthcheck: {}",
            handshake.pack_id
        ));
    }
    if handshake.protocol_version != PROTOCOL_VERSION {
        return Err(format!(
            "Unsupported pack protocol version {} (expected {PROTOCOL_VERSION})",
            handshake.protocol_version
        ));
    }
    Ok(handshake)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn make_temp_dir(label: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_packs_{label}_{}", std::process::id()));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    #[test]
    fn registry_defaults_and_persists_atomically() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("reg")?;
        let cfg_dir = root.join("cfg");
        let app_data = root.join("data");
        let cache = root.join("cache");

        let mgr = PackManager::initialize("0.3.0".to_owned(), cfg_dir.clone(), app_data, cache);
        assert!(mgr.is_text_editor_enabled());
        let initial = mgr.list_packs();
        assert_eq!(initial.len(), 6);
        assert_eq!(initial[0].id, TEXT_EDITOR_PACK_ID);
        assert_eq!(initial[0].kind, PackKind::BuiltinLazy);
        assert_eq!(initial[1].id, OFFICE_PACK_ID);
        assert_eq!(initial[1].state, PackRuntimeState::NotInstalled);

        mgr.update_and_persist_registry(|r| {
            r.text_editor_enabled = false;
        })?;
        assert!(!mgr.is_text_editor_enabled());

        let reloaded = load_registry(&cfg_dir);
        assert!(!reloaded.text_editor_enabled);
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn missing_office_pack_returns_pack_required_error() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("missing")?;
        let mgr = PackManager::initialize(
            "0.3.0".to_owned(),
            root.join("cfg"),
            root.join("data"),
            root.join("cache"),
        );
        let err = mgr
            .extract_office_text(Path::new("deck.ppt"), None)
            .err()
            .ok_or("expected missing office pack error")?;
        assert_eq!(err, "PACK_REQUIRED:office-engine");
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn archive_extraction_rejects_zip_slip_entries() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("zipslip")?;
        let zip_path = root.join("evil.zip");
        {
            let file = File::create(&zip_path)?;
            let mut writer = zip::ZipWriter::new(file);
            writer.start_file("../escape.exe", SimpleFileOptions::default())?;
            writer.write_all(b"evil")?;
            writer.finish()?;
        }

        let res = extract_and_verify_sidecar(
            &zip_path,
            &root.join("staging"),
            &platform_binary_name(OFFICE_BINARY_BASE),
        );
        assert!(res.is_err());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn archive_extraction_rejects_unix_symlink_entries() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("symlink")?;
        let zip_path = root.join("symlink.zip");
        {
            let file = File::create(&zip_path)?;
            let mut writer = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default().unix_permissions(0o12_0777);
            writer.start_file("pinpane-pack-office", opts)?;
            writer.write_all(b"/etc/passwd")?;
            writer.finish()?;
        }

        let res = extract_and_verify_sidecar(&zip_path, &root.join("staging"), "pinpane-pack-office");
        assert!(res.is_err());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn clear_office_cache_frees_disk_bytes() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("clrcache")?;
        let cache = root.join("office-pdf");
        fs::create_dir_all(&cache)?;
        fs::write(cache.join("a.pdf"), vec![1u8; 256])?;
        fs::write(cache.join("b.pdf"), vec![2u8; 128])?;

        let mgr = PackManager::initialize(
            "0.3.0".to_owned(),
            root.join("cfg"),
            root.join("data"),
            cache,
        );
        assert_eq!(mgr.clear_office_cache()?, 384);
        assert_eq!(mgr.clear_office_cache()?, 0);
        fs::remove_dir_all(&root)?;
        Ok(())
    }
}
