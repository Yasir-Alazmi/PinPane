use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// Setup System Tray with mandatory Ghost Mode Anti-Lockout emergency disable action.
pub fn setup_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let toggle_visibility = MenuItem::with_id(app, "toggle_show", "إظهار / إخفاء PinPane", true, None::<&str>)?;
    let toggle_pin = MenuItem::with_id(app, "toggle_pin", "تبديل التثبيت (Always-on-Top)", true, None::<&str>)?;
    let disable_ghost = MenuItem::with_id(
        app,
        "disable_ghost",
        "إيقاف وضع الشبح فورًا (Anti-Lockout)",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "خروج", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&toggle_visibility, &toggle_pin, &disable_ghost, &quit],
    )?;

    let mut builder = TrayIconBuilder::with_id("pinpane-tray")
        .menu(&menu)
        .tooltip("PinPane — Floating Document Workspace")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "toggle_show" => toggle_main_visibility(app),
            "toggle_pin" => {
                let state = app.state::<AppState>();
                let _ = state.toggle_always_on_top_and_persist(app);
            }
            "disable_ghost" => {
                let state = app.state::<AppState>();
                let _ = state.update_overlay(app, |s| s.ghost_mode = false);
            }
            "quit" if crate::commands::request_graceful_exit(app) => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_visibility(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder.build(app)?;
    Ok(())
}

pub fn toggle_main_visibility(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(true);
        let is_minimized = win.is_minimized().unwrap_or(false);
        if is_visible && !is_minimized {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.unminimize();
            crate::state::recover_window_visibility(&win);
        }
    }
}
