//! The main window comes and goes: while PinPane waits in the background it does not exist,
//! because a hidden WebView costs about as much memory as a visible one.

use std::sync::atomic::Ordering;
use std::sync::{Mutex, PoisonError};

use tauri::{AppHandle, Emitter, Manager, WebviewWindowBuilder};

use crate::state::{self, AppState};

const LABEL: &str = "main";

/// Show the window, building it again if the app was in the background.
pub fn show(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.show();
        let _ = win.unminimize();
        state::recover_window_visibility(&win);
        let _ = win.set_focus();
        return;
    }
    let app = app.clone();
    // Building a window inside an event handler deadlocks on Windows, so it gets its own thread.
    std::thread::spawn(move || {
        if let Err(err) = create(&app) {
            tracing::error!(error = %err, "main window could not be created");
        }
    });
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    // Several files opened at once must not build several windows.
    static BUILDING: Mutex<()> = Mutex::new(());
    let _guard = BUILDING.lock().unwrap_or_else(PoisonError::into_inner);
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    let Some(config) = app.config().app.windows.iter().find(|w| w.label == LABEL) else {
        return Err(tauri::Error::WindowNotFound);
    };
    let window = WebviewWindowBuilder::from_config(app, config)?.build()?;
    state::restore_or_apply_startup_bounds(app, &window);
    if let Ok(overlay) = app.state::<AppState>().read_overlay() {
        state::apply_overlay_to_window(&window, &overlay);
    }
    Ok(())
}

pub fn open_files(app: &AppHandle, paths: Vec<String>) {
    // The window may exist but not listen yet, so the paths wait here and the event only says to look.
    if let Ok(mut pending) = app.state::<AppState>().pending_open_paths.lock() {
        pending.extend(paths);
    }
    let _ = app.emit("app://open-path", ());
    show(app);
}

/// `page` is a settings page, or one add-on's own page as `packs/<add-on>`.
pub fn open_settings(app: &AppHandle, page: &str) {
    if app.get_webview_window(LABEL).is_some() {
        let _ = app.emit("app://open-settings", page);
    } else if let Ok(mut pending) = app.state::<AppState>().pending_settings_tab.lock() {
        *pending = Some(page.to_owned());
    }
    show(app);
}

/// The window may close now: wait in the background if the user wants that, otherwise exit.
pub fn leave(app: &AppHandle) {
    let state = app.state::<AppState>();
    let stay = state.read_settings().is_ok_and(|s| s.stays_in_background());
    if !stay || state.quitting.load(Ordering::SeqCst) {
        app.exit(0);
        return;
    }
    if let Some(win) = app.get_webview_window(LABEL)
        && let Err(err) = win.destroy()
    {
        tracing::error!(error = %err, "main window could not be closed");
        return;
    }
    state.close_all_documents();
    crate::library::forget_peeks();
    // The exit check stopped the Office pack for good; the wheel may still need it.
    state.packs.cancel_shutdown();
}
