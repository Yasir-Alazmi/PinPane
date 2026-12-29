//! Pictures of a file's content in Explorer. Explorer loads the small library built from
//! `crates/thumbs` into a helper process of its own; PinPane only registers it, for the current
//! user. The library is copied out of the install folder first, because Windows keeps it open and
//! an update could not replace it there. `nsis/hooks.nsh` undoes all of this on uninstall.

use std::fs;
use std::path::{Path, PathBuf};

use overlay_os::OverlayError;
use overlay_os::drag_windows::{
    delete_user_registry_key, delete_user_registry_value, file_types_changed, read_registry,
    write_user_registry,
};
use tauri::utils::config::FileAssociation;
use tauri::{AppHandle, Manager};

use crate::settings::PinPaneSettings;

const CLASSES: &str = r"Software\Classes";
/// How a file type names its thumbnail provider.
const PROVIDER: &str = r"ShellEx\{E357FCCD-A995-4576-B01F-234630154E96}";

/// Class ids in `crates/thumbs/src/lib.rs`, with the types each one draws.
const DRAWN: [(&str, &[&str]); 10] = [
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F60}", &["md", "markdown"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F61}", &["txt"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F62}", &["log"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F63}", &["ini"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F64}", &["conf"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F65}", &["json"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F66}", &["yaml", "yml"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F67}", &["toml"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F68}", &["csv"]),
    ("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F69}", &["tsv"]),
];

pub fn sync(app: &AppHandle, settings: &PinPaneSettings) {
    let (Ok(local), Ok(resources)) = (app.path().app_local_data_dir(), app.path().resource_dir()) else {
        return;
    };
    let folder = local.join("thumbnails");
    let types = drawn_types(app.config().bundle.file_associations.as_deref().unwrap_or_default());
    let changed = if settings.explorer_thumbnails {
        // A build from source may come without the library.
        let Ok(library) = fs::read(resources.join("resources/pinpane_thumbs.dll")) else {
            return;
        };
        turn_on(CLASSES, &folder, &library, &types)
    } else {
        Ok(turn_off(CLASSES, &folder, &types))
    };
    match changed {
        Ok(true) => file_types_changed(),
        Ok(false) => {}
        Err(err) => tracing::warn!(error = %err, "file pictures could not be registered"),
    }
}

/// The installer's names for the types drawn here. Photos and PDF files stay as they are.
fn drawn_types(associations: &[FileAssociation]) -> Vec<String> {
    let drawn = |ext: &str| DRAWN.iter().any(|(_, extensions)| extensions.contains(&ext));
    associations.iter()
        .filter(|association| association.ext.iter().any(|ext| drawn(&ext.0)))
        .filter_map(|association| association.name.clone())
        .collect()
}

/// Returns whether anything changed.
fn turn_on(classes: &str, folder: &Path, library: &[u8], types: &[String]) -> Result<bool, OverlayError> {
    let failed = |err: std::io::Error| OverlayError::PlatformFailure { detail: err.to_string() };
    fs::create_dir_all(folder).map_err(failed)?;
    let library = place(folder, library).map_err(failed)?;

    let mut changed = false;
    let mut set = |key: &str, name: &str, value: &str| {
        let key = format!(r"{classes}\{key}");
        let [current, _] = read_registry(&key, name);
        if current.as_deref() == Some(value) {
            return Ok(());
        }
        changed = true;
        write_user_registry(&key, name, value)
    };
    for (class, extensions) in DRAWN {
        let server = format!(r"CLSID\{class}\InprocServer32");
        set(&server, "", &library.to_string_lossy())?;
        set(&server, "ThreadingModel", "Apartment")?;
        for ext in extensions {
            if !drawn_by_another(classes, ext, class) {
                set(&format!(r".{ext}\{PROVIDER}"), "", class)?;
            }
        }
    }
    // Without this Windows puts PinPane's icon on the picture. Empty means none.
    for name in types.iter().filter(|name| opens_with_us(classes, name)) {
        set(name, "TypeOverlay", "")?;
    }

    // An older library may still be open in Explorer; the next start removes it.
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path() != library {
            let _ = fs::remove_file(entry.path());
        }
    }
    Ok(changed)
}

/// Returns whether anything changed.
fn turn_off(classes: &str, folder: &Path, types: &[String]) -> bool {
    let mut changed = false;
    for (class, extensions) in DRAWN {
        // Another copy of PinPane may be the one registered.
        let [library, _] = read_registry(&format!(r"{classes}\CLSID\{class}\InprocServer32"), "");
        if !library.is_some_and(|library| Path::new(&library).starts_with(folder)) {
            continue;
        }
        for ext in extensions {
            let key = format!(r"{classes}\.{ext}\{PROVIDER}");
            if matches!(read_registry(&key, ""), [Some(current), _] if current == class) {
                delete_user_registry_key(&key);
            }
        }
        delete_user_registry_key(&format!(r"{classes}\CLSID\{class}"));
        changed = true;
    }
    if changed {
        for name in types.iter().filter(|name| opens_with_us(classes, name)) {
            delete_user_registry_value(&format!(r"{classes}\{name}"), "TypeOverlay");
        }
    }
    // Fails while Explorer still has the library open; the next start tries again.
    let _ = fs::remove_dir_all(folder);
    changed
}

/// Writes the file under a name made from its content, so a new one never replaces an open one.
fn place(folder: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let hash = blake3::hash(bytes).to_hex();
    let path = folder.join(format!("{}.dll", hash.get(..16).unwrap_or_default()));
    if fs::read(&path).ok().as_deref() != Some(bytes) {
        fs::write(&path, bytes)?;
    }
    Ok(path)
}

fn drawn_by_another(classes: &str, ext: &str, class: &str) -> bool {
    [format!(r"{classes}\.{ext}\{PROVIDER}"), format!(r"{classes}\SystemFileAssociations\.{ext}\{PROVIDER}")]
        .iter()
        .flat_map(|key| read_registry(key, ""))
        .flatten()
        .any(|current| current != class)
}

fn opens_with_us(classes: &str, name: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let [command, _] = read_registry(&format!(r"{classes}\{name}\shell\open\command"), "");
    command.is_some_and(|c| c.to_lowercase().contains(&exe.to_string_lossy().to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TYPES: &[&str] = &["Text Document", "Someone Else"];

    struct Trial {
        root: String,
        folder: PathBuf,
    }

    impl Trial {
        fn new(name: &str) -> Self {
            let id = format!("PinPaneThumbs-{name}-{}", std::process::id());
            let trial = Self { root: format!(r"Software\{id}"), folder: std::env::temp_dir().join(id) };
            let exe = std::env::current_exe().unwrap_or_default();
            trial.set(r"Text Document\shell\open\command", "", &format!("\"{}\" \"%1\"", exe.display()));
            trial.set(r"Someone Else\shell\open\command", "", "\"C:\\other.exe\" \"%1\"");
            trial
        }

        fn set(&self, key: &str, name: &str, value: &str) {
            assert!(write_user_registry(&format!(r"{}\{key}", self.root), name, value).is_ok());
        }

        fn get(&self, key: &str, name: &str) -> Option<String> {
            let [user, _] = read_registry(&format!(r"{}\{key}", self.root), name);
            user
        }

        fn provider(&self, ext: &str) -> Option<String> {
            self.get(&format!(r".{ext}\{PROVIDER}"), "")
        }

        fn library(&self) -> PathBuf {
            self.get(&format!(r"CLSID\{}\InprocServer32", DRAWN[0].0), "").unwrap_or_default().into()
        }

        fn on(&self, library: &[u8]) -> bool {
            let types: Vec<String> = TYPES.iter().map(ToString::to_string).collect();
            let done = turn_on(&self.root, &self.folder, library, &types);
            assert!(done.is_ok(), "{done:?}");
            done.unwrap_or_default()
        }

        fn off(&self) -> bool {
            turn_off(&self.root, &self.folder, &TYPES.iter().map(ToString::to_string).collect::<Vec<_>>())
        }
    }

    impl Drop for Trial {
        fn drop(&mut self) {
            delete_user_registry_key(&self.root);
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn switching_on_registers_a_copy_and_a_second_time_changes_nothing() {
        let trial = Trial::new("on");
        assert!(trial.on(b"one"));
        assert_eq!(fs::read(trial.library()).unwrap_or_default(), b"one");
        assert_eq!(trial.provider("md").as_deref(), Some(DRAWN[0].0));
        assert_eq!(trial.provider("tsv").as_deref(), Some("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F69}"));
        assert!(!trial.on(b"one"));
    }

    #[test]
    fn an_update_moves_to_the_new_library_and_drops_the_old_copy() {
        let trial = Trial::new("update");
        trial.on(b"one");
        let old = trial.library();
        assert!(trial.on(b"two"));
        assert_eq!(fs::read(trial.library()).unwrap_or_default(), b"two");
        assert!(!old.exists());
    }

    #[test]
    fn another_program_keeps_its_pictures() {
        let trial = Trial::new("other");
        let other = "{00000000-0000-0000-0000-000000000001}";
        trial.set(&format!(r".md\{PROVIDER}"), "", other);
        trial.set(&format!(r"SystemFileAssociations\.csv\{PROVIDER}"), "", other);
        trial.on(b"one");
        assert_eq!(trial.provider("md").as_deref(), Some(other));
        assert_eq!(trial.provider("csv"), None);
        assert_eq!(trial.provider("json").as_deref(), Some("{7C1F3E52-64B8-4D0A-9E37-B1A50C2D4F65}"));
        trial.off();
        assert_eq!(trial.provider("md").as_deref(), Some(other));
    }

    #[test]
    fn the_app_icon_goes_only_from_types_that_open_with_pinpane() {
        let trial = Trial::new("icon");
        trial.on(b"one");
        assert_eq!(trial.get("Text Document", "TypeOverlay").as_deref(), Some(""));
        assert_eq!(trial.get("Someone Else", "TypeOverlay"), None);
    }

    #[test]
    fn switching_off_leaves_nothing_behind() {
        let trial = Trial::new("off");
        trial.on(b"one");
        assert!(trial.off());
        for (class, extensions) in DRAWN {
            assert_eq!(trial.get(&format!(r"CLSID\{class}\InprocServer32"), ""), None);
            assert!(extensions.iter().all(|ext| trial.provider(ext).is_none()));
        }
        assert_eq!(trial.get("Text Document", "TypeOverlay"), None);
        assert!(!trial.folder.exists());
        assert!(!trial.off());
    }

    #[test]
    fn another_copy_of_pinpane_keeps_its_pictures() {
        let trial = Trial::new("copy");
        trial.on(b"one");
        assert!(!turn_off(&trial.root, &trial.folder.with_extension("other"), &["Text Document".into()]));
        assert!(trial.library().exists());
        assert_eq!(trial.provider("md").as_deref(), Some(DRAWN[0].0));
        assert!(trial.get("Text Document", "TypeOverlay").is_some());
    }

    #[test]
    fn photos_and_pdf_files_keep_the_app_icon() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap_or_default();
        let associations = serde_json::from_value::<Vec<FileAssociation>>(config["bundle"]["fileAssociations"].clone());
        let types = drawn_types(&associations.unwrap_or_default());
        assert_eq!(types, ["Spreadsheet", "Markdown Document", "Text Document"]);
    }

    #[test]
    fn the_library_answers_to_these_classes() {
        let source = include_str!("../../crates/thumbs/src/lib.rs");
        assert!(source.contains("0x7c1f_3e52_64b8_4d0a_9e37_b1a5_0c2d_4f60"));
        let names: Vec<_> = source.lines().filter(|l| l.starts_with("    (Kind::")).collect();
        assert_eq!(names.len(), DRAWN.len());
        for ((class, extensions), line) in DRAWN.iter().zip(names) {
            assert!(line.contains(&format!("\"{}\"", extensions[0].to_uppercase())), "{class} {line}");
        }
    }

    #[test]
    fn uninstalling_removes_every_provider() {
        let hooks = include_str!("../nsis/hooks.nsh");
        for (class, extensions) in DRAWN {
            assert!(hooks.contains(&format!("PINPANE_REMOVE_CLASS \"{class}\"")), "{class}");
            for ext in extensions {
                assert!(hooks.contains(&format!("PINPANE_REMOVE_PROVIDER \"{ext}\" \"{class}\"")), "{ext}");
            }
        }
    }
}
