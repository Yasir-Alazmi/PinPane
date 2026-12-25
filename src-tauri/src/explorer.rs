//! Registry entries that connect PinPane to Windows: the right-click item and starting with
//! Windows. Both live under the current user only and go away when the option is switched off.
//! `nsis/hooks.nsh` removes the same keys on uninstall, so keep the two in step.

use std::path::Path;

use convert::{EXTENSIONS, is_extra};
use overlay_os::drag_windows::{
    delete_user_registry_key, delete_user_registry_value, write_user_registry,
};
use tauri::AppHandle;

use crate::settings::PinPaneSettings;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn menu_key(app: &AppHandle, ext: &str) -> String {
    let id = &app.config().identifier;
    format!(r"Software\Classes\SystemFileAssociations\.{ext}\shell\{id}")
}

pub fn sync(app: &AppHandle, settings: &PinPaneSettings) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe = exe.to_string_lossy();
    let label = if settings.is_english() {
        "Preview and convert with PinPane"
    } else {
        "معاينة وتحويل بـ PinPane"
    };

    let mut failed = None;
    for (ext, _) in EXTENSIONS {
        let key = menu_key(app, ext);
        let wanted = settings.wheel_extra_formats || !is_extra(Path::new(&format!("a.{ext}")));
        if !(settings.explorer_menu && wanted) {
            delete_user_registry_key(&key);
            continue;
        }
        let written = write_user_registry(&key, "", label)
            .and_then(|()| write_user_registry(&key, "Icon", &exe))
            // Without this Explorer hides the item when more than 15 files are selected.
            .and_then(|()| write_user_registry(&key, "MultiSelectModel", "Player"))
            .and_then(|()| {
                write_user_registry(&format!(r"{key}\command"), "", &format!("\"{exe}\" --quick \"%1\""))
            });
        failed = failed.or(written.err());
    }

    let id = &app.config().identifier;
    if settings.start_with_system {
        let command = format!("\"{exe}\" --background");
        failed = failed.or(write_user_registry(RUN_KEY, id, &command).err());
    } else {
        delete_user_registry_value(RUN_KEY, id);
    }
    if let Some(err) = failed {
        tracing::warn!(error = %err, "Windows integration could not be registered");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstalling_removes_every_menu_entry() {
        let hooks = include_str!("../nsis/hooks.nsh");
        for (ext, _) in EXTENSIONS {
            assert!(hooks.contains(&format!("PINPANE_REMOVE_MENU \"{ext}\"")), "{ext}");
        }
    }
}
