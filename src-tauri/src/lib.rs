mod commands;
mod edit_commands;
#[cfg(windows)]
mod explorer;
mod library;
mod main_window;
mod pack_catalog;
mod pack_commands;
mod packs;
mod pdf_drafts;
mod pdf_edit_commands;
mod pdf_view_commands;
mod preview;
mod protocol;
#[cfg(windows)]
mod print;
#[cfg(windows)]
mod quick;
mod settings;
mod state;
mod text_edit_commands;
#[cfg(windows)]
mod thumbnails;
mod tray;
mod updater;

use std::ffi::OsStr;
use std::path::PathBuf;

use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::state::AppState;

pub fn run() {
    init_local_tracing();

    let builder = tauri::Builder::default()
        // Must be registered first so double-clicked files reuse the running PinPane window.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let args = argv.get(1..).unwrap_or_default();
            let paths = collect_cli_file_paths(args);
            match launch_mode(args) {
                #[cfg(windows)]
                LaunchMode::Quick => quick::open_at_pointer(app, paths),
                LaunchMode::Background => {}
                _ => main_window::open_files(app, paths),
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("pinpane", protocol::handle_protocol_request)
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if window.label() == quick::LABEL
                && let WindowEvent::Focused(false) = event
            {
                quick::on_blur(window.app_handle());
            }
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    if let Some(webview) = window.app_handle().get_webview_window("main") {
                        state::persist_current_bounds_if_normal(window.app_handle(), &webview);
                    }
                }
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    if commands::request_graceful_exit(window.app_handle(), false) {
                        main_window::leave(window.app_handle());
                    }
                }
                _ => {}
            }
        })
        .setup(|app| {
            let handle = app.handle();
            let app_state = AppState::initialize(handle)?;
            app.manage(app_state);

            let args: Vec<_> = std::env::args_os().skip(1).collect();
            let paths = collect_cli_file_paths(&args);
            let mode = launch_mode(&args);
            if mode == LaunchMode::Window {
                if let Ok(mut pending) = app.state::<AppState>().pending_open_paths.lock() {
                    pending.extend(paths.iter().cloned());
                }
                main_window::create(handle)?;
            }

            tray::setup_tray(handle)?;
            #[cfg(windows)]
            {
                quick::setup(handle)?;
                if mode == LaunchMode::Quick {
                    quick::open_at_pointer(handle, paths);
                }
            }
            register_global_hotkeys(handle);

            #[cfg(target_os = "macos")]
            let _ = app.handle().plugin(tauri_nspanel::init());

            Ok(())
        })
        .invoke_handler(only_own_commands(tauri::generate_handler![
            commands::open_document,
            commands::close_document,
            commands::read_sheet_window,
            library::library_folders,
            library::list_folder,
            library::describe_files,
            library::peek_file,
            commands::read_markdown_text,
            commands::search_pdf_page,
            commands::search_document_pages,
            commands::export_sheet_markdown,
            commands::get_overlay_state,
            commands::set_always_on_top,
            commands::set_no_activate,
            commands::set_ghost_mode,
            commands::set_opacity,
            commands::set_search_focus_override,
            commands::set_settings_focus_override,
            commands::get_saved_session,
            commands::save_session_state,
            commands::clear_saved_session,
            commands::take_pending_open_paths,
            commands::take_pending_settings_tab,
            commands::get_settings,
            commands::update_settings,
            commands::reset_settings,
            commands::clear_office_cache,
            commands::get_window_state,
            commands::apply_window_preset,
            commands::window_minimize,
            commands::window_toggle_maximize,
            commands::window_toggle_fullscreen,
            commands::window_close,
            commands::force_window_close,
            commands::check_for_update,
            commands::install_update,
            commands::licenses_path,
            commands::memory_now,
            commands::benchmark_binary_frame,
            edit_commands::probe_edit_capabilities,
            edit_commands::enter_edit_mode,
            edit_commands::exit_edit_mode,
            edit_commands::set_edit_dirty,
            edit_commands::sync_edit_focus_override,
            edit_commands::list_dirty_doc_ids,
            pack_commands::list_packs,
            pack_commands::refresh_pack_catalog,
            pack_commands::pack_guide_images,
            pack_commands::pack_sample_path,
            pack_commands::install_pack,
            pack_commands::uninstall_pack,
            pack_commands::set_pack_enabled,
            pack_commands::stop_pack_runtime,
            text_edit_commands::read_text_document_for_edit,
            text_edit_commands::write_text_recovery_draft,
            text_edit_commands::clear_text_recovery_draft,
            text_edit_commands::save_text_document,
            text_edit_commands::save_text_document_as,
            text_edit_commands::reload_text_document,
            text_edit_commands::check_edit_file_status,
            pdf_edit_commands::apply_pdf_edits,
            pdf_edit_commands::pdf_page_content,
            pdf_edit_commands::save_pdf_edits,
            pdf_edit_commands::stage_pdf_insert,
            pdf_edit_commands::extract_pdf_pages,
            pdf_edit_commands::pdf_to_word,
            pdf_edit_commands::close_pdf_edits,
            pdf_edit_commands::find_pdf_draft,
            pdf_edit_commands::restore_pdf_draft,
            pdf_edit_commands::discard_pdf_draft,
            pdf_view_commands::inspect_pdf_page_text,
            pdf_view_commands::inspect_pdf_page_annotations,
            pdf_view_commands::compare_pdf_documents_summary,
            pdf_view_commands::render_pdf_page_diff,
            #[cfg(windows)]
            quick::quick_view,
            #[cfg(windows)]
            quick::quick_convert,
            #[cfg(windows)]
            quick::quick_close,
            #[cfg(windows)]
            quick::quick_trash,
            #[cfg(windows)]
            quick::quick_office_preview,
            #[cfg(windows)]
            quick::quick_result,
        ]));

    match builder.build(tauri::generate_context!()) {
        Ok(app) => app.run(|app_handle, event| match event {
            // No window is left, but `leave` decided to wait in the background.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            RunEvent::Exit => {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.close_all_documents();
                    state.packs.shutdown_all();
                }
            }
            _ => {}
        }),
        Err(err) => {
            tracing::error!(error = %err, "PinPane exited with runtime error");
        }
    }
}

/// The wheel shows content of files nobody chose to open, so its page may call `quick_*` only.
fn only_own_commands(
    handler: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        let from_main = invoke.message.webview_ref().label() == "main";
        if from_main || invoke.message.command().starts_with("quick_") {
            return handler(invoke);
        }
        invoke.resolver.reject("not available in this window");
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchMode {
    Window,
    /// `--quick <file>`: only the wheel, from the right-click menu.
    Quick,
    /// `--background`: only the tray, when Windows starts.
    Background,
}

fn launch_mode<S: AsRef<OsStr>>(args: &[S]) -> LaunchMode {
    let has = |flag: &str| cfg!(windows) && args.iter().any(|a| a.as_ref() == flag);
    if has("--quick") {
        LaunchMode::Quick
    } else if has("--background") {
        LaunchMode::Background
    } else {
        LaunchMode::Window
    }
}

/// Windows started this process to wait in the tray, so it may not leave before it was used.
#[cfg(windows)]
fn started_to_wait() -> bool {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    launch_mode(&args) == LaunchMode::Background
}

fn collect_cli_file_paths<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .filter_map(|raw| {
            let lossy = raw.as_ref().to_string_lossy();
            let trimmed = lossy.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            if trimmed.is_empty() || trimmed.starts_with('-') {
                return None;
            }
            let path = PathBuf::from(trimmed);
            path.is_file().then(|| trimmed.to_owned())
        })
        .collect()
}

fn register_global_hotkeys(app: &AppHandle) {
    let shortcut_toggle_show = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyP);
    let shortcut_toggle_pin = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyT);
    let shortcut_toggle_ghost = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::KeyG);
    let shortcut_opacity_up = Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::ArrowUp);
    let shortcut_opacity_down =
        Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::ArrowDown);

    let plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(move |app_handle, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            if *shortcut == shortcut_toggle_show {
                tray::toggle_main_visibility(app_handle);
            } else if *shortcut == shortcut_toggle_pin {
                let st = app_handle.state::<AppState>();
                let _ = st.toggle_always_on_top_and_persist(app_handle);
            } else if *shortcut == shortcut_toggle_ghost {
                let st = app_handle.state::<AppState>();
                let _ = st.update_overlay(app_handle, |s| s.ghost_mode = !s.ghost_mode);
            } else if *shortcut == shortcut_opacity_up {
                let st = app_handle.state::<AppState>();
                let _ = st.update_overlay(app_handle, |s| {
                    s.opacity = (s.opacity + 0.08).clamp(0.20, 1.0);
                });
            } else if *shortcut == shortcut_opacity_down {
                let st = app_handle.state::<AppState>();
                let _ = st.update_overlay(app_handle, |s| {
                    s.opacity = (s.opacity - 0.08).clamp(0.20, 1.0);
                });
            }
        })
        .build();

    if let Err(err) = app.plugin(plugin) {
        tracing::warn!(error = %err, "Global shortcut plugin unavailable on this session");
        return;
    }

    for (label, shortcut) in [
        ("Alt+Shift+P", shortcut_toggle_show),
        ("Alt+Shift+T", shortcut_toggle_pin),
        ("Alt+Shift+G", shortcut_toggle_ghost),
        ("Alt+Shift+Up", shortcut_opacity_up),
        ("Alt+Shift+Down", shortcut_opacity_down),
    ] {
        if let Err(err) = app.global_shortcut().register(shortcut) {
            tracing::warn!(shortcut = label, error = %err, "Global shortcut could not be registered");
        }
    }
}

fn init_local_tracing() {
    let log_dir = std::env::temp_dir().join("pinpane-logs");
    let Ok(file_appender) = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("pinpane.log")
        .max_log_files(5)
        .build(&log_dir)
    else {
        return;
    };

    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,pinpane=debug"));

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_writer(file_appender))
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::collect_cli_file_paths;
    #[cfg(windows)]
    use super::{LaunchMode, launch_mode};

    #[cfg(windows)]
    #[test]
    fn launch_flags_choose_what_opens() {
        assert_eq!(launch_mode(&["a.pdf"]), LaunchMode::Window);
        assert_eq!(launch_mode(&["--quick", "a.pdf"]), LaunchMode::Quick);
        assert_eq!(launch_mode(&["--background"]), LaunchMode::Background);
    }

    #[test]
    fn collect_cli_file_paths_trims_quotes_and_skips_flags() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane_cli_{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let f = dir.join("quoted sample.md");
        std::fs::write(&f, b"# test")?;

        let quoted = format!("\"{}\"", f.display());
        let parsed = collect_cli_file_paths(["--flag", "-psn_0_123", quoted.as_str(), "missing.pdf"]);
        assert_eq!(parsed, vec![f.to_string_lossy().into_owned()]);

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
