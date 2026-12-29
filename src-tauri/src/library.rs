//! What the start page shows: the user's folders, the files in them and how each file looks.

use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use bytes::Bytes;
use doc_core::{ByteLruCache, DocumentFormat};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::preview::{self, Preview};
use crate::state::AppState;

/// About two hundred pictures. They are quick to make again, so none are kept on the disk.
const MAX_PEEK_BYTES: usize = 16 << 20;
const PEEK_WIDTH_PX: u32 = 320;

static PEEKS: Mutex<Option<ByteLruCache<String, Bytes>>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFile {
    name: String,
    path: String,
    format: DocumentFormat,
    size: u64,
    modified_ms: u64,
    /// Lives only in the cloud; opening it starts a download.
    online_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryFolder {
    name: String,
    path: String,
    /// `documents`, `downloads` or `desktop`, which the page names in its own language.
    place: Option<&'static str>,
    missing: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderListing {
    path: String,
    parent: Option<String>,
    folders: Vec<LibraryFolder>,
    files: Vec<LibraryFile>,
    /// Files that PinPane cannot open.
    other: usize,
}

#[derive(Debug, Serialize)]
pub struct Peek {
    /// The page loads the picture from `pinpane://…/peek/<id>`.
    id: String,
    look: Preview,
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn modified_ms(meta: &Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |age| u64::try_from(age.as_millis()).unwrap_or(u64::MAX))
}

fn library_file(path: &Path, meta: &Metadata) -> Option<LibraryFile> {
    Some(LibraryFile {
        name: name_of(path),
        path: path.display().to_string(),
        format: DocumentFormat::from_path(path)?,
        size: meta.len(),
        modified_ms: modified_ms(meta),
        online_only: preview::is_online_only(meta),
    })
}

fn is_hidden(path: &Path, meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        if meta.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            return true;
        }
    }
    #[cfg(not(windows))]
    let _ = meta;
    let name = name_of(path);
    // `~$` marks the lock files that Office leaves beside an open document.
    name.starts_with('.') || name.starts_with("~$")
}

fn read_folder(folder: &Path) -> std::io::Result<FolderListing> {
    let mut listing = FolderListing {
        path: folder.display().to_string(),
        parent: folder.parent().map(|p| p.display().to_string()),
        folders: Vec::new(),
        files: Vec::new(),
        other: 0,
    };
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        // Windows hands this over with the name, so a large folder needs no second read.
        let Ok(meta) = entry.metadata() else { continue };
        if is_hidden(&path, &meta) {
            continue;
        }
        if meta.is_dir() {
            listing.folders.push(LibraryFolder {
                name: name_of(&path),
                path: path.display().to_string(),
                place: None,
                missing: false,
            });
        } else if let Some(file) = library_file(&path, &meta) {
            listing.files.push(file);
        } else {
            listing.other += 1;
        }
    }
    Ok(listing)
}

fn usual_places(app: &AppHandle) -> Vec<(&'static str, PathBuf)> {
    let paths = app.path();
    [
        ("documents", paths.document_dir()),
        ("downloads", paths.download_dir()),
        ("desktop", paths.desktop_dir()),
    ]
    .into_iter()
    .filter_map(|(place, path)| Some((place, path.ok()?)))
    .collect()
}

#[tauri::command(async)]
pub fn library_folders(app: AppHandle, state: State<'_, AppState>) -> Vec<LibraryFolder> {
    let usual = usual_places(&app);
    let chosen = state.read_settings().ok().and_then(|s| s.library_folders).map_or_else(
        || usual.iter().map(|(_, path)| path.clone()).collect::<Vec<_>>(),
        |list| list.into_iter().map(PathBuf::from).collect(),
    );
    chosen
        .into_iter()
        .map(|path| LibraryFolder {
            name: name_of(&path),
            place: usual.iter().find(|(_, known)| *known == path).map(|(place, _)| *place),
            missing: !path.is_dir(),
            path: path.display().to_string(),
        })
        .collect()
}

#[tauri::command(async)]
pub fn list_folder(path: String) -> Result<FolderListing, String> {
    read_folder(Path::new(&path)).map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => "FOLDER_MISSING".to_owned(),
        std::io::ErrorKind::PermissionDenied => "FOLDER_DENIED".to_owned(),
        _ => err.to_string(),
    })
}

/// The files at these paths as they are now; one that is gone gives `None`.
#[tauri::command(async)]
pub fn describe_files(paths: Vec<String>) -> Vec<Option<LibraryFile>> {
    let describe = |path: &String| {
        let path = Path::new(path);
        library_file(path, &fs::metadata(path).ok()?)
    };
    paths.iter().map(describe).collect()
}

#[tauri::command(async)]
pub fn peek_file(path: String, app: AppHandle) -> Peek {
    let path = Path::new(&path);
    let stamp = fs::metadata(path).map_or((0, 0), |m| (m.len(), modified_ms(&m)));
    let id = blake3::hash(format!("{}|{stamp:?}", path.display()).as_bytes()).to_hex()[..32].to_owned();
    if peek_png(&id).is_some() {
        return Peek { id, look: Preview::Image };
    }
    let (look, png) = preview::build(&app, path, PEEK_WIDTH_PX, false);
    if look == Preview::Image {
        let mut peeks = PEEKS.lock().unwrap_or_else(PoisonError::into_inner);
        let peeks = peeks.get_or_insert_with(|| ByteLruCache::new(MAX_PEEK_BYTES));
        // A picture larger than the whole store is simply made again.
        let _ = peeks.insert(id.clone(), Bytes::from(png));
    }
    Peek { id, look }
}

pub fn peek_png(id: &str) -> Option<Bytes> {
    PEEKS.lock().unwrap_or_else(PoisonError::into_inner).as_mut()?.get(&id.to_owned())
}

/// The main window is gone, so nobody looks at the pictures.
pub fn forget_peeks() {
    *PEEKS.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_shows_what_pinpane_opens_and_counts_the_rest() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("pinpane-library-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub"))?;
        for name in ["a.pdf", "ملاحظات.txt", "b.exe", ".hidden.txt", "~$open.docx"] {
            fs::write(dir.join(name), b"x")?;
        }
        let listing = read_folder(&dir);
        let gone = list_folder(dir.join("nothing").display().to_string());
        fs::remove_dir_all(&dir)?;
        let listing = listing?;
        let mut names: Vec<_> = listing.files.iter().map(|f| f.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["a.pdf", "ملاحظات.txt"]);
        assert!(listing.files.iter().all(|f| f.size == 1 && f.modified_ms > 0 && !f.online_only));
        assert_eq!(listing.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["sub"]);
        assert_eq!(listing.other, 1);
        assert_eq!(gone.err().as_deref(), Some("FOLDER_MISSING"));
        Ok(())
    }
}
