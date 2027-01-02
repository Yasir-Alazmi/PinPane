use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use doc_core::{AtomicFileWriter, DocError, DocResult, DocumentFormat, DocumentMeta, SafeArchiveGuard};
use pack_sdk::{
    OFFICE_PACK_ID, OfficeConvertConfig, OfficeConvertResult, OfficeExtractTextResult,
    PDF_EDITOR_PACK_ID, PROTOCOL_VERSION, PackHandshake, PackKind, PackMethod, PackProgressEvent,
    PackProgressPhase, PackRequest, PackResponse, PackRuntimeState, PackStatusInfo, PacksManifest,
    PdfEditOp, PdfEditResult, PdfPart, RemotePackFile, RemotePackGuide, TEXT_EDITOR_PACK_ID,
    current_platform_key, office_cache_key_for_path, office_cached_pdf_path, platform_binary_name,
    verify_sha256_hex,
};
use semver::Version;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::pack_catalog;
use crate::state::FlagGuard;

const GITHUB_OWNER: &str = "Yasir-Alazmi";
const GITHUB_REPO: &str = "PinPane";
const PACKS_HTTP_USER_AGENT: &str = "PinPane-Packs/0.3";
const SIDECAR_IDLE_TIMEOUT: Duration = Duration::from_secs(15);
const WATCHDOG_POLL_INTERVAL: Duration = Duration::from_secs(2);
const MAX_UNPACKED_PACK_BYTES: u64 = 512 * 1024 * 1024;
const PROGRESS_EMIT_INTERVAL_BYTES: u64 = 65_536;
const REGISTRY_FILENAME: &str = "installed-packs.json";
const OFFICE_BINARY_BASE: &str = "pinpane-pack-office";
const PDF_BINARY_BASE: &str = "pinpane-pack-pdf";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidecarPack {
    Office,
    Pdf,
}

impl SidecarPack {
    fn from_pack_id(pack_id: &str) -> Option<Self> {
        match pack_id {
            OFFICE_PACK_ID => Some(Self::Office),
            PDF_EDITOR_PACK_ID => Some(Self::Pdf),
            _ => None,
        }
    }

    const fn pack_id(self) -> &'static str {
        match self {
            Self::Office => OFFICE_PACK_ID,
            Self::Pdf => PDF_EDITOR_PACK_ID,
        }
    }

    const fn binary_base(self) -> &'static str {
        match self {
            Self::Office => OFFICE_BINARY_BASE,
            Self::Pdf => PDF_BINARY_BASE,
        }
    }

    const fn required_error(self) -> &'static str {
        match self {
            Self::Office => "PACK_REQUIRED:office-engine",
            Self::Pdf => "PACK_REQUIRED:pdf-editor",
        }
    }

    const fn disabled_error(self) -> &'static str {
        match self {
            Self::Office => "PACK_DISABLED:office-engine",
            Self::Pdf => "PACK_DISABLED:pdf-editor",
        }
    }

    const fn stopped_error(self) -> &'static str {
        match self {
            Self::Office => "PACK_STOPPED:office-engine",
            Self::Pdf => "PACK_STOPPED:pdf-editor",
        }
    }

    fn default_exts(self) -> Vec<String> {
        match self {
            Self::Office => default_office_exts(),
            Self::Pdf => vec!["pdf".to_owned()],
        }
    }

    /// An old catalog keeps its good signature, so a computer without the add-on needs its own limit.
    const fn oldest_allowed(self) -> &'static str {
        match self {
            Self::Office => "0.7.5",
            Self::Pdf => "0.5.0",
        }
    }

    fn default_caps(self) -> Vec<String> {
        match self {
            Self::Office => default_office_caps(),
            Self::Pdf => ["edit", "editContent", "files", "forms", "sign", "redact", "toWord"].map(str::to_owned).to_vec(),
        }
    }
}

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
    pub pdf_sideload_enabled: bool,
    pub pdf_pack: Option<InstalledSidecarRecord>,
}

impl Default for PackRegistryFile {
    fn default() -> Self {
        Self {
            text_editor_enabled: true,
            office_sideload_enabled: true,
            office_pack: None,
            pdf_sideload_enabled: true,
            pdf_pack: None,
        }
    }
}

impl PackRegistryFile {
    fn sidecar_record(&self, pack: SidecarPack) -> Option<&InstalledSidecarRecord> {
        match pack {
            SidecarPack::Office => self.office_pack.as_ref(),
            SidecarPack::Pdf => self.pdf_pack.as_ref(),
        }
    }

    fn sidecar_record_mut(&mut self, pack: SidecarPack) -> &mut Option<InstalledSidecarRecord> {
        match pack {
            SidecarPack::Office => &mut self.office_pack,
            SidecarPack::Pdf => &mut self.pdf_pack,
        }
    }

    const fn sideload_enabled(&self, pack: SidecarPack) -> bool {
        match pack {
            SidecarPack::Office => self.office_sideload_enabled,
            SidecarPack::Pdf => self.pdf_sideload_enabled,
        }
    }

    fn set_sideload_enabled(&mut self, pack: SidecarPack, enabled: bool) {
        match pack {
            SidecarPack::Office => self.office_sideload_enabled = enabled,
            SidecarPack::Pdf => self.pdf_sideload_enabled = enabled,
        }
    }
}

fn validate_sidecar_handshake(pack: SidecarPack, handshake: &PackHandshake) -> Result<(), String> {
    let expected_id = pack.pack_id();
    if handshake.pack_id != expected_id || handshake.protocol_version != PROTOCOL_VERSION {
        return Err(format!(
            "Incompatible {expected_id} sidecar handshake (id={}, protocol={})",
            handshake.pack_id, handshake.protocol_version
        ));
    }
    Ok(())
}

/// Handle to the sidecar process that works while another thread is blocked reading its reply.
#[derive(Clone)]
struct SidecarControl {
    pid: u32,
    child: Arc<Mutex<Child>>,
    stopped: Arc<AtomicBool>,
}

impl SidecarControl {
    fn kill(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Kill on purpose: the call in flight then reports `PACK_STOPPED` instead of a crash.
    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.kill();
    }

    fn is_alive(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut child| matches!(child.try_wait(), Ok(None)))
    }
}

/// Where an add-on crashed, for the log. What it printed besides may hold words of the document.
fn crash_places(output: impl BufRead) -> impl Iterator<Item = String> {
    output
        .split(b'\n')
        .map_while(Result::ok)
        .map(|line| String::from_utf8_lossy(&line).trim().to_owned())
        .filter(|line| line.starts_with("thread '") && line.contains(" panicked at "))
}

/// Reads until the add-on ends: a full pipe would stop it.
fn log_crash_places(pack_id: &str, output: impl BufRead) {
    for place in crash_places(output) {
        tracing::error!(pack_id, place, "Add-on crashed");
    }
}

struct SidecarRuntime {
    pack_id: &'static str,
    control: SidecarControl,
    stdin: BufWriter<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_req_id: u64,
    last_used_at: Instant,
}

impl SidecarRuntime {
    /// Resolve and start the sidecar while holding `slot`, so a stop, disable or exit either
    /// happens first (nothing starts) or finds the new process in `slot`.
    fn spawn_command(
        pack: SidecarPack,
        make_cmd: impl FnOnce() -> Result<Command, String>,
        slot: &Mutex<Option<SidecarControl>>,
        blocked: impl FnOnce() -> bool,
    ) -> Result<Self, String> {
        let pack_id = pack.pack_id();
        let mut slot = slot
            .lock()
            .map_err(|_| format!("{pack_id} sidecar control lock poisoned"))?;
        *slot = None;
        if blocked() {
            return Err(pack.stopped_error().to_owned());
        }

        let mut cmd = make_cmd()?;
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_background_command(&mut cmd);
        let mut child = cmd.spawn().map_err(|err| {
            format!(
                "Failed spawning {pack_id} sidecar at {}: {err}",
                Path::new(cmd.get_program()).display()
            )
        })?;
        if let Some(stderr) = child.stderr.take() {
            std::thread::spawn(move || log_crash_places(pack_id, BufReader::new(stderr)));
        }
        let pipes = child.stdin.take().zip(child.stdout.take());
        let control = SidecarControl {
            pid: child.id(),
            child: Arc::new(Mutex::new(child)),
            stopped: Arc::new(AtomicBool::new(false)),
        };
        let Some((stdin, stdout)) = pipes else {
            control.kill();
            return Err(format!("{pack_id} sidecar pipes unavailable"));
        };
        *slot = Some(control.clone());

        Ok(Self {
            pack_id,
            control,
            stdin: BufWriter::new(stdin),
            stdout: BufReader::new(stdout),
            next_req_id: 1,
            last_used_at: Instant::now(),
        })
    }

    fn handshake(&mut self, pack: SidecarPack) -> Result<(), String> {
        let handshake: PackHandshake = self.call(PackMethod::Handshake)?;
        validate_sidecar_handshake(pack, &handshake)
    }

    fn call<T: serde::de::DeserializeOwned>(&mut self, method: PackMethod) -> Result<T, String> {
        let pack_id = self.pack_id;
        self.last_used_at = Instant::now();
        let req_id = self.next_req_id;
        self.next_req_id = self.next_req_id.saturating_add(1);

        let request = PackRequest { id: req_id, method };
        serde_json::to_writer(&mut self.stdin, &request)
            .map_err(|e| format!("Failed serializing {pack_id} sidecar RPC request: {e}"))?;
        self.stdin
            .write_all(b"\n")
            .and_then(|()| self.stdin.flush())
            .map_err(|e| format!("Failed writing to {pack_id} sidecar stdin: {e}"))?;

        let mut line = String::new();
        let read = self
            .stdout
            .read_line(&mut line)
            .map_err(|e| format!("Failed reading from {pack_id} sidecar stdout: {e}"))?;
        if read == 0 {
            return Err(format!("{pack_id} sidecar exited before sending RPC response"));
        }

        let resp: PackResponse = serde_json::from_str(line.trim())
            .map_err(|e| format!("Invalid JSON-RPC response from {pack_id} sidecar: {e}"))?;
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
}

#[derive(Debug, Clone)]
enum SidecarResolution {
    Missing,
    Disabled,
    Ready { binary_path: PathBuf },
}

/// What the manager keeps for one sidecar pack while the app runs.
#[derive(Default)]
struct SidecarSlot {
    downloading: AtomicBool,
    last_error: RwLock<Option<String>>,
    runtime: Arc<Mutex<Option<SidecarRuntime>>>,
    /// Separate short-lived lock: `runtime` stays locked for a whole call.
    control: Mutex<Option<SidecarControl>>,
    watchdog_active: Arc<AtomicBool>,
}

pub struct PackManager {
    core_version: String,
    config_dir: PathBuf,
    packs_dir: PathBuf,
    pub office_cache_dir: PathBuf,
    exe_dir: Option<PathBuf>,
    registry: RwLock<PackRegistryFile>,
    remote_catalog: RwLock<Option<PacksManifest>>,
    office: SidecarSlot,
    pdf: SidecarSlot,
    shutting_down: AtomicBool,
    replacing: AtomicBool,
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
        let packs_dir = app_data_dir.join("packs");
        let mut registry = load_registry(&config_dir);
        // Before 0.7 another PDF add-on used this record, with higher version numbers and its own folder.
        let own_pdf_dir = packs_dir.join(PDF_EDITOR_PACK_ID);
        registry.pdf_pack = registry.pdf_pack.filter(|rec| rec.binary_path.starts_with(own_pdf_dir));
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        Self {
            core_version,
            config_dir,
            packs_dir,
            office_cache_dir,
            exe_dir,
            registry: RwLock::new(registry),
            remote_catalog: RwLock::new(None),
            office: SidecarSlot::default(),
            pdf: SidecarSlot::default(),
            shutting_down: AtomicBool::new(false),
            replacing: AtomicBool::new(false),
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

    fn build_sidecar_status(
        &self,
        pack: SidecarPack,
        reg: &PackRegistryFile,
        catalog: Option<&PacksManifest>,
    ) -> PackStatusInfo {
        let pack_error = self
            .slot(pack)
            .last_error
            .read()
            .map(|g| g.clone())
            .unwrap_or(None);
        let pid = self
            .current_control(pack)
            .filter(SidecarControl::is_alive)
            .map(|control| control.pid);

        let remote_entry = catalog.and_then(|m| m.find_pack(pack.pack_id())).cloned();
        let remote_artifact = remote_entry
            .as_ref()
            .and_then(|e| e.platforms.get(current_platform_key()));

        let managed = reg
            .sidecar_record(pack)
            .filter(|rec| rec.binary_path.is_file());
        let sideloaded = if managed.is_none() {
            self.find_sideloaded_binary(pack)
        } else {
            None
        };

        let (installed, enabled, version, installed_bytes, exts, caps) =
            if let Some(rec) = managed {
                (
                    true,
                    rec.enabled,
                    Some(rec.version.clone()),
                    rec.installed_bytes,
                    non_empty_or(rec.supported_extensions.clone(), pack.default_exts()),
                    non_empty_or(rec.capabilities.clone(), pack.default_caps()),
                )
            } else if let Some((_path, bytes)) = sideloaded {
                (
                    true,
                    reg.sideload_enabled(pack),
                    Some("sideload".to_owned()),
                    bytes,
                    pack.default_exts(),
                    pack.default_caps(),
                )
            } else {
                (
                    false,
                    false,
                    None,
                    0,
                    pack.default_exts(),
                    pack.default_caps(),
                )
            };

        // Built for Windows only so far. The catalog decides once it has been read.
        let has_build = catalog.map_or(cfg!(windows), |_| remote_artifact.is_some());
        if pack == SidecarPack::Pdf && !installed && !has_build {
            return coming_soon_pack(pack.pack_id(), &["pdf"]);
        }

        let downloading = self.slot(pack).downloading.load(Ordering::SeqCst);
        let state = if downloading {
            PackRuntimeState::Downloading
        } else if !installed {
            if pack_error.is_some() {
                PackRuntimeState::Error
            } else {
                PackRuntimeState::NotInstalled
            }
        } else if !enabled {
            PackRuntimeState::Disabled
        } else if pid.is_some() {
            PackRuntimeState::Running
        } else if pack_error.is_some() {
            PackRuntimeState::Error
        } else {
            PackRuntimeState::InstalledIdle
        };

        let update_available = version
            .as_deref()
            .zip(remote_entry.as_ref())
            .is_some_and(|(have, entry)| is_newer(&entry.version, have));

        PackStatusInfo {
            id: pack.pack_id().to_owned(),
            kind: PackKind::SidecarBinary,
            version,
            update_available,
            remote_version: remote_entry.as_ref().map(|e| e.version.clone()),
            installed,
            enabled,
            state,
            pid,
            installed_bytes,
            download_bytes: remote_artifact.map(|a| a.download_bytes),
            supported_extensions: exts,
            capabilities: caps,
            error: pack_error,
        }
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

        vec![
            PackStatusInfo {
                id: TEXT_EDITOR_PACK_ID.to_owned(),
                kind: PackKind::BuiltinLazy,
                version: Some(self.core_version.clone()),
                remote_version: None,
                update_available: false,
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
            self.build_sidecar_status(SidecarPack::Office, &reg, catalog.as_ref()),
            self.build_sidecar_status(SidecarPack::Pdf, &reg, catalog.as_ref()),
            coming_soon_pack("sheet-editor", &["xlsx", "csv"]),
            coming_soon_pack("word-editor", &["docx"]),
            coming_soon_pack("slides-editor", &["pptx"]),
            coming_soon_pack("ocr", &["png", "jpg", "pdf"]),
            coming_soon_pack("extra-file-change", &["ogg", "opus"]),
        ]
    }

    /// Fetch the signed `packs-manifest.json` from GitHub (`v<core>` with fallback to `latest`).
    pub async fn refresh_catalog(
        &self,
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

        let manifest = pack_catalog::fetch_manifest(
            &client,
            &[version_url.as_str(), latest_url.as_str()],
            &pack_catalog::catalog_public_key()?,
        )
        .await?;

        if let Ok(mut guard) = self.remote_catalog.write() {
            *guard = Some(manifest);
        }
        self.clear_sidecar_error(SidecarPack::Office);
        self.clear_sidecar_error(SidecarPack::Pdf);

        let packs = self.list_packs();
        if let Some(app_handle) = app {
            let _ = app_handle.emit("app://packs-changed", &packs);
        }
        Ok(packs)
    }

    /// Pictures for the add-on's page as data URLs, one per step.
    pub async fn guide_images(
        &self,
        pack_id: &str,
        locale: &str,
    ) -> Result<Vec<String>, String> {
        let guide = self.guide(pack_id);
        let mut urls = Vec::new();
        for file in pack_sdk::for_locale(&guide.images, locale).into_iter().flatten() {
            let path = self.guide_file(file).await?;
            urls.push(pack_catalog::webp_data_url(&path)?);
        }
        Ok(urls)
    }

    pub async fn sample_path(
        &self,
        pack_id: &str,
        locale: &str,
    ) -> Result<PathBuf, String> {
        let guide = self.guide(pack_id);
        let file = pack_sdk::for_locale(&guide.samples, locale)
            .ok_or_else(|| format!("Add-on '{pack_id}' has no sample file"))?;
        let original = self.guide_file(file).await?;
        pack_catalog::copy_to_try(&original, &self.packs_dir.join("samples"))
    }

    fn guide(&self, pack_id: &str) -> RemotePackGuide {
        let catalog = self.remote_catalog.read().ok();
        catalog
            .as_ref()
            .and_then(|c| c.as_ref()?.find_pack(pack_id))
            .map(|entry| entry.guide.clone())
            .unwrap_or_default()
    }

    async fn guide_file(
        &self,
        file: &RemotePackFile,
    ) -> Result<PathBuf, String> {
        let client = reqwest::Client::builder()
            .user_agent(PACKS_HTTP_USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| format!("HTTP client initialization failed: {e}"))?;
        let dir = self.packs_dir.join("guides");
        pack_catalog::fetch_file(&client, file, &dir).await
    }

    /// Download, verify SHA-256, safely extract, healthcheck, and register an optional pack.
    pub async fn install_pack(
        &self,
        pack_id: &str,
        app: &AppHandle,
    ) -> Result<PackStatusInfo, String> {
        if pack_id == TEXT_EDITOR_PACK_ID {
            return self
                .find_pack_status(TEXT_EDITOR_PACK_ID)
                .ok_or_else(|| "Text editor pack status missing".to_owned());
        }
        let Some(pack) = SidecarPack::from_pack_id(pack_id) else {
            return Err(format!("Pack '{pack_id}' is not installable yet."));
        };

        let _install_guard = self.install_lock.lock().await;
        self.slot(pack).downloading.store(true, Ordering::SeqCst);
        self.clear_sidecar_error(pack);
        self.emit_packs_changed(Some(app));

        let res = self
            .install_sidecar_pack_inner(pack, app)
            .await;
        self.slot(pack).downloading.store(false, Ordering::SeqCst);

        match res {
            Ok(status) => {
                self.emit_packs_changed(Some(app));
                Ok(status)
            }
            Err(err) => {
                self.set_sidecar_error(pack, Some(err.clone()));
                emit_progress(
                    app,
                    pack.pack_id(),
                    PackProgressPhase::Error,
                    0,
                    None,
                    Some(err.clone()),
                );
                self.emit_packs_changed(Some(app));
                Err(err)
            }
        }
    }

    async fn install_sidecar_pack_inner(
        &self,
        pack: SidecarPack,
        app: &AppHandle,
    ) -> Result<PackStatusInfo, String> {
        let pack_id = pack.pack_id();
        let remote_entry = {
            let existing = self
                .remote_catalog
                .read()
                .ok()
                .and_then(|g| g.as_ref().and_then(|m| m.find_pack(pack_id).cloned()));
            if let Some(found) = existing {
                found
            } else {
                let _ = self.refresh_catalog(Some(app)).await?;
                self.remote_catalog
                    .read()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|m| m.find_pack(pack_id).cloned()))
                    .ok_or_else(|| format!("Pack '{pack_id}' not found in remote pack catalog"))?
            }
        };

        if remote_entry.protocol_version != PROTOCOL_VERSION {
            return Err(format!(
                "Incompatible remote pack protocol version {} (expected {PROTOCOL_VERSION})",
                remote_entry.protocol_version
            ));
        }

        refuse_older(&remote_entry.version, pack.oldest_allowed())?;
        let have = self.registry.read().ok().and_then(|r| {
            r.sidecar_record(pack)
                .filter(|rec| rec.binary_path.is_file())
                .map(|rec| rec.version.clone())
        });
        if let Some(have) = have {
            refuse_older(&remote_entry.version, &have)?;
        }

        let platform = current_platform_key();
        let artifact = remote_entry.platforms.get(platform).cloned().ok_or_else(|| {
            format!("No '{pack_id}' binary artifact available for platform '{platform}'")
        })?;

        let pack_root = self.packs_dir.join(pack_id);
        fs::create_dir_all(&pack_root)
            .map_err(|e| format!("Failed creating packs directory: {e}"))?;

        let part_path = pack_root.join(format!(".download-{}.zip.part", remote_entry.version));
        let staging_dir = pack_root.join(format!(".staging-{}", remote_entry.version));
        if staging_dir.exists() {
            let _ = fs::remove_dir_all(&staging_dir);
        }

        emit_progress(
            app,
            pack_id,
            PackProgressPhase::Downloading,
            0,
            Some(artifact.download_bytes),
            None,
        );

        let dl_res = download_pack_zip_to_part(
            pack_id,
            &artifact.url,
            &part_path,
            artifact.download_bytes,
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
            pack_id,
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
            pack_id,
            PackProgressPhase::Extracting,
            downloaded_total,
            Some(downloaded_total),
            None,
        );

        let part_extract = part_path.clone();
        let staging_extract = staging_dir.clone();
        let expected_bin = if artifact.binary_name.trim().is_empty() {
            platform_binary_name(pack.binary_base())
        } else {
            artifact.binary_name.clone()
        };
        let expected_pack_id = pack_id.to_owned();
        let extract_res = tauri::async_runtime::spawn_blocking(move || {
            extract_and_verify_sidecar(
                &part_extract,
                &staging_extract,
                &expected_bin,
                &expected_pack_id,
            )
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

        let _replacing = FlagGuard::activate(&self.replacing);
        self.stop_sidecar_internal(pack);

        let final_version_dir = pack_root.join(&remote_entry.version);
        if final_version_dir.exists() {
            fs::remove_dir_all(&final_version_dir)
                .map_err(|e| format!("Failed replacing existing pack version dir: {e}"))?;
        }
        fs::rename(&staging_dir, &final_version_dir)
            .map_err(|e| format!("Failed activating extracted pack directory: {e}"))?;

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
                non_empty_or(remote_entry.supported_extensions, pack.default_exts()),
            ),
            capabilities: non_empty_or(
                handshake.capabilities,
                non_empty_or(remote_entry.capabilities, pack.default_caps()),
            ),
        };

        self.update_and_persist_registry(|reg| {
            *reg.sidecar_record_mut(pack) = Some(record);
            reg.set_sideload_enabled(pack, true);
        })?;

        emit_progress(
            app,
            pack_id,
            PackProgressPhase::Ready,
            downloaded_total,
            Some(downloaded_total),
            None,
        );

        self.find_pack_status(pack_id)
            .ok_or_else(|| format!("Installed pack '{pack_id}' status unavailable"))
    }

    pub fn uninstall_pack(
        &self,
        pack_id: &str,
        app: Option<&AppHandle>,
    ) -> Result<PackStatusInfo, String> {
        if pack_id == TEXT_EDITOR_PACK_ID {
            return Err("Built-in text editor pack cannot be uninstalled; disable it instead.".to_owned());
        }
        let Some(pack) = SidecarPack::from_pack_id(pack_id) else {
            return Err(format!("Pack '{pack_id}' is not installed."));
        };

        // Registry first: a call waiting for the sidecar must not start it again.
        self.update_and_persist_registry(|reg| {
            *reg.sidecar_record_mut(pack) = None;
        })?;
        self.stop_sidecar_internal(pack);
        let pack_root = self.packs_dir.join(pack.pack_id());
        let removed = if pack_root.exists() {
            fs::remove_dir_all(&pack_root)
                .map_err(|e| format!("Failed removing installed pack files: {e}"))
        } else {
            Ok(())
        };
        self.clear_sidecar_error(pack);
        self.emit_packs_changed(app);
        removed?;

        self.find_pack_status(pack.pack_id())
            .ok_or_else(|| format!("Pack '{pack_id}' status unavailable"))
    }

    pub fn set_pack_enabled(
        &self,
        pack_id: &str,
        enabled: bool,
        app: Option<&AppHandle>,
    ) -> Result<PackStatusInfo, String> {
        if pack_id == TEXT_EDITOR_PACK_ID {
            self.update_and_persist_registry(|reg| {
                reg.text_editor_enabled = enabled;
            })?;
            self.emit_packs_changed(app);
            return self
                .find_pack_status(TEXT_EDITOR_PACK_ID)
                .ok_or_else(|| "Text editor pack status missing".to_owned());
        }

        let Some(pack) = SidecarPack::from_pack_id(pack_id) else {
            return Err(format!("Pack '{pack_id}' cannot be toggled yet."));
        };

        let has_managed = self
            .registry
            .read()
            .ok()
            .and_then(|r| r.sidecar_record(pack).map(|p| p.binary_path.is_file()))
            .unwrap_or(false);
        let has_sideload = self.find_sideloaded_binary(pack).is_some();

        if !has_managed && !has_sideload {
            return Err(pack.required_error().to_owned());
        }

        self.update_and_persist_registry(|reg| {
            if let Some(rec) = reg.sidecar_record_mut(pack).as_mut() {
                rec.enabled = enabled;
            }
            reg.set_sideload_enabled(pack, enabled);
        })?;
        // Registry first: a call waiting for the sidecar must not start it again.
        if !enabled {
            self.stop_sidecar_internal(pack);
        }
        self.clear_sidecar_error(pack);
        self.emit_packs_changed(app);
        self.find_pack_status(pack.pack_id())
            .ok_or_else(|| format!("Pack '{pack_id}' status missing"))
    }

    pub fn stop_pack_runtime(
        &self,
        pack_id: &str,
        app: Option<&AppHandle>,
    ) -> Result<PackStatusInfo, String> {
        let Some(pack) = SidecarPack::from_pack_id(pack_id) else {
            return self
                .find_pack_status(pack_id)
                .ok_or_else(|| format!("Unknown pack '{pack_id}'"));
        };
        self.stop_sidecar_internal(pack);
        self.emit_packs_changed(app);
        self.find_pack_status(pack.pack_id())
            .ok_or_else(|| format!("Pack '{pack_id}' status unavailable"))
    }

    /// Cleanly terminate any running pack sidecars (window close, tray Quit, Drop).
    pub fn shutdown_all(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        self.stop_sidecar_internal(SidecarPack::Office);
        self.stop_sidecar_internal(SidecarPack::Pdf);
    }

    /// Allow sidecars again when the app keeps running after `shutdown_all` (failed update install).
    pub fn cancel_shutdown(&self) {
        self.shutting_down.store(false, Ordering::SeqCst);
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

        self.ready_binary(SidecarPack::Office)?;

        if format.is_ooxml_archive() {
            SafeArchiveGuard::default()
                .validate_path(path)
                .map_err(|e| e.to_string())?;

            // Cache-first fast path: if converted PDF already exists on disk, skip spawning sidecar!
            if let Some(cached_pdf) = self.cached_office_pdf(path, cfg) {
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

            let mut meta: DocumentMeta = self.call_office_rpc(
                PackMethod::OfficeInspect {
                    doc_id: doc_id.to_owned(),
                    path: path.to_path_buf(),
                },
                app,
            )?;
            let convert_res: OfficeConvertResult = self.call_office_rpc(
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
            PackMethod::OfficeInspect {
                doc_id: doc_id.to_owned(),
                path: path.to_path_buf(),
            },
            app,
        )?;
        Ok((meta, None))
    }

    #[must_use]
    pub fn office_ready(&self) -> bool {
        self.ready_binary(SidecarPack::Office).is_ok()
    }

    /// The PDF an earlier conversion of this exact file left in the cache.
    #[must_use]
    pub fn cached_office_pdf(&self, path: &Path, cfg: &OfficeConvertConfig) -> Option<PathBuf> {
        let key = office_cache_key_for_path(path, cfg).ok()?;
        Some(office_cached_pdf_path(&self.office_cache_dir, &key)).filter(|pdf| pdf.is_file())
    }

    /// Convert DOCX, PPTX or XLSX to PDF and return its place in the cache.
    pub fn office_pdf(
        &self,
        path: &Path,
        cfg: &OfficeConvertConfig,
        app: &AppHandle,
    ) -> Result<PathBuf, String> {
        self.ready_binary(SidecarPack::Office)?;
        if let Some(cached) = self.cached_office_pdf(path, cfg) {
            return Ok(cached);
        }
        SafeArchiveGuard::default().validate_path(path).map_err(|e| e.to_string())?;
        let method = PackMethod::OfficeConvertToPdf {
            path: path.to_path_buf(),
            cache_dir: self.office_cache_dir.clone(),
            config: cfg.clone(),
        };
        self.call_office_rpc::<OfficeConvertResult>(method, Some(app)).map(|res| res.pdf_path)
    }

    pub fn extract_office_text(
        &self,
        path: &Path,
        app: Option<&AppHandle>,
    ) -> Result<String, String> {
        self.ready_binary(SidecarPack::Office)?;
        let res: OfficeExtractTextResult = self.call_office_rpc(
            PackMethod::OfficeExtractText {
                path: path.to_path_buf(),
            },
            app,
        )?;
        Ok(res.text)
    }

    /// Whether PDF editing can start; the error says what the add-on needs first.
    pub fn check_pdf_editor(&self) -> Result<(), String> {
        self.ready_binary(SidecarPack::Pdf).map(|_| ())
    }

    /// Write `source` with `ops` applied to `target`.
    pub fn edit_pdf(
        &self,
        source: &Path,
        target: &Path,
        ops: Vec<PdfEditOp>,
        app: Option<&AppHandle>,
    ) -> Result<PdfEditResult, String> {
        let method = PackMethod::PdfEdit {
            source: source.to_path_buf(),
            target: target.to_path_buf(),
            ops,
        };
        self.call_sidecar_rpc(SidecarPack::Pdf, method, app)
    }

    pub fn extract_pdf(
        &self,
        source: &Path,
        parts: Vec<PdfPart>,
        app: Option<&AppHandle>,
    ) -> Result<(), String> {
        let method = PackMethod::PdfExtract {
            source: source.to_path_buf(),
            parts,
        };
        self.call_sidecar_rpc::<serde_json::Value>(SidecarPack::Pdf, method, app)
            .map(|_| ())
    }

    /// Whether the installed PDF add-on is new enough to write Word files.
    #[cfg(windows)]
    #[must_use]
    pub fn pdf_to_word_ready(&self) -> bool {
        self.ready_binary(SidecarPack::Pdf).is_ok()
            && self.list_packs().iter().any(|pack| {
                pack.id == PDF_EDITOR_PACK_ID && pack.capabilities.iter().any(|c| c == "toWord")
            })
    }

    pub fn pdf_to_word(
        &self,
        source: &Path,
        target: &Path,
        app: Option<&AppHandle>,
    ) -> Result<PdfToWordResult, String> {
        let method = PackMethod::PdfToWord {
            source: source.to_path_buf(),
            target: target.to_path_buf(),
        };
        self.call_sidecar_rpc(SidecarPack::Pdf, method, app)
    }

    fn call_office_rpc<T: serde::de::DeserializeOwned>(
        &self,
        method: PackMethod,
        app: Option<&AppHandle>,
    ) -> Result<T, String> {
        self.call_sidecar_rpc(SidecarPack::Office, method, app)
    }

    fn call_sidecar_rpc<T: serde::de::DeserializeOwned>(
        &self,
        pack: SidecarPack,
        method: PackMethod,
        app: Option<&AppHandle>,
    ) -> Result<T, String> {
        self.call_sidecar_with(
            pack,
            || self.ready_binary(pack).map(Command::new),
            method,
            app,
        )
    }

    fn call_sidecar_with<T: serde::de::DeserializeOwned>(
        &self,
        pack: SidecarPack,
        make_cmd: impl FnOnce() -> Result<Command, String>,
        method: PackMethod,
        app: Option<&AppHandle>,
    ) -> Result<T, String> {
        let pack_id = pack.pack_id();
        let method_name = method_name(&method);
        let started_at = Instant::now();

        let result = {
            let mut guard = self
                .slot(pack)
                .runtime
                .lock()
                .map_err(|_| format!("{pack_id} sidecar lock poisoned"))?;
            let reused = guard.take().filter(|rt| rt.control.is_alive());
            let fresh = reused.is_none();
            let runtime = match reused {
                Some(rt) => Ok(rt),
                None => {
                    SidecarRuntime::spawn_command(pack, make_cmd, &self.slot(pack).control, || {
                        self.shutting_down.load(Ordering::SeqCst)
                            || self.replacing.load(Ordering::SeqCst)
                    })
                }
            };
            runtime.and_then(|mut rt| {
                if fresh && let Some(app_handle) = app {
                    // Before the handshake, so the UI can offer "stop" during the first conversion.
                    self.emit_packs_changed(app);
                    self.ensure_idle_watchdog(pack, app_handle.clone());
                }
                let res = if fresh { rt.handshake(pack) } else { Ok(()) }
                    .and_then(|()| rt.call(method));
                if res.is_ok() {
                    *guard = Some(rt);
                    return res;
                }
                // Read before our own kill, which is cleanup and not a user stop.
                let stopped = rt.control.stopped.load(Ordering::SeqCst);
                rt.control.kill();
                self.release_control(pack, &rt.control);
                if stopped {
                    Err(pack.stopped_error().to_owned())
                } else {
                    res
                }
            })
        };

        let outcome = match &result {
            Ok(_) => "ok",
            Err(err) if err == pack.stopped_error() => "stopped",
            Err(_) => "error",
        };
        let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(pack_id, method = method_name, duration_ms, outcome, "sidecar call");
        if result.is_err() {
            self.emit_packs_changed(app);
        }
        result
    }

    fn ensure_idle_watchdog(&self, pack: SidecarPack, app: AppHandle) {
        let slot = self.slot(pack);
        if slot.watchdog_active.swap(true, Ordering::SeqCst) {
            return;
        }
        let runtime = Arc::clone(&slot.runtime);
        let active_flag = Arc::clone(&slot.watchdog_active);

        std::thread::spawn(move || {
            loop {
                std::thread::sleep(WATCHDOG_POLL_INTERVAL);
                let mut did_shutdown = false;
                let mut any_alive = false;

                if let Ok(mut guard) = runtime.try_lock() {
                    if let Some(rt) = guard.as_ref() {
                        if !rt.control.is_alive() {
                            *guard = None;
                            did_shutdown = true;
                        } else if rt.last_used_at.elapsed() >= SIDECAR_IDLE_TIMEOUT {
                            rt.control.kill();
                            *guard = None;
                            did_shutdown = true;
                        } else {
                            any_alive = true;
                        }
                    }
                } else {
                    any_alive = true;
                }

                if did_shutdown {
                    use tauri::Manager as _;
                    if let Some(state) = app.try_state::<crate::state::AppState>() {
                        let packs = state.packs.list_packs();
                        let _ = app.emit("app://packs-changed", packs);
                    }
                }
                if !any_alive {
                    active_flag.store(false, Ordering::SeqCst);
                    let rearmed = runtime.try_lock().map(|g| g.is_some()).unwrap_or(true);
                    if rearmed && !active_flag.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    break;
                }
            }
        });
    }

    const fn slot(&self, pack: SidecarPack) -> &SidecarSlot {
        match pack {
            SidecarPack::Office => &self.office,
            SidecarPack::Pdf => &self.pdf,
        }
    }

    fn current_control(&self, pack: SidecarPack) -> Option<SidecarControl> {
        self.slot(pack).control.lock().ok().and_then(|g| g.clone())
    }

    fn release_control(&self, pack: SidecarPack, control: &SidecarControl) {
        if let Ok(mut slot) = self.slot(pack).control.lock()
            && slot
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(&current.child, &control.child))
        {
            *slot = None;
        }
    }

    /// Never waits for the runtime lock, which a hung conversion would hold forever.
    fn stop_sidecar_internal(&self, pack: SidecarPack) {
        if let Some(control) = self.current_control(pack) {
            control.stop();
        }
    }

    fn ready_binary(&self, pack: SidecarPack) -> Result<PathBuf, String> {
        match self.resolve_sidecar_execution(pack) {
            SidecarResolution::Missing => Err(pack.required_error().to_owned()),
            SidecarResolution::Disabled => Err(pack.disabled_error().to_owned()),
            SidecarResolution::Ready { binary_path } => Ok(binary_path),
        }
    }

    fn resolve_sidecar_execution(&self, pack: SidecarPack) -> SidecarResolution {
        let reg = self
            .registry
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        if let Some(rec) = reg.sidecar_record(pack)
            && rec.binary_path.is_file()
        {
            if rec.enabled {
                return SidecarResolution::Ready {
                    binary_path: rec.binary_path.clone(),
                };
            }
            return SidecarResolution::Disabled;
        }

        if let Some((path, _)) = self.find_sideloaded_binary(pack) {
            if reg.sideload_enabled(pack) {
                return SidecarResolution::Ready { binary_path: path };
            }
            return SidecarResolution::Disabled;
        }

        SidecarResolution::Missing
    }

    #[must_use]
    fn find_sideloaded_binary(&self, pack: SidecarPack) -> Option<(PathBuf, u64)> {
        // Nothing has checked who made such a file, so a published build never runs one.
        if !cfg!(any(debug_assertions, feature = "sideload")) {
            return None;
        }
        let bin_name = platform_binary_name(pack.binary_base());
        let pack_id = pack.pack_id();
        let mut candidates = Vec::new();
        if let Some(env_dir) = std::env::var_os("PINPANE_PACKS_DIR") {
            let base = PathBuf::from(env_dir);
            candidates.push(base.join(pack_id).join(&bin_name));
            candidates.push(base.join(&bin_name));
        }
        if let Some(exe_dir) = &self.exe_dir {
            let base = exe_dir.join("packs");
            candidates.push(base.join(pack_id).join(&bin_name));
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

    fn emit_packs_changed(&self, app: Option<&AppHandle>) {
        if let Some(app) = app {
            let _ = app.emit("app://packs-changed", self.list_packs());
        }
    }

    fn clear_sidecar_error(&self, pack: SidecarPack) {
        self.set_sidecar_error(pack, None);
    }

    fn set_sidecar_error(&self, pack: SidecarPack, err: Option<String>) {
        if let Ok(mut guard) = self.slot(pack).last_error.write() {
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

/// An installed copy without a version was placed by hand, so any published one may replace it.
fn is_newer(remote: &str, installed: &str) -> bool {
    match (Version::parse(remote), Version::parse(installed)) {
        (Ok(remote), Ok(installed)) => remote > installed,
        (remote, _) => remote.is_ok(),
    }
}

/// An old catalog still has a good signature, so it must not take an add-on back.
fn refuse_older(remote: &str, installed: &str) -> Result<(), String> {
    if is_newer(installed, remote) {
        return Err(format!(
            "The add-on list offers version {remote}, older than {installed}"
        ));
    }
    Ok(())
}

/// What to look at again in a Word document made from a PDF.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PdfToWordResult {
    /// Letters the PDF draws without saying which they are: U+FFFD stands in their place.
    pub nameless: usize,
    /// Digits the PDF names as others, written as they are drawn. Older add-ons leave it out.
    #[serde(default)]
    pub redrawn: usize,
}

impl PdfToWordResult {
    /// For several files converted together.
    pub const fn add(&mut self, other: Self) {
        self.nameless = self.nameless.saturating_add(other.nameless);
        self.redrawn = self.redrawn.saturating_add(other.redrawn);
    }
}

/// Log-safe name: `PackMethod` itself carries file paths.
const fn method_name(method: &PackMethod) -> &'static str {
    match method {
        PackMethod::Handshake => "handshake",
        PackMethod::OfficeInspect { .. } => "officeInspect",
        PackMethod::OfficeConvertToPdf { .. } => "officeConvertToPdf",
        PackMethod::OfficeExtractText { .. } => "officeExtractText",
        PackMethod::PdfEdit { .. } => "pdfEdit",
        PackMethod::PdfExtract { .. } => "pdfExtract",
        PackMethod::PdfToWord { .. } => "pdfToWord",
        PackMethod::Shutdown => "shutdown",
    }
}

fn coming_soon_pack(id: &str, exts: &[&str]) -> PackStatusInfo {
    PackStatusInfo {
        id: id.to_owned(),
        kind: PackKind::ComingSoon,
        version: None,
        remote_version: None,
        update_available: false,
        installed: false,
        enabled: false,
        state: PackRuntimeState::NotInstalled,
        pid: None,
        installed_bytes: 0,
        download_bytes: None,
        supported_extensions: exts.iter().map(|s| (*s).to_owned()).collect(),
        capabilities: Vec::new(),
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

async fn download_pack_zip_to_part(
    pack_id: &str,
    url: &str,
    part_path: &Path,
    expected_bytes: u64,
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
                pack_id,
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
        pack_id,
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
    expected_pack_id: &str,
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

    let handshake = run_healthcheck(&bin_abs, expected_pack_id)?;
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

fn run_healthcheck(bin_path: &Path, expected_pack_id: &str) -> Result<PackHandshake, String> {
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
    if handshake.pack_id != expected_pack_id {
        return Err(format!(
            "Unexpected pack ID from healthcheck: {} (expected {expected_pack_id})",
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
    fn the_log_learns_where_an_add_on_crashed_and_nothing_of_the_document() {
        let output = "opening C:\\Users\\someone\\salary.docx\n\
            thread 'main' (4120) panicked at src/table.rs:31:9:\n\
            no cell holds 'secret words'\n\
            note: run with `RUST_BACKTRACE=1`\n";
        let places: Vec<_> = crash_places(output.as_bytes()).collect();
        assert_eq!(places, ["thread 'main' (4120) panicked at src/table.rs:31:9:"]);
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
        assert_eq!(initial.len(), 8);
        assert_eq!(initial[0].id, TEXT_EDITOR_PACK_ID);
        assert_eq!(initial[0].kind, PackKind::BuiltinLazy);
        assert_eq!(initial[1].id, OFFICE_PACK_ID);
        assert_eq!(initial[1].state, PackRuntimeState::NotInstalled);
        assert_eq!(initial[2].id, PDF_EDITOR_PACK_ID);
        // Before the catalog is read, Edit must be able to offer the install where a build exists.
        assert_eq!(initial[2].kind == PackKind::ComingSoon, !cfg!(windows));
        let mut catalog = PacksManifest {
            schema_version: 1,
            generated_at: String::new(),
            packs: vec![pack_sdk::RemotePackEntry {
                id: PDF_EDITOR_PACK_ID.to_owned(),
                version: "0.1.0".to_owned(),
                protocol_version: PROTOCOL_VERSION,
                supported_extensions: Vec::new(),
                capabilities: Vec::new(),
                platforms: std::collections::BTreeMap::new(),
                guide: RemotePackGuide::default(),
            }],
        };
        let kind = |catalog: &PacksManifest| {
            mgr.build_sidecar_status(SidecarPack::Pdf, &PackRegistryFile::default(), Some(catalog))
                .kind
        };
        assert_eq!(kind(&catalog), PackKind::ComingSoon, "no build for this system");
        catalog.packs[0].platforms.insert(
            current_platform_key().to_owned(),
            pack_sdk::RemotePackArtifact {
                url: String::new(),
                sha256: String::new(),
                download_bytes: 1,
                installed_bytes: 1,
                binary_name: String::new(),
            },
        );
        assert_ne!(kind(&catalog), PackKind::ComingSoon);
        assert_eq!(
            mgr.check_pdf_editor(),
            Err("PACK_REQUIRED:pdf-editor".to_owned())
        );

        mgr.update_and_persist_registry(|r| {
            r.text_editor_enabled = false;
        })?;
        assert!(!mgr.is_text_editor_enabled());

        let reloaded = load_registry(&cfg_dir);
        assert!(!reloaded.text_editor_enabled);
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    /// Run it also with `--config profile.dev.package.pinpane.debug-assertions=false`, which is what a release sees.
    #[test]
    fn a_hand_placed_addon_runs_only_in_a_development_build()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("sideload")?;
        let mut mgr = PackManager::initialize(
            "0.3.0".to_owned(),
            root.join("cfg"),
            root.join("data"),
            root.join("cache"),
        );
        mgr.exe_dir = Some(root.clone());
        let placed = root.join("packs").join(platform_binary_name(SidecarPack::Office.binary_base()));
        fs::create_dir_all(root.join("packs"))?;
        fs::write(&placed, b"anything")?;
        let allowed = cfg!(any(debug_assertions, feature = "sideload"));
        assert_eq!(mgr.ready_binary(SidecarPack::Office).is_ok(), allowed);
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn an_older_add_on_corrects_no_digits() -> Result<(), serde_json::Error> {
        let mut all: PdfToWordResult = serde_json::from_str(r#"{"nameless":2}"#)?;
        assert_eq!(all, PdfToWordResult { nameless: 2, redrawn: 0 });
        all.add(serde_json::from_str(r#"{"nameless":1,"redrawn":5}"#)?);
        all.add(serde_json::from_str(r#"{"nameless":0,"redrawn":3}"#)?);
        assert_eq!(all, PdfToWordResult { nameless: 3, redrawn: 8 });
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
            OFFICE_PACK_ID,
        );
        assert!(res.is_err());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn an_incomplete_addon_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("incomplete")?;
        let zip_path = root.join("no-program.zip");
        let mut writer = zip::ZipWriter::new(File::create(&zip_path)?);
        writer.start_file("readme.txt", SimpleFileOptions::default())?;
        writer.write_all(b"no program inside")?;
        writer.finish()?;
        let cut_path = root.join("cut.zip");
        let whole = fs::read(&zip_path)?;
        fs::write(&cut_path, &whole[..whole.len() / 2])?;

        for path in [&zip_path, &cut_path] {
            let name = platform_binary_name(OFFICE_BINARY_BASE);
            let res = extract_and_verify_sidecar(path, &root.join("staging"), &name, OFFICE_PACK_ID);
            assert!(res.is_err(), "accepted {}", path.display());
        }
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

        let res = extract_and_verify_sidecar(
            &zip_path,
            &root.join("staging"),
            "pinpane-pack-office",
            OFFICE_PACK_ID,
        );
        assert!(res.is_err());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn only_a_newer_addon_is_an_update() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("newer")?;
        let mgr = PackManager::initialize(
            "0.7.4".to_owned(),
            root.join("cfg"),
            root.join("data"),
            root.join("cache"),
        );
        let binary_path = root.join("pack.exe");
        fs::write(&binary_path, b"x")?;
        let offered = |installed: &str, remote: &str| {
            let reg = PackRegistryFile {
                office_pack: Some(InstalledSidecarRecord {
                    version: installed.to_owned(),
                    enabled: true,
                    binary_path: binary_path.clone(),
                    installed_bytes: 1,
                    sha256: String::new(),
                    supported_extensions: Vec::new(),
                    capabilities: Vec::new(),
                }),
                ..PackRegistryFile::default()
            };
            let catalog = PacksManifest {
                schema_version: 1,
                generated_at: String::new(),
                packs: vec![pack_sdk::RemotePackEntry {
                    id: OFFICE_PACK_ID.to_owned(),
                    version: remote.to_owned(),
                    protocol_version: PROTOCOL_VERSION,
                    supported_extensions: Vec::new(),
                    capabilities: Vec::new(),
                    platforms: std::collections::BTreeMap::new(),
                    guide: RemotePackGuide::default(),
                }],
            };
            mgr.build_sidecar_status(SidecarPack::Office, &reg, Some(&catalog)).update_available
        };
        assert!(offered("0.7.4", "0.7.10"));
        assert!(!offered("0.7.4", "0.7.4"));
        assert!(!offered("0.7.10", "0.7.4"), "an old signed catalog is not an update");
        assert!(!offered("0.7.4", "not a version"));
        assert!(refuse_older("0.7.4", "0.7.10").is_err());
        assert!(refuse_older("0.7.4", "0.7.4").is_ok(), "a repair installs the same version");
        assert!(refuse_older("0.7.10", "0.7.4").is_ok());
        for (pack, old, current) in
            [(SidecarPack::Office, "0.7.4", "0.7.5"), (SidecarPack::Pdf, "0.4.0", "0.5.0")]
        {
            assert!(refuse_older(old, pack.oldest_allowed()).is_err(), "{old} on a new computer");
            assert!(refuse_older("not a version", pack.oldest_allowed()).is_err());
            assert!(refuse_older(current, pack.oldest_allowed()).is_ok());
        }
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn the_pdf_addon_from_before_0_7_does_not_count_as_installed()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("oldpdf")?;
        let packs = root.join("data").join("packs");
        for (folder, kept) in [("pdf-studio", false), (PDF_EDITOR_PACK_ID, true)] {
            let binary = packs.join(folder).join("0.6.3").join("pack.exe");
            fs::create_dir_all(binary.parent().ok_or("no parent")?)?;
            fs::write(&binary, b"x")?;
            let record = serde_json::json!({ "pdfPack": {
                "version": "0.6.3", "enabled": true, "binaryPath": binary,
                "installedBytes": 1, "sha256": "00",
            }});
            save_registry(&root, &serde_json::from_value(record)?)?;
            let mgr = PackManager::initialize(
                "0.7.4".to_owned(),
                root.clone(),
                root.join("data"),
                root.join("cache"),
            );
            assert_eq!(mgr.check_pdf_editor().is_ok(), kept, "{folder}");
        }
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn registry_with_removed_pack_fields_still_loads() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("oldreg")?;
        fs::write(
            root.join(REGISTRY_FILENAME),
            r#"{"textEditorEnabled":false,"officeSideloadEnabled":true,"officePack":null,
                "pdfSideloadEnabled":true,"pdfPack":{"version":"0.6.3","enabled":true,
                "binaryPath":"x","installedBytes":1,"sha256":"00"}}"#,
        )?;
        // A parse failure would fall back to defaults, where the text editor is enabled.
        assert!(!load_registry(&root).text_editor_enabled);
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

    #[test]
    fn sidecar_handshake_validates_requested_pack_id() {
        let office_hs = PackHandshake {
            pack_id: OFFICE_PACK_ID.to_owned(),
            pack_version: "0.4.1".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            capabilities: vec!["convertToPdf".to_owned()],
            supported_extensions: vec!["docx".to_owned()],
        };
        assert!(validate_sidecar_handshake(SidecarPack::Office, &office_hs).is_ok());

        let wrong_id = PackHandshake {
            pack_id: "other-pack".to_owned(),
            ..office_hs.clone()
        };
        assert!(validate_sidecar_handshake(SidecarPack::Office, &wrong_id).is_err());

        let bad_proto = PackHandshake {
            protocol_version: PROTOCOL_VERSION + 1,
            ..office_hs
        };
        assert!(validate_sidecar_handshake(SidecarPack::Office, &bad_proto).is_err());
    }

    /// A sidecar that never answers: the call hangs in the handshake holding the runtime lock.
    fn silent_command() -> Result<Command, String> {
        #[cfg(windows)]
        let cmd = {
            let mut cmd = Command::new("powershell");
            cmd.args(["-NoProfile", "-Command", "Start-Sleep 60"]);
            cmd
        };
        #[cfg(not(windows))]
        let cmd = {
            let mut cmd = Command::new("sleep");
            cmd.arg("60");
            cmd
        };
        Ok(cmd)
    }

    fn extract_method() -> PackMethod {
        PackMethod::OfficeExtractText {
            path: PathBuf::from("deck.ppt"),
        }
    }

    type CallThread = std::thread::JoinHandle<Result<OfficeExtractTextResult, String>>;

    type HungManager = (PathBuf, Arc<PackManager>, CallThread, SidecarControl);

    /// Manager with one call already hanging in another thread, and that call's process.
    fn hung_manager(label: &str) -> Result<HungManager, Box<dyn std::error::Error>> {
        let root = make_temp_dir(label)?;
        let mgr = Arc::new(PackManager::initialize(
            "0.6.3".to_owned(),
            root.join("cfg"),
            root.join("data"),
            root.join("cache"),
        ));
        let worker = Arc::clone(&mgr);
        let call = std::thread::spawn(move || {
            worker.call_sidecar_with(SidecarPack::Office, silent_command, extract_method(), None)
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(control) = mgr.current_control(SidecarPack::Office) {
                return Ok((root, mgr, call, control));
            }
            if Instant::now() > deadline {
                return Err("sidecar did not start".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn join_error(call: CallThread) -> Result<String, Box<dyn std::error::Error>> {
        call.join()
            .map_err(|_| "call thread panicked")?
            .err()
            .ok_or_else(|| "expected an error".into())
    }

    #[test]
    fn stopping_a_hung_sidecar_returns_quickly_and_reports_stopped()
    -> Result<(), Box<dyn std::error::Error>> {
        let (root, mgr, call, control) = hung_manager("hungstop")?;

        let asked = Instant::now();
        let status = mgr.find_pack_status(OFFICE_PACK_ID).ok_or("status")?;
        assert!(asked.elapsed() < Duration::from_millis(200));
        assert_eq!(status.pid, Some(control.pid));

        let asked = Instant::now();
        mgr.stop_sidecar_internal(SidecarPack::Office);
        assert!(asked.elapsed() < Duration::from_secs(2));
        assert_eq!(join_error(call)?, "PACK_STOPPED:office-engine");
        assert!(!control.is_alive());
        assert!(mgr.current_control(SidecarPack::Office).is_none());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn shutdown_kills_a_hung_sidecar_and_blocks_waiting_calls()
    -> Result<(), Box<dyn std::error::Error>> {
        let (root, mgr, call, control) = hung_manager("hungexit")?;
        let worker = Arc::clone(&mgr);
        let waiting: CallThread = std::thread::spawn(move || {
            worker.call_sidecar_with(
                SidecarPack::Office,
                || Err("must not start a process".to_owned()),
                extract_method(),
                None,
            )
        });
        std::thread::sleep(Duration::from_millis(200));

        let asked = Instant::now();
        mgr.shutdown_all();
        assert!(asked.elapsed() < Duration::from_secs(2));
        assert!(!control.is_alive());
        assert_eq!(join_error(call)?, "PACK_STOPPED:office-engine");
        assert_eq!(join_error(waiting)?, "PACK_STOPPED:office-engine");
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn disabling_the_pack_blocks_waiting_calls() -> Result<(), Box<dyn std::error::Error>> {
        let (root, mgr, call, _control) = hung_manager("hungoff")?;
        let binary_path = root.join("fake-pack.exe");
        fs::write(&binary_path, b"not a program")?;
        mgr.update_and_persist_registry(|reg| {
            reg.office_pack = Some(InstalledSidecarRecord {
                version: "0.6.3".to_owned(),
                enabled: true,
                binary_path,
                installed_bytes: 1,
                sha256: String::new(),
                supported_extensions: Vec::new(),
                capabilities: Vec::new(),
            });
        })?;
        let worker = Arc::clone(&mgr);
        let waiting: CallThread = std::thread::spawn(move || {
            worker.call_sidecar_rpc(SidecarPack::Office, extract_method(), None)
        });
        std::thread::sleep(Duration::from_millis(200));

        mgr.set_pack_enabled(OFFICE_PACK_ID, false, None)?;
        assert_eq!(join_error(call)?, "PACK_STOPPED:office-engine");
        assert_eq!(join_error(waiting)?, "PACK_DISABLED:office-engine");
        assert!(mgr.current_control(SidecarPack::Office).is_none());
        fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn sidecar_that_exits_by_itself_is_a_plain_error() -> Result<(), Box<dyn std::error::Error>> {
        let root = make_temp_dir("selfexit")?;
        let mgr = PackManager::initialize(
            "0.6.3".to_owned(),
            root.join("cfg"),
            root.join("data"),
            root.join("cache"),
        );
        let exits_at_once = || {
            #[cfg(windows)]
            let cmd = {
                let mut cmd = Command::new("cmd");
                cmd.args(["/C", "exit"]);
                cmd
            };
            #[cfg(not(windows))]
            let cmd = Command::new("true");
            Ok(cmd)
        };
        let err = mgr
            .call_sidecar_with::<OfficeExtractTextResult>(
                SidecarPack::Office,
                exits_at_once,
                extract_method(),
                None,
            )
            .err()
            .ok_or("expected an error")?;
        assert!(!err.contains("PACK_STOPPED"), "{err}");
        assert!(mgr.current_control(SidecarPack::Office).is_none());
        fs::remove_dir_all(&root)?;
        Ok(())
    }
}
