use std::fs;
use std::path::{Path, PathBuf};

use doc_core::{AtomicFileWriter, DocError, DocResult, DocumentFormat};
use overlay_os::{WindowPreset, WindowRect, is_usable_trigger};
use serde::{Deserialize, Serialize};

/// Alt. Ctrl would clash with Windows, which copies a file dropped while Ctrl is held.
const DEFAULT_WHEEL_TRIGGER: u16 = 0x12;
const SETTINGS_FILENAME: &str = "settings.json";
const BOUNDS_FILENAME: &str = "window_bounds.json";
const SESSION_FILENAME: &str = "session.json";

/// Persisted PinPane user settings across sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PinPaneSettings {
    pub theme: String,
    pub language: String,
    pub default_window_preset: WindowPreset,
    pub auto_hide_chrome: bool,
    pub default_always_on_top: bool,
    pub default_no_activate: bool,
    pub default_opacity: f32,
    pub remember_window_bounds: bool,
    pub restore_last_session: bool,
    pub pdf_view_mode: String,
    pub pdf_zoom_mode: String,
    pub pdf_default_zoom_percent: u16,
    pub pdf_show_thumbnails: bool,
    pub office_render_hidden_slides: bool,
    pub office_xlsx_ui_script: String,
    pub sheet_auto_rtl: bool,
    pub sheet_dense_rows: bool,
    pub markdown_font_size: u16,
    pub edit_create_backup: bool,
    pub edit_backup_policy: String,
    pub edit_save_mode: String,
    pub edit_confirm_before_discard: bool,
    pub auto_check_updates: bool,
    pub wheel_enabled: bool,
    /// Windows virtual-key code of the key or mouse button that opens the quick wheel in a drag.
    pub wheel_trigger: u16,
    pub wheel_offer_seen: bool,
    /// Also offer sound, video, camera pictures and other rare formats.
    pub wheel_extra_formats: bool,
    pub run_in_background: bool,
    pub explorer_menu: bool,
    /// Pictures of the content on files in Explorer.
    pub explorer_thumbnails: bool,
    pub start_with_system: bool,
    pub last_open_directory: String,
    pub last_open_filter: String,
    /// Folders on the start page. Nothing chosen yet means the usual ones.
    pub library_folders: Option<Vec<String>>,
    /// The folder shown under the recent files. Nothing chosen means the first one that has files.
    pub start_folder: Option<String>,
    pub start_layout: String,
    pub start_show_recent: bool,
    pub start_show_folders: bool,
    pub start_recent_count: u8,
    /// Where the reading tools stand: `top`, `side` or `bottom`.
    pub read_bar_place: String,
    /// The tools in the bar, in order. Nothing chosen yet means the usual ones.
    pub read_bar_tools: Option<Vec<String>>,
}

/// Whether an installer put this copy here. A portable copy changes nothing in Windows unasked.
fn is_installed() -> bool {
    cfg!(windows)
        && std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").is_file())
}

impl Default for PinPaneSettings {
    fn default() -> Self {
        Self {
            theme: "dark".to_owned(),
            language: "ar".to_owned(),
            default_window_preset: WindowPreset::Standard,
            auto_hide_chrome: false,
            default_always_on_top: false,
            default_no_activate: false,
            default_opacity: 1.0,
            remember_window_bounds: true,
            restore_last_session: true,
            pdf_view_mode: "continuous".to_owned(),
            pdf_zoom_mode: "fitWidth".to_owned(),
            pdf_default_zoom_percent: 100,
            pdf_show_thumbnails: false,
            office_render_hidden_slides: false,
            office_xlsx_ui_script: "latin".to_owned(),
            sheet_auto_rtl: true,
            sheet_dense_rows: false,
            markdown_font_size: 15,
            edit_create_backup: true,
            edit_backup_policy: "originalOnce".to_owned(),
            edit_save_mode: "safeCopyPrompt".to_owned(),
            edit_confirm_before_discard: true,
            auto_check_updates: true,
            wheel_enabled: false,
            wheel_trigger: DEFAULT_WHEEL_TRIGGER,
            wheel_offer_seen: false,
            wheel_extra_formats: false,
            run_in_background: true,
            explorer_menu: false,
            explorer_thumbnails: is_installed(),
            start_with_system: false,
            last_open_directory: String::new(),
            last_open_filter: "all_supported".to_owned(),
            library_folders: None,
            start_folder: None,
            start_layout: "library".to_owned(),
            start_show_recent: true,
            start_show_folders: true,
            start_recent_count: 4,
            read_bar_place: "top".to_owned(),
            read_bar_tools: None,
        }
    }
}

impl PinPaneSettings {
    /// Language for text drawn outside the web UI: the tray and Explorer.
    #[must_use]
    pub fn is_english(&self) -> bool {
        #[cfg(windows)]
        if self.language == "auto" {
            return !overlay_os::drag_windows::system_language_is_arabic();
        }
        self.language == "en"
    }

    /// Theme for what is drawn outside the main window: the quick wheel.
    #[cfg(windows)]
    #[must_use]
    pub fn is_dark(&self) -> bool {
        if self.theme == "system" {
            return overlay_os::drag_windows::system_prefers_dark();
        }
        self.theme != "light"
    }

    /// Whether closing the window leaves PinPane in the tray: for the wheel, or because it starts
    /// with Windows to open files quickly.
    #[must_use]
    pub const fn stays_in_background(&self) -> bool {
        cfg!(windows)
            && self.run_in_background
            && (self.wheel_enabled || self.start_with_system)
    }

    /// Normalize any out-of-range user inputs safely.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            self.theme = "dark".to_owned();
        }
        if !matches!(self.language.as_str(), "ar" | "en" | "auto") {
            self.language = "ar".to_owned();
        }
        if !matches!(self.pdf_view_mode.as_str(), "continuous" | "single" | "grid") {
            self.pdf_view_mode = "continuous".to_owned();
        }
        if !matches!(self.pdf_zoom_mode.as_str(), "fitWidth" | "fitPage" | "custom") {
            self.pdf_zoom_mode = "fitWidth".to_owned();
        }
        if !matches!(self.office_xlsx_ui_script.as_str(), "latin" | "hangul") {
            self.office_xlsx_ui_script = "latin".to_owned();
        }
        if !matches!(self.edit_backup_policy.as_str(), "originalOnce" | "everySave") {
            self.edit_backup_policy = "originalOnce".to_owned();
        }
        if !matches!(self.edit_save_mode.as_str(), "safeCopyPrompt" | "directSave") {
            self.edit_save_mode = "safeCopyPrompt".to_owned();
        }
        if !matches!(
            self.last_open_filter.as_str(),
            "all_supported" | "pdf" | "sheets" | "text_md" | "office" | "images" | "all_files"
        ) {
            self.last_open_filter = "all_supported".to_owned();
        }
        if !matches!(self.start_layout.as_str(), "library" | "cover") {
            self.start_layout = "library".to_owned();
        }
        self.start_recent_count = self.start_recent_count.clamp(1, 12);
        if !matches!(self.read_bar_place.as_str(), "top" | "side" | "bottom") {
            self.read_bar_place = "top".to_owned();
        }
        if let Some(tools) = &mut self.read_bar_tools {
            // The interface skips names it does not know, so only repeats and junk go here.
            let mut seen = std::collections::HashSet::new();
            tools.retain(|name| (1..=24).contains(&name.len()) && seen.insert(name.clone()));
            tools.truncate(32);
        }
        if !is_usable_trigger(self.wheel_trigger) {
            self.wheel_trigger = DEFAULT_WHEEL_TRIGGER;
        }
        self.default_opacity = self.default_opacity.clamp(0.20, 1.0);
        self.pdf_default_zoom_percent = self.pdf_default_zoom_percent.clamp(50, 300);
        self.markdown_font_size = self.markdown_font_size.clamp(12, 24);
        self.last_open_directory = self.last_open_directory.trim().to_owned();
        self
    }
}

/// Persisted window geometry plus maximized/fullscreen/preset state in `window_bounds.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedWindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_maximized: bool,
    pub is_fullscreen: bool,
    pub active_preset: WindowPreset,
}

impl Default for SavedWindowBounds {
    fn default() -> Self {
        Self {
            x: 100,
            y: 100,
            width: 1120,
            height: 760,
            is_maximized: false,
            is_fullscreen: false,
            active_preset: WindowPreset::Standard,
        }
    }
}

impl SavedWindowBounds {
    #[must_use]
    pub const fn rect(self) -> WindowRect {
        WindowRect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }

    #[must_use]
    pub const fn is_sane_normal_rect(x: i32, y: i32, width: i32, height: i32) -> bool {
        x > -30_000 && y > -30_000 && width >= 360 && height >= 280
    }

    #[must_use]
    pub const fn has_sane_rect(self) -> bool {
        Self::is_sane_normal_rect(self.x, self.y, self.width, self.height)
    }
}

/// Live window state synchronized between Rust and the UI titlebar.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowStateInfo {
    pub is_maximized: bool,
    pub is_fullscreen: bool,
    pub active_preset: WindowPreset,
}

#[must_use]
pub fn settings_path(config_dir: &Path) -> PathBuf {
    config_dir.join(SETTINGS_FILENAME)
}

#[must_use]
pub fn bounds_path(config_dir: &Path) -> PathBuf {
    config_dir.join(BOUNDS_FILENAME)
}

#[must_use]
pub fn session_path(config_dir: &Path) -> PathBuf {
    config_dir.join(SESSION_FILENAME)
}

/// Per-tab reading viewport state saved for fast lazy session restore.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedTabViewState {
    pub current_page: usize,
    pub pdf_view_mode: String,
    pub zoom_mode: String,
    pub zoom_percent: u16,
    pub rotation_deg: u16,
    pub active_sheet: String,
    pub scroll_top: f64,
    pub markdown_view_mode: Option<String>,
}

impl Default for SavedTabViewState {
    fn default() -> Self {
        Self {
            current_page: 0,
            pdf_view_mode: "continuous".to_owned(),
            zoom_mode: "fitWidth".to_owned(),
            zoom_percent: 100,
            rotation_deg: 0,
            active_sheet: String::new(),
            scroll_top: 0.0,
            markdown_view_mode: None,
        }
    }
}

/// Persisted open-tab metadata entry stored in `session.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSessionTab {
    pub path: String,
    pub title: String,
    pub format: DocumentFormat,
    #[serde(default)]
    pub view_state: SavedTabViewState,
}

/// Full open-tab workspace session persisted atomically for quick restart restore.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedSessionState {
    pub active_path: Option<String>,
    pub tabs: Vec<SavedSessionTab>,
}

#[must_use]
pub fn load_saved_session(config_dir: &Path) -> SavedSessionState {
    let path = session_path(config_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return SavedSessionState::default();
    };
    serde_json::from_str::<SavedSessionState>(&raw).unwrap_or_default()
}

pub fn save_session_state(config_dir: &Path, session: &SavedSessionState) -> DocResult<()> {
    let mut bounded = session.clone();
    bounded.tabs.truncate(32);
    let json = serde_json::to_vec(&bounded).map_err(|err| DocError::EngineFailure {
        detail: format!("failed serializing session state: {err}"),
    })?;
    AtomicFileWriter::write_atomic(&session_path(config_dir), &json, false)
}

pub fn clear_saved_session(config_dir: &Path) -> DocResult<()> {
    let path = session_path(config_dir);
    if path.exists() {
        fs::remove_file(&path)?;
    }
    Ok(())
}

/// Load settings from disk, falling back cleanly to defaults if missing or malformed.
#[must_use]
pub fn load_settings(config_dir: &Path) -> PinPaneSettings {
    let path = settings_path(config_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return PinPaneSettings::default();
    };
    let Ok(settings) = serde_json::from_str::<PinPaneSettings>(&raw) else {
        return PinPaneSettings::default();
    };
    let settings = settings.sanitized();
    // Older versions kept a GitHub token here in plain text; writing the file again drops it.
    if raw.contains("\"githubUpdateToken\"")
        && let Err(err) = save_settings(config_dir, &settings)
    {
        tracing::warn!(error = %err, "The old update token could not be removed");
    }
    settings
}

/// Persist settings atomically (`tmp -> sync_all -> rename`) so crashes never corrupt JSON.
pub fn save_settings(config_dir: &Path, settings: &PinPaneSettings) -> DocResult<()> {
    let clean = settings.clone().sanitized();
    let json = serde_json::to_vec_pretty(&clean).map_err(|err| DocError::EngineFailure {
        detail: format!("failed serializing settings: {err}"),
    })?;
    AtomicFileWriter::write_atomic(&settings_path(config_dir), &json, false)
}

#[must_use]
pub fn load_window_bounds(config_dir: &Path) -> Option<SavedWindowBounds> {
    let raw = fs::read_to_string(bounds_path(config_dir)).ok()?;
    let parsed = serde_json::from_str::<SavedWindowBounds>(&raw).ok()?;
    parsed.has_sane_rect().then_some(parsed)
}

pub fn save_window_bounds(config_dir: &Path, bounds: &SavedWindowBounds) -> DocResult<()> {
    if !bounds.has_sane_rect() {
        return Ok(());
    }
    let json = serde_json::to_vec(bounds).map_err(|err| DocError::EngineFailure {
        detail: format!("failed serializing window bounds: {err}"),
    })?;
    AtomicFileWriter::write_atomic(&bounds_path(config_dir), &json, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_always_on_top_is_disabled() {
        assert!(!PinPaneSettings::default().default_always_on_top);
    }

    #[test]
    fn wheel_is_off_until_asked_for_and_keeps_only_working_triggers() {
        let fresh = PinPaneSettings::default();
        assert!(!fresh.wheel_enabled && !fresh.explorer_menu && !fresh.start_with_system);
        // The test program was not put in place by an installer.
        assert!(!fresh.explorer_thumbnails);
        assert!(!fresh.stays_in_background());
        assert_eq!(fresh.wheel_trigger, 0x12);
        assert!(!fresh.wheel_extra_formats);
        let trigger = |vk| {
            PinPaneSettings { wheel_trigger: vk, ..PinPaneSettings::default() }.sanitized().wheel_trigger
        };
        assert_eq!(trigger(0x51), 0x51);
        assert_eq!(trigger(5), 5);
        // The middle button makes Windows cancel the drag.
        assert_eq!(trigger(4), DEFAULT_WHEEL_TRIGGER);
    }

    #[test]
    fn closing_the_window_leaves_only_what_was_asked_to_wait() {
        let stays = |run_in_background, wheel_enabled, start_with_system| {
            PinPaneSettings {
                run_in_background,
                wheel_enabled,
                start_with_system,
                ..PinPaneSettings::default()
            }
            .stays_in_background()
        };
        assert_eq!(stays(true, true, false), cfg!(windows));
        // Started with Windows, so it goes back to waiting without the wheel too.
        assert_eq!(stays(true, false, true), cfg!(windows));
        assert!(!stays(true, false, false));
        assert!(!stays(false, true, true));
    }

    #[test]
    fn start_page_choices_stay_in_range() {
        let odd = PinPaneSettings {
            start_layout: "bench".to_owned(),
            start_recent_count: 0,
            ..PinPaneSettings::default()
        }
        .sanitized();
        assert_eq!((odd.start_layout.as_str(), odd.start_recent_count), ("library", 1));
    }

    #[test]
    fn reading_bar_choices_are_cleaned() {
        let names = |list: &[&str]| Some(list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        let odd = PinPaneSettings {
            read_bar_place: "left".to_owned(),
            read_bar_tools: names(&["find", "find", "", "page", &"x".repeat(99)]),
            ..PinPaneSettings::default()
        }
        .sanitized();
        assert_eq!(odd.read_bar_place, "top");
        assert_eq!(odd.read_bar_tools, names(&["find", "page"]));
        // Nothing chosen stays nothing chosen, so a new version may offer a better set.
        assert_eq!(PinPaneSettings::default().sanitized().read_bar_tools, None);
    }

    #[test]
    fn the_folder_on_the_start_page_is_read_and_written() -> Result<(), serde_json::Error> {
        // A file from an older version has no such field.
        assert_eq!(serde_json::from_str::<PinPaneSettings>("{}")?.start_folder, None);
        let chosen: PinPaneSettings = serde_json::from_str(r#"{"startFolder":"D:\\Work"}"#)?;
        assert_eq!(chosen.sanitized().start_folder.as_deref(), Some("D:\\Work"));
        Ok(())
    }

    #[test]
    fn a_token_saved_by_an_older_version_leaves_the_file() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane-old-token-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        fs::write(settings_path(&dir), r#"{"theme":"light","githubUpdateToken":"ghp_secret","editImageJpegQuality":80}"#)?;
        let loaded = load_settings(&dir);
        let kept = fs::read_to_string(settings_path(&dir));
        fs::remove_dir_all(&dir)?;
        assert_eq!(loaded.theme, "light");
        assert!(!kept?.contains("ghp_secret"));
        Ok(())
    }

    #[test]
    fn edit_save_mode_defaults_and_sanitizes() {
        assert_eq!(PinPaneSettings::default().edit_save_mode, "safeCopyPrompt");

        let invalid = PinPaneSettings {
            edit_save_mode: "unknown".to_owned(),
            ..PinPaneSettings::default()
        }
        .sanitized();
        assert_eq!(invalid.edit_save_mode, "safeCopyPrompt");

        let direct = PinPaneSettings {
            edit_save_mode: "directSave".to_owned(),
            ..PinPaneSettings::default()
        }
        .sanitized();
        assert_eq!(direct.edit_save_mode, "directSave");
    }

    #[cfg(windows)]
    #[test]
    fn the_wheel_follows_the_chosen_theme() {
        let with = |theme: &str| PinPaneSettings {
            theme: theme.to_owned(),
            ..PinPaneSettings::default()
        };
        assert!(with("dark").is_dark());
        assert!(!with("light").is_dark());
        assert_eq!(with("system").is_dark(), overlay_os::drag_windows::system_prefers_dark());
    }

    #[test]
    fn sanitizes_out_of_range_settings() {
        let dirty = PinPaneSettings {
            theme: "invalid".to_owned(),
            default_opacity: 0.01,
            pdf_default_zoom_percent: 999,
            markdown_font_size: 4,
            last_open_directory: "  C:\\Docs  ".to_owned(),
            last_open_filter: "unknown_filter".to_owned(),
            ..PinPaneSettings::default()
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.theme, "dark");
        assert!((clean.default_opacity - 0.20).abs() < f32::EPSILON);
        assert_eq!(clean.pdf_default_zoom_percent, 300);
        assert_eq!(clean.markdown_font_size, 12);
        assert_eq!(clean.last_open_directory, "C:\\Docs");
        assert_eq!(clean.last_open_filter, "all_supported");

        let valid_filter = PinPaneSettings {
            last_open_filter: "sheets".to_owned(),
            ..PinPaneSettings::default()
        }
        .sanitized();
        assert_eq!(valid_filter.last_open_filter, "sheets");
    }

    #[test]
    fn loads_legacy_and_extended_window_bounds_and_rejects_minimized_garbage()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_bounds_{}", std::process::id()));
        fs::create_dir_all(&dir)?;

        // Legacy `{x,y,width,height}` JSON loads cleanly with sane defaults.
        fs::write(
            bounds_path(&dir),
            r#"{"x":140,"y":90,"width":960,"height":640}"#,
        )?;
        let legacy = load_window_bounds(&dir);
        assert_eq!(
            legacy,
            Some(SavedWindowBounds {
                x: 140,
                y: 90,
                width: 960,
                height: 640,
                is_maximized: false,
                is_fullscreen: false,
                active_preset: WindowPreset::Standard,
            })
        );

        // Extended bounds round-trip preserves maximized & preset state.
        let extended = SavedWindowBounds {
            x: -1200,
            y: 40,
            width: 820,
            height: 700,
            is_maximized: true,
            is_fullscreen: false,
            active_preset: WindowPreset::Maximized,
        };
        save_window_bounds(&dir, &extended)?;
        assert_eq!(load_window_bounds(&dir), Some(extended));

        // Corrupted Windows minimize bounds `(-32000, -32000, 160, 28)` are rejected on load/save.
        let minimized_garbage = SavedWindowBounds {
            x: -32000,
            y: -32000,
            width: 160,
            height: 28,
            ..SavedWindowBounds::default()
        };
        save_window_bounds(&dir, &minimized_garbage)?;
        assert_eq!(load_window_bounds(&dir), Some(extended));

        fs::write(
            bounds_path(&dir),
            r#"{"x":-32000,"y":-32000,"width":160,"height":28}"#,
        )?;
        assert_eq!(load_window_bounds(&dir), None);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn saves_and_reloads_settings_atomically() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_settings_{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let custom = PinPaneSettings {
            theme: "light".to_owned(),
            language: "en".to_owned(),
            pdf_view_mode: "grid".to_owned(),
            markdown_font_size: 18,
            ..PinPaneSettings::default()
        };
        save_settings(&dir, &custom)?;
        let loaded = load_settings(&dir);
        assert_eq!(loaded, custom);

        let session = SavedSessionState {
            active_path: Some("C:\\notes.md".to_owned()),
            tabs: vec![SavedSessionTab {
                path: "C:\\notes.md".to_owned(),
                title: "notes.md".to_owned(),
                format: DocumentFormat::Markdown,
                view_state: SavedTabViewState {
                    scroll_top: 142.5,
                    ..SavedTabViewState::default()
                },
            }],
        };
        save_session_state(&dir, &session)?;
        assert_eq!(load_saved_session(&dir), session);
        clear_saved_session(&dir)?;
        assert!(load_saved_session(&dir).tabs.is_empty());

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
