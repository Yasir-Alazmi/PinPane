use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use doc_core::{
    DocError, DocResult, DocumentFormat, DocumentMeta, EditCapabilities, EditSessionMeta,
    FileFingerprint, LineEnding, TextEncoding, canonical_path_draft_key,
};
use engine_pdf::{PdfActorHandle, PdfiumLocator};
use engine_sheet::SheetReadCache;
use overlay_os::{OverlayState, WindowPreset, WindowRect, compute_preset_rect};
use pack_sdk::OfficeConvertConfig;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::packs::PackManager;
use crate::pdf_drafts;
use crate::settings::{
    PinPaneSettings, SavedSessionState, SavedWindowBounds, WindowStateInfo, load_settings, load_window_bounds,
    save_settings, save_window_bounds,
};

const PDF_EDIT_DIR: &str = "pdf-edit";

#[derive(Debug, Clone)]
pub struct DocEntry {
    pub meta: DocumentMeta,
    pub original_path: PathBuf,
    pub canonical_path: PathBuf,
    pub render_pdf_path: Option<PathBuf>,
}

/// Active encoding and line-ending metadata tracked for an open text editor session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextEditRuntimeMeta {
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub had_bom: bool,
}

/// Target metadata used to rebind an existing open tab after a Save As copy.
#[derive(Debug, Clone)]
pub struct RebindEntryTarget<'a> {
    pub new_path: &'a Path,
    pub new_format: DocumentFormat,
    pub new_file_size_bytes: u64,
    pub new_caps: EditCapabilities,
    pub new_baseline: FileFingerprint,
    pub runtime: TextEditRuntimeMeta,
}

#[derive(Debug, Default)]
pub struct BoundsCache {
    pub last_persisted: Option<SavedWindowBounds>,
    pub pending: Option<SavedWindowBounds>,
    pub last_normal: Option<WindowRect>,
    pub last_write_at: Option<Instant>,
    pub seq: u64,
}

pub struct FlagGuard<'a>(&'a AtomicBool);

impl<'a> FlagGuard<'a> {
    pub fn activate(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::SeqCst);
        Self(flag)
    }
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The copies hold what the user may have redacted, and the viewer lets go of the last one a
/// moment after it is told to.
fn remove_edit_copies(dir: &Path) {
    for _ in 0..25 {
        if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    tracing::warn!("copies of an edited PDF could not be deleted yet");
}

pub struct AppState {
    pub documents: RwLock<HashMap<String, DocEntry>>,
    pub edit_sessions: RwLock<HashMap<String, EditSessionMeta>>,
    pub sheet_cache: Arc<SheetReadCache>,
    pub overlay: RwLock<OverlayState>,
    pub settings: RwLock<PinPaneSettings>,
    pub window_state: RwLock<WindowStateInfo>,
    pub pdf_actor: PdfActorHandle,
    pub packs: Arc<PackManager>,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub text_edit_meta: RwLock<HashMap<String, TextEditRuntimeMeta>>,
    pub restoring_startup_bounds: AtomicBool,
    pub applying_window_preset: AtomicBool,
    pub bounds_cache: Mutex<BoundsCache>,
    pub pending_open_paths: Mutex<Vec<String>>,
    /// Settings tab the next main window should start on.
    pub pending_settings_tab: Mutex<Option<String>>,
    /// Open tabs, kept so they return after a stay in the background.
    pub live_session: Mutex<Option<SavedSessionState>>,
    /// The user asked to quit, so the unsaved-changes dialog must not end in the background.
    pub quitting: AtomicBool,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    next_doc_seq: AtomicU64,
    /// Keeps this run's copies apart from the drafts of an earlier one: document ids start again.
    started_ms: u128,
}

impl AppState {
    pub fn initialize(app: &AppHandle) -> DocResult<Self> {
        let resource_dir = app.path().resource_dir().ok();
        let pdf_actor = PdfActorHandle::spawn(PdfiumLocator { resource_dir })?;

        let base_cache_dir = app
            .path()
            .app_cache_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("pinpane-cache"));
        let office_cache_dir = base_cache_dir.join("office-pdf");
        let cache_dir = base_cache_dir.join("working-drafts");
        // Copies a crash left behind; only one PinPane runs at a time.
        let now = SystemTime::now();
        pdf_drafts::clean(&cache_dir.join(PDF_EDIT_DIR), now);

        let config_dir = app
            .path()
            .app_config_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("pinpane-config"));
        let app_data_dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| config_dir.clone());
        let core_version = app.package_info().version.to_string();

        let loaded_settings = load_settings(&config_dir);
        let initial_overlay = OverlayState {
            always_on_top: loaded_settings.default_always_on_top,
            no_activate: loaded_settings.default_no_activate,
            opacity: loaded_settings.default_opacity,
            ..OverlayState::default()
        };

        let initial_bounds = load_window_bounds(&config_dir);
        let initial_window_state = if loaded_settings.remember_window_bounds
            && let Some(saved) = initial_bounds
        {
            WindowStateInfo {
                is_maximized: saved.is_maximized,
                is_fullscreen: saved.is_fullscreen,
                active_preset: saved.active_preset,
            }
        } else {
            WindowStateInfo {
                is_maximized: loaded_settings.default_window_preset == WindowPreset::Maximized,
                is_fullscreen: loaded_settings.default_window_preset == WindowPreset::Fullscreen,
                active_preset: loaded_settings.default_window_preset,
            }
        };

        let bounds_cache = BoundsCache {
            last_persisted: initial_bounds,
            last_normal: initial_bounds.map(SavedWindowBounds::rect),
            ..BoundsCache::default()
        };

        Ok(Self {
            documents: RwLock::new(HashMap::new()),
            edit_sessions: RwLock::new(HashMap::new()),
            sheet_cache: Arc::new(SheetReadCache::new()),
            overlay: RwLock::new(initial_overlay),
            settings: RwLock::new(loaded_settings),
            window_state: RwLock::new(initial_window_state),
            pdf_actor,
            packs: Arc::new(PackManager::initialize(
                core_version,
                config_dir.clone(),
                app_data_dir,
                office_cache_dir,
            )),
            config_dir,
            cache_dir,
            text_edit_meta: RwLock::new(HashMap::new()),
            restoring_startup_bounds: AtomicBool::new(false),
            applying_window_preset: AtomicBool::new(false),
            bounds_cache: Mutex::new(bounds_cache),
            pending_open_paths: Mutex::new(Vec::new()),
            pending_settings_tab: Mutex::new(None),
            live_session: Mutex::new(None),
            quitting: AtomicBool::new(false),
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            pending_update: Mutex::new(None),
            next_doc_seq: AtomicU64::new(1),
            started_ms: now.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis()),
        })
    }

    #[must_use]
    pub fn find_entry_by_path(&self, path: &Path) -> Option<DocEntry> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let guard = self.documents.read().ok()?;
        guard
            .values()
            .find(|entry| entry.canonical_path == canonical || entry.original_path == path)
            .cloned()
    }

    #[must_use]
    pub fn allocate_doc_id(&self) -> String {
        let seq = self.next_doc_seq.fetch_add(1, Ordering::Relaxed);
        format!("doc-{seq}")
    }

    pub fn get_entry(&self, doc_id: &str) -> DocResult<DocEntry> {
        let guard = self.documents.read().map_err(|_| DocError::EngineFailure {
            detail: "document registry lock poisoned".to_owned(),
        })?;
        guard
            .get(doc_id)
            .cloned()
            .ok_or_else(|| DocError::NotFound {
                id: doc_id.to_owned(),
            })
    }

    pub fn insert_entry(&self, entry: DocEntry) -> DocResult<()> {
        let mut guard = self.documents.write().map_err(|_| DocError::EngineFailure {
            detail: "document registry lock poisoned".to_owned(),
        })?;
        guard.insert(entry.meta.id.clone(), entry);
        Ok(())
    }

    pub fn remove_entry(&self, doc_id: &str) -> DocResult<()> {
        let known = if let Ok(mut guard) = self.documents.write() {
            guard.remove(doc_id).is_some()
        } else {
            return Err(DocError::EngineFailure {
                detail: "document registry lock poisoned".to_owned(),
            });
        };
        let unsaved = self
            .edit_sessions
            .write()
            .is_ok_and(|mut sessions| sessions.remove(doc_id).is_some_and(|s| s.dirty));
        if let Ok(mut text_guard) = self.text_edit_meta.write() {
            text_guard.remove(doc_id);
        }
        self.sheet_cache.evict_doc(doc_id);
        // Where the user is asked before changes go, unsaved ones here mean that nobody could be
        // asked: Windows is shutting down.
        let asks = self.read_settings().is_ok_and(|s| s.edit_confirm_before_discard);
        let dir = self.pdf_edit_dir(doc_id);
        if known && !pdf_drafts::outlives_close(&dir, unsaved && asks) {
            remove_edit_copies(&dir);
        }
        Ok(())
    }

    /// Close every document, so no file stays locked while PinPane waits in the background.
    pub fn close_all_documents(&self) {
        let ids: Vec<String> =
            self.documents.read().map(|docs| docs.keys().cloned().collect()).unwrap_or_default();
        for id in ids {
            self.pdf_actor.close_document(id.clone());
            let _ = self.remove_entry(&id);
        }
    }

    /// Where the copies of an edited PDF live while its tab is open.
    #[must_use]
    pub fn pdf_edit_dir(&self, doc_id: &str) -> PathBuf {
        self.pdf_edit_root().join(format!("{}-{doc_id}", self.started_ms))
    }

    #[must_use]
    pub fn pdf_edit_root(&self) -> PathBuf {
        self.cache_dir.join(PDF_EDIT_DIR)
    }

    /// `doc_id` is now drawn from `shown`, which `opened` describes.
    pub fn show_pdf_file(
        &self,
        doc_id: &str,
        opened: &DocumentMeta,
        shown: PathBuf,
    ) -> DocResult<DocumentMeta> {
        let mut docs = self
            .documents
            .write()
            .map_err(|_| DocError::EngineFailure {
                detail: "document registry lock poisoned".to_owned(),
            })?;
        let Some(entry) = docs.get_mut(doc_id) else {
            // The tab was closed while the copy was being made.
            self.pdf_actor.close_document(doc_id.to_owned());
            remove_edit_copies(&self.pdf_edit_dir(doc_id));
            return Err(DocError::NotFound {
                id: doc_id.to_owned(),
            });
        };
        entry.meta.page_count = opened.page_count;
        entry
            .meta
            .page_dimensions
            .clone_from(&opened.page_dimensions);
        entry.render_pdf_path = Some(shown);
        Ok(entry.meta.clone())
    }

    #[must_use]
    pub fn draft_path_for(&self, canonical_path: &Path) -> PathBuf {
        let key = canonical_path_draft_key(canonical_path);
        self.cache_dir.join(format!("{key}.draft.json"))
    }

    pub fn set_text_runtime_meta(&self, doc_id: &str, runtime: TextEditRuntimeMeta) -> DocResult<()> {
        let mut guard = self
            .text_edit_meta
            .write()
            .map_err(|_| DocError::EngineFailure {
                detail: "text edit metadata lock poisoned".to_owned(),
            })?;
        guard.insert(doc_id.to_owned(), runtime);
        Ok(())
    }

    #[must_use]
    pub fn get_text_runtime_meta(&self, doc_id: &str) -> Option<TextEditRuntimeMeta> {
        self.text_edit_meta
            .read()
            .ok()
            .and_then(|guard| guard.get(doc_id).copied())
    }

    pub fn sync_text_read_baseline(
        &self,
        doc_id: &str,
        file_size_bytes: u64,
        baseline: FileFingerprint,
        is_read_only: bool,
        runtime: TextEditRuntimeMeta,
        clear_dirty_and_history: bool,
    ) -> DocResult<()> {
        {
            let mut docs = self.documents.write().map_err(|_| DocError::EngineFailure {
                detail: "document registry lock poisoned".to_owned(),
            })?;
            let entry = docs.get_mut(doc_id).ok_or_else(|| DocError::NotFound {
                id: doc_id.to_owned(),
            })?;
            entry.meta.file_size_bytes = file_size_bytes;
        }
        {
            let mut sessions = self
                .edit_sessions
                .write()
                .map_err(|_| DocError::EngineFailure {
                    detail: "edit session lock poisoned".to_owned(),
                })?;
            if let Some(session) = sessions.get_mut(doc_id) {
                if !keep_old_baseline(session.dirty, clear_dirty_and_history) {
                    session.baseline = baseline;
                }
                if is_read_only {
                    session.capabilities.can_save_in_place = false;
                    if !session
                        .capabilities
                        .warnings
                        .iter()
                        .any(|w| w == "file_read_only_on_disk")
                    {
                        session
                            .capabilities
                            .warnings
                            .push("file_read_only_on_disk".to_owned());
                    }
                } else if let Some(sub) = doc_core::EditSubFormat::from_path(&session.path) {
                    session.capabilities = sub.capabilities();
                }
                if clear_dirty_and_history {
                    session.dirty = false;
                    session.can_undo = false;
                    session.can_redo = false;
                }
            }
        }
        self.set_text_runtime_meta(doc_id, runtime)
    }

    pub fn update_entry_after_save(
        &self,
        doc_id: &str,
        file_size_bytes: u64,
        baseline: FileFingerprint,
        runtime: Option<TextEditRuntimeMeta>,
    ) -> DocResult<()> {
        {
            let mut docs = self.documents.write().map_err(|_| DocError::EngineFailure {
                detail: "document registry lock poisoned".to_owned(),
            })?;
            let entry = docs.get_mut(doc_id).ok_or_else(|| DocError::NotFound {
                id: doc_id.to_owned(),
            })?;
            entry.meta.file_size_bytes = file_size_bytes;
        }
        {
            let mut sessions = self
                .edit_sessions
                .write()
                .map_err(|_| DocError::EngineFailure {
                    detail: "edit session lock poisoned".to_owned(),
                })?;
            if let Some(session) = sessions.get_mut(doc_id) {
                session.baseline = baseline;
                session.dirty = false;
            }
        }
        if let Some(rt) = runtime {
            self.set_text_runtime_meta(doc_id, rt)?;
        }
        Ok(())
    }

    pub fn rebind_entry_path(
        &self,
        doc_id: &str,
        target: RebindEntryTarget<'_>,
    ) -> DocResult<(DocumentMeta, EditSessionMeta)> {
        let canonical =
            std::fs::canonicalize(target.new_path).unwrap_or_else(|_| target.new_path.to_path_buf());
        let path_str = target.new_path.to_string_lossy().into_owned();
        let title = target
            .new_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("File")
            .to_owned();

        let updated_meta = {
            let mut docs = self.documents.write().map_err(|_| DocError::EngineFailure {
                detail: "document registry lock poisoned".to_owned(),
            })?;
            let entry = docs.get_mut(doc_id).ok_or_else(|| DocError::NotFound {
                id: doc_id.to_owned(),
            })?;
            entry.original_path = target.new_path.to_path_buf();
            entry.canonical_path = canonical;
            entry.meta.path.clone_from(&path_str);
            entry.meta.title = title;
            entry.meta.format = target.new_format;
            entry.meta.file_size_bytes = target.new_file_size_bytes;
            entry.meta.clone()
        };

        let updated_session = {
            let mut sessions = self
                .edit_sessions
                .write()
                .map_err(|_| DocError::EngineFailure {
                    detail: "edit session lock poisoned".to_owned(),
                })?;
            if let Some(existing) = sessions.get_mut(doc_id) {
                existing.path = target.new_path.to_path_buf();
                existing.capabilities = target.new_caps;
                existing.baseline = target.new_baseline;
                existing.dirty = false;
                existing.clone()
            } else {
                let created = EditSessionMeta {
                    doc_id: doc_id.to_owned(),
                    path: target.new_path.to_path_buf(),
                    capabilities: target.new_caps,
                    baseline: target.new_baseline,
                    dirty: false,
                    can_undo: false,
                    can_redo: false,
                };
                sessions.insert(doc_id.to_owned(), created.clone());
                created
            }
        };

        self.set_text_runtime_meta(doc_id, target.runtime)?;
        Ok((updated_meta, updated_session))
    }

    #[must_use]
    pub fn list_dirty_doc_ids(&self) -> Vec<String> {
        self.edit_sessions
            .read()
            .map(|guard| {
                guard
                    .values()
                    .filter(|s| s.dirty)
                    .map(|s| s.doc_id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[must_use]
    pub fn has_any_edit_sessions(&self) -> bool {
        self.edit_sessions
            .read()
            .map(|guard| !guard.is_empty())
            .unwrap_or(false)
    }

    pub fn read_overlay(&self) -> DocResult<OverlayState> {
        self.overlay
            .read()
            .map(|g| g.clone())
            .map_err(|_| DocError::EngineFailure {
                detail: "overlay state lock poisoned".to_owned(),
            })
    }

    pub fn update_overlay<F>(&self, app: &AppHandle, mutator: F) -> DocResult<OverlayState>
    where
        F: FnOnce(&mut OverlayState),
    {
        let (prev_no_activate, next) = {
            let mut guard = self.overlay.write().map_err(|_| DocError::EngineFailure {
                detail: "overlay state lock poisoned".to_owned(),
            })?;
            let prev = guard.effective_no_activate();
            mutator(&mut guard);
            (prev, guard.clone())
        };

        if let Some(window) = app.get_webview_window("main") {
            apply_overlay_to_window(&window, &next);
            // Fix Windows WS_EX_NOACTIVATE first-click swallowing when entering Edit/Search/Settings.
            if prev_no_activate && !next.effective_no_activate() && !next.ghost_mode {
                let _ = window.set_focus();
            }
        }
        let _ = app.emit("overlay://state-changed", &next);
        Ok(next)
    }

    pub fn read_settings(&self) -> DocResult<PinPaneSettings> {
        self.settings
            .read()
            .map(|g| g.clone())
            .map_err(|_| DocError::EngineFailure {
                detail: "settings lock poisoned".to_owned(),
            })
    }

    #[must_use]
    pub fn office_convert_config(&self) -> OfficeConvertConfig {
        self.read_settings()
            .map(|s| OfficeConvertConfig {
                include_hidden_slides: s.office_render_hidden_slides,
                xlsx_ui_script: s.office_xlsx_ui_script,
            })
            .unwrap_or_default()
    }

    pub fn update_settings_and_persist(
        &self,
        app: &AppHandle,
        next_settings: PinPaneSettings,
    ) -> DocResult<PinPaneSettings> {
        let clean = next_settings.sanitized();
        save_settings(&self.config_dir, &clean)?;

        {
            let mut guard = self.settings.write().map_err(|_| DocError::EngineFailure {
                detail: "settings lock poisoned".to_owned(),
            })?;
            *guard = clean.clone();
        }

        let _ = app.emit("app://settings-changed", &clean);
        crate::tray::refresh_menu(app);
        #[cfg(windows)]
        crate::quick::apply_settings(app, &clean);
        Ok(clean)
    }

    pub fn set_always_on_top_and_persist(
        &self,
        app: &AppHandle,
        enabled: bool,
    ) -> DocResult<OverlayState> {
        let next_overlay = self.update_overlay(app, |s| s.always_on_top = enabled)?;
        self.persist_always_on_top_setting(app, next_overlay.always_on_top);
        Ok(next_overlay)
    }

    pub fn toggle_always_on_top_and_persist(&self, app: &AppHandle) -> DocResult<OverlayState> {
        let next_overlay = self.update_overlay(app, |s| s.always_on_top = !s.always_on_top)?;
        self.persist_always_on_top_setting(app, next_overlay.always_on_top);
        Ok(next_overlay)
    }

    fn persist_always_on_top_setting(&self, app: &AppHandle, enabled: bool) {
        if let Ok(mut settings) = self.read_settings()
            && settings.default_always_on_top != enabled
        {
            settings.default_always_on_top = enabled;
            let _ = self.update_settings_and_persist(app, settings);
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn set_pending_update(&self, update: Option<tauri_plugin_updater::Update>) {
        if let Ok(mut guard) = self.pending_update.lock() {
            *guard = update;
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn take_pending_update(&self) -> Option<tauri_plugin_updater::Update> {
        self.pending_update.lock().ok().and_then(|mut guard| guard.take())
    }

    pub fn read_window_state(&self) -> DocResult<WindowStateInfo> {
        self.window_state
            .read()
            .map(|g| g.clone())
            .map_err(|_| DocError::EngineFailure {
                detail: "window state lock poisoned".to_owned(),
            })
    }

    pub fn set_window_state_and_emit(
        &self,
        app: &AppHandle,
        next: WindowStateInfo,
    ) -> DocResult<WindowStateInfo> {
        {
            let mut guard = self
                .window_state
                .write()
                .map_err(|_| DocError::EngineFailure {
                    detail: "window state lock poisoned".to_owned(),
                })?;
            *guard = next.clone();
        }
        let _ = app.emit("app://window-state-changed", &next);
        Ok(next)
    }

    pub fn activate_preset_guard(&self) -> FlagGuard<'_> {
        FlagGuard::activate(&self.applying_window_preset)
    }

    pub fn snapshot_normal_bounds(&self, window: &WebviewWindow) {
        if window.is_minimized().unwrap_or(false)
            || window.is_fullscreen().unwrap_or(false)
            || window.is_maximized().unwrap_or(false)
        {
            return;
        }
        let Ok(pos) = window.outer_position() else {
            return;
        };
        let Ok(size) = window.outer_size() else {
            return;
        };
        let width = i32::try_from(size.width).unwrap_or(1120);
        let height = i32::try_from(size.height).unwrap_or(760);
        if !SavedWindowBounds::is_sane_normal_rect(pos.x, pos.y, width, height) {
            return;
        }
        if let Ok(mut cache) = self.bounds_cache.lock() {
            cache.last_normal = Some(WindowRect {
                x: pos.x,
                y: pos.y,
                width,
                height,
            });
        }
    }

    #[must_use]
    pub fn last_normal_rect(&self, window: &WebviewWindow) -> WindowRect {
        if let Ok(cache) = self.bounds_cache.lock() {
            if let Some(rect) = cache.last_normal
                && SavedWindowBounds::is_sane_normal_rect(rect.x, rect.y, rect.width, rect.height)
            {
                return rect;
            }
            if let Some(pending) = cache.pending
                && pending.has_sane_rect()
            {
                return pending.rect();
            }
            if let Some(persisted) = cache.last_persisted
                && persisted.has_sane_rect()
            {
                return persisted.rect();
            }
        }
        if let Some(saved) = load_window_bounds(&self.config_dir) {
            return saved.rect();
        }
        compute_preset_rect(WindowPreset::Standard, current_work_area(window)).unwrap_or(
            WindowRect {
                x: 100,
                y: 100,
                width: 1120,
                height: 760,
            },
        )
    }

    pub fn seed_bounds_cache(&self, bounds: SavedWindowBounds) {
        if !bounds.has_sane_rect() {
            return;
        }
        if let Ok(mut cache) = self.bounds_cache.lock() {
            cache.last_persisted = Some(bounds);
            cache.pending = None;
            cache.last_normal = Some(bounds.rect());
            cache.seq = cache.seq.wrapping_add(1);
        }
    }

    pub fn record_bounds(&self, app: &AppHandle, next: SavedWindowBounds, force: bool) {
        if !next.has_sane_rect() {
            return;
        }

        let trailing_seq = {
            let Ok(mut cache) = self.bounds_cache.lock() else {
                return;
            };
            if !next.is_maximized && !next.is_fullscreen {
                cache.last_normal = Some(next.rect());
            }
            if cache.last_persisted == Some(next) {
                cache.pending = None;
                cache.seq = cache.seq.wrapping_add(1);
                return;
            }
            cache.seq = cache.seq.wrapping_add(1);
            let seq = cache.seq;
            let write_due = force
                || cache
                    .last_write_at
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(250));
            if write_due {
                cache.pending = None;
                if save_window_bounds(&self.config_dir, &next).is_ok() {
                    cache.last_persisted = Some(next);
                    cache.last_write_at = Some(Instant::now());
                }
                None
            } else {
                cache.pending = Some(next);
                Some(seq)
            }
        };

        if let Some(seq) = trailing_seq {
            let app_handle = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                std::thread::sleep(Duration::from_millis(280));
                flush_pending_bounds(&app_handle, seq);
            });
        }
    }
}

fn flush_pending_bounds(app: &AppHandle, expected_seq: u64) {
    let state = app.state::<AppState>();
    let Ok(mut cache) = state.bounds_cache.lock() else {
        return;
    };
    if cache.seq != expected_seq {
        return;
    }
    if let Some(next) = cache.pending.take()
        && cache.last_persisted.as_ref() != Some(&next)
        && save_window_bounds(&state.config_dir, &next).is_ok()
    {
        cache.last_persisted = Some(next);
        cache.last_write_at = Some(Instant::now());
    }
}

/// Synchronize OS overlay window flags (`Always-on-Top`, `Dynamic No-Activate`, `Ghost Mode`, `Opacity`).
pub fn apply_overlay_to_window(window: &WebviewWindow, state: &OverlayState) {
    let _ = window.set_always_on_top(state.always_on_top);
    let _ = window.set_ignore_cursor_events(state.ghost_mode);

    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = window.hwnd() {
            let raw = hwnd.0 as isize;
            if let Err(err) = overlay_os::apply_overlay_styles(raw, state) {
                tracing::warn!(error = %err, "Failed applying Windows overlay styles");
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = overlay_os::apply_overlay_styles(0, state);
    }
}

/// Apply saved window bounds on startup or recover window safely onto primary monitor.
pub fn restore_or_apply_startup_bounds(app: &AppHandle, window: &WebviewWindow) {
    let state = app.state::<AppState>();
    let Ok(settings) = state.read_settings() else {
        recover_window_visibility(window);
        return;
    };

    if settings.remember_window_bounds
        && let Some(saved) = load_window_bounds(&state.config_dir)
    {
        let _guard = FlagGuard::activate(&state.restoring_startup_bounds);
        let monitors = overlay_os::connected_monitors();
        let safe = if monitors.is_empty() {
            saved.rect()
        } else {
            overlay_os::ensure_window_visible(saved.rect(), &monitors)
        };
        let target_size = PhysicalSize::new(
            u32::try_from(safe.width.max(360)).unwrap_or(1120),
            u32::try_from(safe.height.max(280)).unwrap_or(760),
        );
        // Set size before position so intermediate Moved events never record default dimensions,
        // then re-apply size in case moving crossed onto a different-DPI monitor.
        let _ = window.set_size(target_size);
        let _ = window.set_position(PhysicalPosition::new(safe.x, safe.y));
        let _ = window.set_size(target_size);

        if saved.is_fullscreen {
            let _ = window.set_fullscreen(true);
        } else if saved.is_maximized {
            let _ = window.maximize();
        }

        let actual_maximized = window.is_maximized().unwrap_or(saved.is_maximized);
        let actual_fullscreen = window.is_fullscreen().unwrap_or(saved.is_fullscreen);
        let active_preset = if actual_fullscreen {
            WindowPreset::Fullscreen
        } else if actual_maximized {
            WindowPreset::Maximized
        } else if matches!(
            saved.active_preset,
            WindowPreset::Maximized | WindowPreset::Fullscreen
        ) {
            WindowPreset::Standard
        } else {
            saved.active_preset
        };

        let restored_bounds = SavedWindowBounds {
            x: safe.x,
            y: safe.y,
            width: safe.width,
            height: safe.height,
            is_maximized: actual_maximized,
            is_fullscreen: actual_fullscreen,
            active_preset,
        };
        if safe == saved.rect()
            && actual_maximized == saved.is_maximized
            && actual_fullscreen == saved.is_fullscreen
            && active_preset == saved.active_preset
        {
            state.seed_bounds_cache(restored_bounds);
        } else {
            state.seed_bounds_cache(saved);
            state.record_bounds(app, restored_bounds, true);
        }

        let _ = state.set_window_state_and_emit(
            app,
            WindowStateInfo {
                is_maximized: actual_maximized,
                is_fullscreen: actual_fullscreen,
                active_preset,
            },
        );
        return;
    }

    let _ = apply_preset_on_window(app, window, settings.default_window_preset);
    recover_window_visibility(window);
}

/// Sync live window state (`isMaximized`/`isFullscreen`/`activePreset`) and persist bounds safely.
pub fn persist_current_bounds_if_normal(app: &AppHandle, window: &WebviewWindow) {
    sync_and_persist_window_bounds(app, window, false);
}

/// Immediately flush current window bounds and maximized/fullscreen state when enabled.
pub fn persist_window_bounds_now(app: &AppHandle, window: &WebviewWindow) {
    sync_and_persist_window_bounds(app, window, true);
}

fn sync_and_persist_window_bounds(app: &AppHandle, window: &WebviewWindow, force: bool) {
    let state = app.state::<AppState>();
    if state.restoring_startup_bounds.load(Ordering::SeqCst)
        || state.applying_window_preset.load(Ordering::SeqCst)
    {
        return;
    }
    if window.is_minimized().unwrap_or(false) {
        return;
    }

    let is_fullscreen = window.is_fullscreen().unwrap_or(false);
    let is_maximized = window.is_maximized().unwrap_or(false);
    let remember_bounds = state
        .read_settings()
        .map(|s| s.remember_window_bounds)
        .unwrap_or(false);
    let current_ws = state.read_window_state().unwrap_or_default();

    if is_fullscreen || is_maximized {
        let next_preset = if is_fullscreen {
            WindowPreset::Fullscreen
        } else {
            WindowPreset::Maximized
        };
        if current_ws.is_maximized != is_maximized
            || current_ws.is_fullscreen != is_fullscreen
            || current_ws.active_preset != next_preset
        {
            let _ = state.set_window_state_and_emit(
                app,
                WindowStateInfo {
                    is_maximized,
                    is_fullscreen,
                    active_preset: next_preset,
                },
            );
        }

        if !remember_bounds {
            return;
        }
        let normal = state.last_normal_rect(window);
        let bounds = SavedWindowBounds {
            x: normal.x,
            y: normal.y,
            width: normal.width,
            height: normal.height,
            is_maximized,
            is_fullscreen,
            active_preset: next_preset,
        };
        state.record_bounds(app, bounds, force);
        return;
    }

    let Ok(pos) = window.outer_position() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let width = i32::try_from(size.width).unwrap_or(1120);
    let height = i32::try_from(size.height).unwrap_or(760);
    if !SavedWindowBounds::is_sane_normal_rect(pos.x, pos.y, width, height) {
        return;
    }

    let next_preset = if current_ws.is_maximized
        || current_ws.is_fullscreen
        || matches!(
            current_ws.active_preset,
            WindowPreset::Maximized | WindowPreset::Fullscreen
        ) {
        WindowPreset::Standard
    } else {
        current_ws.active_preset
    };

    if current_ws.is_maximized
        || current_ws.is_fullscreen
        || current_ws.active_preset != next_preset
    {
        let _ = state.set_window_state_and_emit(
            app,
            WindowStateInfo {
                is_maximized: false,
                is_fullscreen: false,
                active_preset: next_preset,
            },
        );
    }

    if !remember_bounds {
        return;
    }

    let bounds = SavedWindowBounds {
        x: pos.x,
        y: pos.y,
        width,
        height,
        is_maximized: false,
        is_fullscreen: false,
        active_preset: next_preset,
    };
    state.record_bounds(app, bounds, force);
}

/// Apply a named window sizing preset (`Compact`, `SideLeft`, `SideRight`, `Standard`, `Maximized`, `Fullscreen`).
pub fn apply_preset_on_window(
    app: &AppHandle,
    window: &WebviewWindow,
    preset: WindowPreset,
) -> DocResult<WindowStateInfo> {
    let state = app.state::<AppState>();

    if matches!(preset, WindowPreset::Maximized | WindowPreset::Fullscreen) {
        state.snapshot_normal_bounds(window);
    }

    let mut applied_rect: Option<WindowRect> = None;
    {
        let _guard = state.activate_preset_guard();
        match preset {
            WindowPreset::Fullscreen => {
                let _ = window.set_fullscreen(true);
            }
            WindowPreset::Maximized => {
                if window.is_fullscreen().unwrap_or(false) {
                    let _ = window.set_fullscreen(false);
                }
                let _ = window.maximize();
            }
            other => {
                if window.is_fullscreen().unwrap_or(false) {
                    let _ = window.set_fullscreen(false);
                }
                if window.is_maximized().unwrap_or(false) {
                    let _ = window.unmaximize();
                }

                let work_area = current_work_area(window);
                if let Some(rect) = compute_preset_rect(other, work_area) {
                    let target_size = PhysicalSize::new(
                        u32::try_from(rect.width.max(360)).unwrap_or(1120),
                        u32::try_from(rect.height.max(280)).unwrap_or(760),
                    );
                    let _ = window.set_size(target_size);
                    let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
                    applied_rect = Some(rect);
                }
            }
        }
    }

    let is_maximized = window
        .is_maximized()
        .unwrap_or(preset == WindowPreset::Maximized);
    let is_fullscreen = window
        .is_fullscreen()
        .unwrap_or(preset == WindowPreset::Fullscreen);
    let info = WindowStateInfo {
        is_maximized,
        is_fullscreen,
        active_preset: preset,
    };

    if let Ok(overlay) = state.read_overlay() {
        apply_overlay_to_window(window, &overlay);
    }

    let emitted = state.set_window_state_and_emit(app, info)?;

    if state
        .read_settings()
        .map(|s| s.remember_window_bounds)
        .unwrap_or(false)
    {
        if let Some(rect) = applied_rect {
            state.record_bounds(
                app,
                SavedWindowBounds {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: rect.height,
                    is_maximized,
                    is_fullscreen,
                    active_preset: preset,
                },
                true,
            );
        } else {
            persist_window_bounds_now(app, window);
        }
    }

    Ok(emitted)
}

#[must_use]
pub fn current_work_area(window: &WebviewWindow) -> WindowRect {
    if let Ok(Some(monitor)) = window.current_monitor() {
        let area = monitor.work_area();
        return WindowRect {
            x: area.position.x,
            y: area.position.y,
            width: i32::try_from(area.size.width).unwrap_or(1280),
            height: i32::try_from(area.size.height).unwrap_or(720),
        };
    }

    let monitors = overlay_os::connected_monitors();
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map(|m| m.work_area)
        .unwrap_or(WindowRect {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
        })
}

/// Prevent window from opening off-screen when an external monitor was disconnected.
pub fn recover_window_visibility(window: &WebviewWindow) {
    let monitors = overlay_os::connected_monitors();
    if monitors.is_empty() {
        return;
    }

    if window.is_minimized().unwrap_or(false)
        || window.is_fullscreen().unwrap_or(false)
        || window.is_maximized().unwrap_or(false)
    {
        return;
    }

    let Ok(pos) = window.outer_position() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let width = i32::try_from(size.width).unwrap_or(1120);
    let height = i32::try_from(size.height).unwrap_or(760);
    if !SavedWindowBounds::is_sane_normal_rect(pos.x, pos.y, width, height) {
        return;
    }

    let current = WindowRect {
        x: pos.x,
        y: pos.y,
        width,
        height,
    };

    let safe = overlay_os::ensure_window_visible(current, &monitors);
    if safe != current {
        tracing::info!(?current, ?safe, "Recovered off-screen window onto active monitor");
        let _ = window.set_position(PhysicalPosition::new(safe.x, safe.y));
        let _ = window.set_size(PhysicalSize::new(
            u32::try_from(safe.width.max(360)).unwrap_or(1120),
            u32::try_from(safe.height.max(280)).unwrap_or(760),
        ));
    }
}

/// Unsaved edits stay tied to the file version they started from, so a later save still notices
/// that another program changed the file.
fn keep_old_baseline(dirty: bool, clear_dirty: bool) -> bool {
    dirty && !clear_dirty
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_copies_go_although_the_viewer_still_holds_one_for_a_moment()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane-edit-copies-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("base.pdf"), b"secret")?;
        std::fs::write(dir.join("3.pdf"), b"shown")?;
        let mut open = std::fs::OpenOptions::new();
        open.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::share_mode(&mut open, 1);
        let held = open.open(dir.join("3.pdf"))?;
        let viewer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        remove_edit_copies(&dir);
        assert!(!dir.exists());
        viewer.join().map_err(|_| "viewer")?;
        Ok(())
    }

    #[test]
    fn only_unsaved_edits_keep_the_old_baseline() {
        assert!(keep_old_baseline(true, false));
        assert!(!keep_old_baseline(true, true));
        assert!(!keep_old_baseline(false, false));
        assert!(!keep_old_baseline(false, true));
    }
}
