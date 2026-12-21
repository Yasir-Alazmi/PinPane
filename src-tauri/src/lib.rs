mod commands;
mod edit_commands;
mod protocol;
mod settings;
mod state;
mod text_edit_commands;
mod tray;
mod updater;

use std::path::PathBuf;

use tauri::{AppHandle, Emitter, Manager, WindowEvent};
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
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                state::recover_window_visibility(&win);
            }
            if let Some(file_arg) = argv.get(1)
                && PathBuf::from(file_arg).is_file()
            {
                let _ = app.emit("app://open-path", file_arg);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("pinpane", protocol::handle_protocol_request)
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    if let Some(webview) = window.app_handle().get_webview_window("main") {
                        state::persist_current_bounds_if_normal(window.app_handle(), &webview);
                    }
                }
                WindowEvent::CloseRequested { api, .. }
                    if !commands::request_graceful_exit(window.app_handle()) =>
                {
                    api.prevent_close();
                }
                _ => {}
            }
        })
        .setup(|app| {
            let handle = app.handle();
            let app_state = AppState::initialize(handle)?;
            app.manage(app_state);

            if let Some(window) = app.get_webview_window("main") {
                state::restore_or_apply_startup_bounds(handle, &window);
                if let Ok(overlay) = app.state::<AppState>().read_overlay() {
                    state::apply_overlay_to_window(&window, &overlay);
                }
            }

            tray::setup_tray(handle)?;
            register_global_hotkeys(handle);

            #[cfg(target_os = "macos")]
            let _ = app.handle().plugin(tauri_nspanel::init());

            let startup_paths: Vec<String> = std::env::args()
                .skip(1)
                .filter(|arg| PathBuf::from(arg).is_file())
                .collect();
            if !startup_paths.is_empty()
                && let Ok(mut pending) = app.state::<AppState>().pending_open_paths.lock()
            {
                pending.extend(startup_paths);
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_document,
            commands::close_document,
            commands::read_sheet_window,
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
            commands::benchmark_binary_frame,
            edit_commands::probe_edit_capabilities,
            edit_commands::enter_edit_mode,
            edit_commands::exit_edit_mode,
            edit_commands::set_edit_dirty,
            edit_commands::sync_edit_focus_override,
            edit_commands::list_dirty_doc_ids,
            text_edit_commands::read_text_document_for_edit,
            text_edit_commands::write_text_recovery_draft,
            text_edit_commands::clear_text_recovery_draft,
            text_edit_commands::save_text_document,
            text_edit_commands::save_text_document_as,
            text_edit_commands::reload_text_document,
            text_edit_commands::check_edit_file_status,
        ]);

    if let Err(err) = builder.run(tauri::generate_context!()) {
        tracing::error!(error = %err, "PinPane exited with runtime error");
    }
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
    let _ = std::fs::create_dir_all(&log_dir);
    let file_appender = tracing_appender::rolling::daily(&log_dir, "pinpane.log");

    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,pinpane=debug"));

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_writer(file_appender))
        .try_init();
}
