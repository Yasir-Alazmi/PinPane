//! Changes to a PDF that were not saved when PinPane stopped. Each edited PDF has its own folder
//! under `pdf-edit`; a file named after the document in it makes that folder a draft, together with
//! the copy the changes start from. A folder without one, or where something was redacted, is
//! rubbish.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use doc_core::{AtomicFileWriter, FileFingerprint, canonical_path_draft_key};
use pack_sdk::PdfEditOp;
use serde::{Deserialize, Serialize};

pub const BASE_NAME: &str = "base.pdf";
/// Something was redacted in this folder, so it is never a draft again.
const NEVER: &str = "redacted";
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const EXTENSION: &str = "draft";

#[derive(Serialize, Deserialize)]
struct Draft {
    /// The user's file when it was last opened or saved here.
    file: FileFingerprint,
    ops: Vec<PdfEditOp>,
}

fn draft_name(document: &Path) -> String {
    format!("{}.{EXTENSION}", canonical_path_draft_key(document))
}

fn folders(root: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

/// The drafts in one document's folder; none once something was redacted there, even if a crash came
/// before they were deleted.
fn draft_files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let never = dir.join(NEVER).exists();
    folders(dir).filter(move |file| !never && file.extension().is_some_and(|e| e == EXTENSION))
}

/// Delete what a crash left behind, except drafts of the last days. Does not read them.
pub fn clean(root: &Path, now: SystemTime) {
    for folder in folders(root) {
        let keep = draft_files(&folder).any(|file| {
            file.metadata()
                .and_then(|meta| meta.modified())
                // A date in the future is not an old one.
                .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age < KEPT_FOR) || at > now)
        });
        if !keep {
            let _ = fs::remove_dir_all(&folder).or_else(|_| fs::remove_file(&folder));
        }
    }
}

/// Whether the folder of a document that is being closed stays. `unanswered`: it has changes the
/// user neither saved nor gave up.
pub fn outlives_close(dir: &Path, unanswered: bool) -> bool {
    unanswered && draft_files(dir).next().is_some()
}

pub fn redacts(ops: &[PdfEditOp]) -> bool {
    ops.iter().any(|op| matches!(op, PdfEditOp::Redact { .. }))
}

/// Before anything is redacted: nothing that still has the text may come back later, also not from
/// an older draft that could not be deleted when it was restored.
pub fn forbid(root: &Path, live: &Path, document: &Path) -> Result<(), String> {
    fs::write(live.join(NEVER), "").map_err(|e| e.to_string())?;
    drop_draft(live, document).map_err(|e| e.to_string())?;
    discard(root, live, document)
}

pub fn drop_draft(dir: &Path, document: &Path) -> std::io::Result<()> {
    match fs::remove_file(dir.join(draft_name(document))) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Keep `ops`, which start from the copy in `dir`, for after a crash.
pub fn write(
    dir: &Path,
    document: &Path,
    file: FileFingerprint,
    ops: Vec<PdfEditOp>,
) -> Result<(), String> {
    if dir.join(NEVER).exists() || redacts(&ops) {
        return Ok(());
    }
    let json = serde_json::to_vec(&Draft { file, ops }).map_err(|e| e.to_string())?;
    AtomicFileWriter::write_atomic(&dir.join(draft_name(document)), &json, false)
        .map_err(|e| e.to_string())
}

/// Folders with a draft of `document`, the newest first. `live` is the one being edited now.
fn drafts_of(root: &Path, live: &Path, document: &Path) -> Vec<PathBuf> {
    let name = draft_name(document);
    let mut found: Vec<(SystemTime, PathBuf)> = folders(root)
        .filter(|dir| dir != live)
        .filter_map(|dir| Some((dir.join(&name).metadata().ok()?.modified().ok()?, dir)))
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().map(|(_, dir)| dir).collect()
}

/// The newest draft that is whole. A damaged one counts as none.
fn read(root: &Path, live: &Path, document: &Path) -> Option<(PathBuf, Draft)> {
    drafts_of(root, live, document).into_iter().find_map(|dir| {
        draft_files(&dir).next()?;
        let draft: Draft =
            serde_json::from_slice(&fs::read(dir.join(draft_name(document))).ok()?).ok()?;
        let whole = dir.join(BASE_NAME).is_file()
            && !draft.ops.is_empty()
            && !redacts(&draft.ops)
            && draft.ops.iter().all(|op| match op {
                PdfEditOp::InsertFile { source, .. } => {
                    source.file_name().is_some_and(|name| dir.join(name).is_file())
                }
                _ => true,
            });
        whole.then_some((dir, draft))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FoundDraft {
    Fits,
    /// The file changed since, so the draft no longer belongs to it.
    FileChanged,
}

pub fn find(root: &Path, live: &Path, document: &Path) -> Option<FoundDraft> {
    let (_, draft) = read(root, live, document)?;
    Some(if draft.file.matches_disk(document).unwrap_or(false) {
        FoundDraft::Fits
    } else {
        FoundDraft::FileChanged
    })
}

/// Copy what the draft needs into `live` and give its changes. The draft stays until [`discard`],
/// so nothing is lost when the add-on cannot apply it.
pub fn restore(root: &Path, live: &Path, document: &Path) -> Result<Vec<PdfEditOp>, String> {
    let (dir, mut draft) = read(root, live, document).ok_or("This draft is not there any more")?;
    if !draft.file.matches_disk(document).map_err(|e| e.to_string())? {
        return Err("The file changed since this draft".to_owned());
    }
    fs::create_dir_all(live).map_err(|e| e.to_string())?;
    let bring = |name: &std::ffi::OsStr| {
        fs::copy(dir.join(name), live.join(name)).map_err(|e| e.to_string())
    };
    for op in &mut draft.ops {
        if let PdfEditOp::InsertFile { source, .. } = op {
            let name = source.file_name().ok_or("An added file has no name")?.to_owned();
            bring(&name)?;
            *source = live.join(&name);
        }
    }
    bring(BASE_NAME.as_ref())?;
    Ok(draft.ops)
}

/// Delete every draft of `document` other than the one being edited.
pub fn discard(root: &Path, live: &Path, document: &Path) -> Result<(), String> {
    for dir in drafts_of(root, live, document) {
        // First what makes it a draft: the rest goes at the next start if it is still in use.
        drop_draft(&dir, document).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    struct Place {
        top: PathBuf,
        root: PathBuf,
        live: PathBuf,
        next: PathBuf,
        file: PathBuf,
    }

    impl Place {
        /// A file being edited in `live`; `next` is its folder after the crash.
        fn new(name: &str) -> std::io::Result<Self> {
            let top = std::env::temp_dir().join(format!("pinpane-draft-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&top);
            let root = top.join("pdf-edit");
            let place = Self {
                live: root.join("1-doc-1"),
                next: root.join("2-doc-1"),
                file: top.join("paper.pdf"),
                root,
                top,
            };
            fs::create_dir_all(&place.live)?;
            fs::write(&place.file, "first")?;
            fs::copy(&place.file, place.live.join(BASE_NAME))?;
            Ok(place)
        }

        fn write(&self, ops: Vec<PdfEditOp>) -> Result<(), String> {
            let now = FileFingerprint::capture(&self.file).map_err(|e| e.to_string())?;
            write(&self.live, &self.file, now, ops)
        }

        fn found(&self) -> Option<FoundDraft> {
            clean(&self.root, SystemTime::now());
            find(&self.root, &self.next, &self.file)
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.top);
        }
    }

    fn turn(page: usize) -> PdfEditOp {
        PdfEditOp::RotatePages { pages: vec![page], degrees: 90 }
    }

    fn redact() -> PdfEditOp {
        PdfEditOp::Redact { page: 0, rects: vec![[0.1, 0.1, 0.2, 0.1]] }
    }

    #[test]
    fn changes_come_back_after_a_crash_with_the_files_they_need() -> TestResult {
        let place = Place::new("back")?;
        let insert = |dir: &Path| PdfEditOp::InsertFile {
            source: dir.join("insert-3.pdf"),
            title: "b".to_owned(),
            at: 1,
        };
        fs::write(place.live.join("insert-3.pdf"), "added")?;
        place.write(vec![turn(0), insert(&place.live)])?;

        assert_eq!(place.found(), Some(FoundDraft::Fits));
        let ops = restore(&place.root, &place.next, &place.file)?;
        assert_eq!(ops, vec![turn(0), insert(&place.next)]);
        assert_eq!(fs::read(place.next.join(BASE_NAME))?, b"first");
        assert_eq!(fs::read(place.next.join("insert-3.pdf"))?, b"added");

        // The add-on may still fail here, so the draft is only gone when it is discarded.
        assert_eq!(place.found(), Some(FoundDraft::Fits));
        fs::create_dir_all(&place.next)?;
        discard(&place.root, &place.next, &place.file)?;
        assert!(!place.live.exists() && place.next.exists());
        assert_eq!(place.found(), None);
        Ok(())
    }

    #[test]
    fn a_save_then_a_change_then_a_crash_does_not_apply_the_saved_change_twice() -> TestResult {
        let place = Place::new("saved")?;
        place.write(vec![turn(0)])?;
        fs::write(&place.file, "first, turned")?;
        drop_draft(&place.live, &place.file)?;
        assert_eq!(place.found(), None, "a saved file has nothing to bring back");

        fs::create_dir_all(&place.live)?;
        fs::write(place.live.join(BASE_NAME), "first")?;
        place.write(vec![turn(0), turn(1)])?;
        assert_eq!(place.found(), Some(FoundDraft::Fits));
        assert_eq!(restore(&place.root, &place.next, &place.file)?, vec![turn(0), turn(1)]);
        assert_eq!(fs::read(place.next.join(BASE_NAME))?, b"first", "the list starts from the first file");
        Ok(())
    }

    #[test]
    fn nothing_comes_back_once_something_was_redacted() -> TestResult {
        let place = Place::new("redact")?;
        place.write(vec![turn(0)])?;
        forbid(&place.root, &place.live, &place.file)?;
        assert!(draft_files(&place.live).next().is_none());
        place.write(vec![turn(0), redact()])?;
        // Also after the redaction was undone.
        place.write(vec![turn(0)])?;
        assert!(!place.live.join(draft_name(&place.file)).exists());
        assert_eq!(place.found(), None);
        assert!(!place.live.exists(), "the copy with the text goes at the next start");
        Ok(())
    }

    #[test]
    fn a_redaction_also_ends_an_older_draft_of_the_file() -> TestResult {
        let place = Place::new("older")?;
        place.write(vec![turn(0)])?;
        // Restored into `next`, but the old draft could not be deleted then.
        restore(&place.root, &place.next, &place.file)?;
        forbid(&place.root, &place.next, &place.file)?;
        assert_eq!(find(&place.root, &place.root.join("3-doc-1"), &place.file), None);
        clean(&place.root, SystemTime::now());
        assert!(!place.live.exists() && !place.next.exists());
        Ok(())
    }

    #[test]
    fn a_crash_between_the_mark_and_the_deletion_brings_nothing_back() -> TestResult {
        let place = Place::new("between")?;
        place.write(vec![turn(0)])?;
        fs::write(place.live.join(NEVER), "")?;
        assert_eq!(find(&place.root, &place.next, &place.file), None);
        assert!(!outlives_close(&place.live, true));
        clean(&place.root, SystemTime::now());
        assert!(!place.live.exists());
        Ok(())
    }

    #[test]
    fn only_changes_nobody_was_asked_about_outlive_the_close() -> TestResult {
        let place = Place::new("close")?;
        place.write(vec![turn(0)])?;
        assert!(!outlives_close(&place.live, false), "given up");
        assert!(outlives_close(&place.live, true), "Windows shut down");
        drop_draft(&place.live, &place.file)?;
        assert!(!outlives_close(&place.live, true), "saved");
        place.write(vec![turn(0)])?;
        forbid(&place.root, &place.live, &place.file)?;
        assert!(!outlives_close(&place.live, true), "redacted");
        Ok(())
    }

    #[test]
    fn a_draft_of_a_file_that_changed_is_kept_but_not_applied() -> TestResult {
        let place = Place::new("changed")?;
        place.write(vec![turn(0)])?;
        fs::write(&place.file, "another program")?;
        assert_eq!(place.found(), Some(FoundDraft::FileChanged));
        assert!(restore(&place.root, &place.next, &place.file).is_err());
        assert!(!place.next.exists());
        assert_eq!(place.found(), Some(FoundDraft::FileChanged));
        Ok(())
    }

    #[test]
    fn a_damaged_draft_counts_as_none() -> TestResult {
        let place = Place::new("damaged")?;
        place.write(vec![turn(0)])?;
        let json = place.live.join(draft_name(&place.file));
        let whole = fs::read(&json)?;
        fs::write(&json, &whole[..whole.len() / 2])?;
        assert_eq!(place.found(), None);
        fs::write(&json, &whole)?;
        assert_eq!(place.found(), Some(FoundDraft::Fits));
        fs::remove_file(place.live.join(BASE_NAME))?;
        assert_eq!(place.found(), None);
        Ok(())
    }

    #[test]
    fn a_start_keeps_only_drafts_of_the_last_week() -> TestResult {
        let place = Place::new("clean")?;
        place.write(vec![turn(0)])?;
        let day = Duration::from_secs(24 * 60 * 60);
        clean(&place.root, SystemTime::now() + 6 * day);
        assert!(place.live.exists());
        fs::create_dir_all(place.root.join("1-doc-2"))?;
        clean(&place.root, SystemTime::now());
        assert!(place.live.exists() && !place.root.join("1-doc-2").exists());
        clean(&place.root, SystemTime::now() + 8 * day);
        assert!(!place.live.exists());
        Ok(())
    }
}
