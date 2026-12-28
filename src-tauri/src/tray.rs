#[cfg(windows)]
use tauri::menu::CheckMenuItem;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::main_window;
use crate::state::AppState;

const TRAY_ID: &str = "pinpane-tray";

/// Setup System Tray with mandatory Ghost Mode Anti-Lockout emergency disable action.
pub fn setup_tray(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&build_menu(app)?)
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
            "settings" => {
                main_window::open_settings(app, if cfg!(windows) { "wheel" } else { "window" });
            }
            #[cfg(windows)]
            "pause_wheel" => {
                crate::quick::toggle_pause(app);
                refresh_menu(app);
            }
            "quit" if crate::commands::request_graceful_exit(app, true) => {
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

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let settings = app.state::<AppState>().read_settings().unwrap_or_default();
    let english = settings.is_english();
    let label = |ar: &'static str, en: &'static str| if english { en } else { ar };
    let menu = Menu::new(app)?;
    for (id, ar, en) in [
        ("toggle_show", "إظهار / إخفاء PinPane", "Show / hide PinPane"),
        ("settings", "الإعدادات", "Settings"),
        ("toggle_pin", "تبديل التثبيت (Always-on-Top)", "Toggle always on top"),
        ("disable_ghost", "إيقاف وضع الشبح فورًا (Anti-Lockout)", "Turn ghost mode off"),
    ] {
        menu.append(&MenuItem::with_id(app, id, label(ar, en), true, None::<&str>)?)?;
    }
    #[cfg(windows)]
    if settings.wheel_enabled {
        let paused = app.try_state::<crate::quick::QuickState>().is_some_and(|q| q.is_paused());
        let text = label("إيقاف العجلة مؤقتًا", "Pause the quick wheel");
        menu.append(&CheckMenuItem::with_id(app, "pause_wheel", text, true, paused, None::<&str>)?)?;
    }
    menu.append(&MenuItem::with_id(app, "quit", label("خروج", "Quit"), true, None::<&str>)?)?;
    Ok(menu)
}

/// The menu text and items follow the settings.
pub fn refresh_menu(app: &AppHandle) {
    if let Some(tray) = app.tray_by_id(TRAY_ID)
        && let Ok(menu) = build_menu(app)
    {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn toggle_main_visibility(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main")
        && win.is_visible().unwrap_or(true)
        && !win.is_minimized().unwrap_or(false)
    {
        let _ = win.hide();
        return;
    }
    main_window::show(app);
}
