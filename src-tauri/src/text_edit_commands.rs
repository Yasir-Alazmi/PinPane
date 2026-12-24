use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use doc_core::atomic::backup_path_for;
use doc_core::{
    AtomicFileWriter, BackupPolicy, DocError, DocumentFormat, DocumentMeta, EditSessionMeta,
    EditSubFormat, FileFingerprint, LARGE_TEXT_WARNING_BYTES, LineEnding, MAX_EDITABLE_TEXT_BYTES,
    TextEncoding, decode_text_bytes, encode_text_document,
};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::state::{AppState, RebindEntryTarget, TextEditRuntimeMeta};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveTextStatus {
    Saved,
    ExternalConflict,
    ReadOnly,
    FileLocked,
    EncodingLoss,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextEditPayload {
    pub doc_id: String,
    pub content: String,
    pub encoding: TextEncoding,
    pub line_ending: LineEnding,
    pub had_bom: bool,
    pub file_size_bytes: u64,
    pub is_read_only: bool,
    pub is_large_file: bool,
    pub baseline_fingerprint: FileFingerprint,
    pub has_recovery_draft: bool,
    pub recovery_draft_content: Option<String>,
    /// The file on disk changed after this draft was written.
    pub recovery_draft_is_stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveTextResult {
    pub status: SaveTextStatus,
    pub file_size_bytes: Option<u64>,
    pub baseline: Option<FileFingerprint>,
    pub encoding: Option<TextEncoding>,
    pub line_ending: Option<LineEnding>,
    pub backup_created: bool,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAsTextResult {
    pub saved_path: String,
    pub file_size_bytes: u64,
    pub rebound: bool,
    pub meta: Option<DocumentMeta>,
    pub session: Option<EditSessionMeta>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditFileStatus {
    pub matches_disk: bool,
    pub disk_exists: bool,
    pub disk_read_only: bool,
    pub disk_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecoveryDraftFile {
    baseline_blake3: String,
    content: String,
}

struct ReadDiskResult {
    payload: TextEditPayload,
    runtime: TextEditRuntimeMeta,
}

fn read_text_payload_from_disk(
    doc_id: String,
    path: PathBuf,
    draft_path: PathBuf,
    encoding_override: Option<TextEncoding>,
    check_draft: bool,
) -> Result<ReadDiskResult, String> {
    let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
    let file_size_bytes = meta.len();
    if file_size_bytes > MAX_EDITABLE_TEXT_BYTES {
        return Err(format!("FILE_TOO_LARGE:{file_size_bytes}"));
    }

    let is_read_only = meta.permissions().readonly();
    let bytes = fs::read(&path).map_err(|e| e.to_string())?;
    let decoded = decode_text_bytes(&bytes, encoding_override).map_err(|err| match err {
        DocError::UnsupportedFormat { .. } => {
            "BINARY_FILE:file contains binary NUL bytes".to_owned()
        }
        DocError::EncodingLoss { ref encoding } if encoding == "utf8" => {
            "INVALID_UTF8:file is not valid UTF-8".to_owned()
        }
        other => other.to_string(),
    })?;

    let baseline_fingerprint = FileFingerprint::capture(&path).map_err(|e| e.to_string())?;

    let recovery_draft = if check_draft && draft_path.is_file() {
        fs::read_to_string(&draft_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<RecoveryDraftFile>(&raw).ok())
            .filter(|draft| draft.content != decoded.content)
    } else {
        None
    };
    let recovery_draft_is_stale = recovery_draft
        .as_ref()
        .is_some_and(|draft| draft.baseline_blake3 != baseline_fingerprint.blake3_hex);

    let runtime = TextEditRuntimeMeta {
        encoding: decoded.encoding,
        line_ending: decoded.line_ending,
        had_bom: decoded.had_bom,
    };

    let payload = TextEditPayload {
        doc_id,
        content: decoded.content,
        encoding: decoded.encoding,
        line_ending: decoded.line_ending,
        had_bom: decoded.had_bom,
        file_size_bytes,
        is_read_only,
        is_large_file: file_size_bytes > LARGE_TEXT_WARNING_BYTES,
        baseline_fingerprint,
        has_recovery_draft: recovery_draft.is_some(),
        recovery_draft_content: recovery_draft.map(|draft| draft.content),
        recovery_draft_is_stale,
    };

    Ok(ReadDiskResult { payload, runtime })
}

/// Read and strictly decode a Markdown/PlainText/JSON file for Edit Mode, checking isolated recovery drafts.
#[tauri::command]
pub async fn read_text_document_for_edit(
    doc_id: String,
    encoding_override: Option<TextEncoding>,
    state: State<'_, AppState>,
) -> Result<TextEditPayload, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    if let Some(sub) = EditSubFormat::from_path(&entry.original_path)
        && matches!(sub, EditSubFormat::Markdown | EditSubFormat::PlainText)
        && !state.packs.is_text_editor_enabled()
    {
        return Err("PACK_DISABLED:text-editor".to_owned());
    }
    let path = entry.original_path.clone();
    let draft_path = state.draft_path_for(&entry.canonical_path);
    let doc_id_clone = doc_id.clone();

    let result = tauri::async_runtime::spawn_blocking(move || {
        read_text_payload_from_disk(doc_id_clone, path, draft_path, encoding_override, true)
    })
    .await
    .map_err(|e| format!("Failed reading text document for edit: {e}"))??;

    state
        .sync_text_read_baseline(
            &doc_id,
            result.payload.file_size_bytes,
            result.payload.baseline_fingerprint.clone(),
            result.payload.is_read_only,
            result.runtime,
            false,
        )
        .map_err(|e| e.to_string())?;

    Ok(result.payload)
}

/// Persist an isolated working-copy recovery draft atomically under `app_cache_dir/working-drafts/`.
#[tauri::command]
pub async fn write_text_recovery_draft(
    doc_id: String,
    content: String,
    conflicts_with_disk: bool,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let draft_path = state.draft_path_for(&entry.canonical_path);
    let baseline_blake3 = if conflicts_with_disk {
        // Matches no file, so after a crash the draft is offered with the "file has changed" warning.
        Some(String::new())
    } else {
        state
            .edit_sessions
            .read()
            .ok()
            .and_then(|guard| guard.get(&doc_id).map(|s| s.baseline.blake3_hex.clone()))
    };
    let path_for_fallback = entry.original_path.clone();

    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let blake3_hex = match baseline_blake3 {
            Some(hex) => hex,
            None => FileFingerprint::capture(&path_for_fallback)
                .map_err(|e| e.to_string())?
                .blake3_hex,
        };
        let draft = RecoveryDraftFile {
            baseline_blake3: blake3_hex,
            content,
        };
        let json = serde_json::to_vec(&draft).map_err(|e| e.to_string())?;
        AtomicFileWriter::write_atomic(&draft_path, &json, false).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Failed writing recovery draft: {e}"))?
}

/// Remove any working-copy recovery draft for `doc_id`.
#[tauri::command]
pub async fn clear_text_recovery_draft(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let draft_path = state.draft_path_for(&entry.canonical_path);

    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        if draft_path.exists() {
            fs::remove_file(&draft_path).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Failed clearing recovery draft: {e}"))?
}

/// Save edited text atomically back to disk with conflict detection, read-only guard, and `.bak` backup policy.
#[tauri::command]
pub async fn save_text_document(
    doc_id: String,
    content: String,
    force_overwrite: bool,
    line_ending: Option<LineEnding>,
    encoding: Option<TextEncoding>,
    state: State<'_, AppState>,
) -> Result<SaveTextResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let path = entry.original_path.clone();
    let draft_path = state.draft_path_for(&entry.canonical_path);

    let baseline_opt = state
        .edit_sessions
        .read()
        .ok()
        .and_then(|guard| guard.get(&doc_id).map(|s| s.baseline.clone()));

    let runtime = state
        .get_text_runtime_meta(&doc_id)
        .unwrap_or(TextEditRuntimeMeta {
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::Lf,
            had_bom: false,
        });

    let target_encoding = encoding.unwrap_or(runtime.encoding);
    let target_line_ending = line_ending.unwrap_or(runtime.line_ending);

    let settings = state.read_settings().map_err(|e| e.to_string())?;
    let backup_policy =
        BackupPolicy::from_settings(settings.edit_create_backup, &settings.edit_backup_policy);

    enum WriteOutcome {
        Saved {
            fingerprint: FileFingerprint,
            backup_created: bool,
        },
        EarlyReturn(SaveTextResult),
    }

    let outcome = tauri::async_runtime::spawn_blocking(move || -> Result<WriteOutcome, String> {
        if EditSessionMeta::is_disk_read_only(&path) {
            let size = fs::metadata(&path).ok().map(|m| m.len());
            return Ok(WriteOutcome::EarlyReturn(SaveTextResult {
                status: SaveTextStatus::ReadOnly,
                file_size_bytes: size,
                baseline: None,
                encoding: None,
                line_ending: None,
                backup_created: false,
                detail: Some("File is read-only on disk".to_owned()),
            }));
        }

        if !force_overwrite && !path.exists() {
            return Ok(WriteOutcome::EarlyReturn(SaveTextResult {
                status: SaveTextStatus::ExternalConflict,
                file_size_bytes: None,
                baseline: None,
                encoding: None,
                line_ending: None,
                backup_created: false,
                detail: Some("File was removed or moved on disk".to_owned()),
            }));
        }

        let bytes = match encode_text_document(&content, target_encoding, target_line_ending) {
            Ok(encoded) => encoded,
            Err(DocError::EncodingLoss { encoding: enc }) => {
                return Ok(WriteOutcome::EarlyReturn(SaveTextResult {
                    status: SaveTextStatus::EncodingLoss,
                    file_size_bytes: None,
                    baseline: None,
                    encoding: Some(target_encoding),
                    line_ending: Some(target_line_ending),
                    backup_created: false,
                    detail: Some(enc),
                }));
            }
            Err(other) => return Err(other.to_string()),
        };

        let baseline = match baseline_opt {
            Some(fp) => fp,
            None => FileFingerprint::capture(&path).map_err(|e| e.to_string())?,
        };

        let bak_path = backup_path_for(&path);
        let had_bak_before = bak_path.exists();
        let target_existed = path.exists();

        match AtomicFileWriter::write_atomic_guarded(
            &path,
            Some(&baseline),
            &bytes,
            backup_policy,
            force_overwrite,
        ) {
            Ok(new_fp) => {
                let backup_created = match backup_policy {
                    BackupPolicy::Disabled => false,
                    BackupPolicy::OriginalOnce => {
                        target_existed && !had_bak_before && bak_path.exists()
                    }
                    BackupPolicy::EverySave => target_existed && bak_path.exists(),
                };
                if draft_path.exists() {
                    let _ = fs::remove_file(&draft_path);
                }
                Ok(WriteOutcome::Saved {
                    fingerprint: new_fp,
                    backup_created,
                })
            }
            Err(DocError::ExternalConflict { .. }) => {
                let size = fs::metadata(&path).ok().map(|m| m.len());
                Ok(WriteOutcome::EarlyReturn(SaveTextResult {
                    status: SaveTextStatus::ExternalConflict,
                    file_size_bytes: size,
                    baseline: None,
                    encoding: None,
                    line_ending: None,
                    backup_created: false,
                    detail: Some("File was modified externally on disk".to_owned()),
                }))
            }
            Err(DocError::FileLocked { .. }) => {
                let size = fs::metadata(&path).ok().map(|m| m.len());
                Ok(WriteOutcome::EarlyReturn(SaveTextResult {
                    status: SaveTextStatus::FileLocked,
                    file_size_bytes: size,
                    baseline: None,
                    encoding: None,
                    line_ending: None,
                    backup_created: false,
                    detail: Some("File is locked by another process".to_owned()),
                }))
            }
            Err(other) => Err(other.to_string()),
        }
    })
    .await
    .map_err(|e| format!("Failed saving text document: {e}"))??;

    match outcome {
        WriteOutcome::EarlyReturn(res) => Ok(res),
        WriteOutcome::Saved {
            fingerprint,
            backup_created,
        } => {
            let new_runtime = TextEditRuntimeMeta {
                encoding: target_encoding,
                line_ending: target_line_ending,
                had_bom: target_encoding.has_bom(),
            };
            state
                .update_entry_after_save(
                    &doc_id,
                    fingerprint.size_bytes,
                    fingerprint.clone(),
                    Some(new_runtime),
                )
                .map_err(|e| e.to_string())?;

            Ok(SaveTextResult {
                status: SaveTextStatus::Saved,
                file_size_bytes: Some(fingerprint.size_bytes),
                baseline: Some(fingerprint),
                encoding: Some(target_encoding),
                line_ending: Some(target_line_ending),
                backup_created,
                detail: None,
            })
        }
    }
}

/// Write edited text atomically to a user-selected target path, optionally rebinding the active tab.
#[tauri::command]
pub async fn save_text_document_as(
    doc_id: String,
    target_path: String,
    content: String,
    rebind_tab: bool,
    line_ending: Option<LineEnding>,
    encoding: Option<TextEncoding>,
    state: State<'_, AppState>,
) -> Result<SaveAsTextResult, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let old_draft_path = state.draft_path_for(&entry.canonical_path);
    let target_buf = PathBuf::from(&target_path);

    let rebind_types = if rebind_tab {
        let fmt = DocumentFormat::from_path(&target_buf)
            .filter(|f| matches!(f, DocumentFormat::Markdown | DocumentFormat::PlainText))
            .ok_or_else(|| format!("Unsupported target extension for tab rebind: {target_path}"))?;
        let sub = EditSubFormat::from_path(&target_buf)
            .ok_or_else(|| format!("Unsupported edit sub-format: {target_path}"))?;
        if let Some(existing) = state.find_entry_by_path(&target_buf)
            && existing.meta.id != doc_id
        {
            return Err("Target file is already open in another tab".to_owned());
        }
        Some((fmt, sub))
    } else {
        None
    };

    let runtime = state
        .get_text_runtime_meta(&doc_id)
        .unwrap_or(TextEditRuntimeMeta {
            encoding: TextEncoding::Utf8,
            line_ending: LineEnding::Lf,
            had_bom: false,
        });
    let target_encoding = encoding.unwrap_or(runtime.encoding);
    let target_line_ending = line_ending.unwrap_or(runtime.line_ending);
    let write_target = target_buf.clone();

    let new_fp = tauri::async_runtime::spawn_blocking(move || -> Result<FileFingerprint, String> {
        let bytes = encode_text_document(&content, target_encoding, target_line_ending)
            .map_err(|e| e.to_string())?;
        let fp = AtomicFileWriter::write_atomic_guarded(
            &write_target,
            None,
            &bytes,
            BackupPolicy::Disabled,
            true,
        )
        .map_err(|e| e.to_string())?;

        if rebind_tab && old_draft_path.exists() {
            let _ = fs::remove_file(&old_draft_path);
        }
        Ok(fp)
    })
    .await
    .map_err(|e| format!("Failed writing Save As file: {e}"))??;

    if let Some((new_format, new_sub)) = rebind_types {
        let mut new_caps = new_sub.capabilities();
        if EditSessionMeta::is_disk_read_only(&target_buf) {
            new_caps.can_save_in_place = false;
            new_caps.warnings.push("file_read_only_on_disk".to_owned());
        }
        let new_runtime = TextEditRuntimeMeta {
            encoding: target_encoding,
            line_ending: target_line_ending,
            had_bom: target_encoding.has_bom(),
        };
        let (meta, session) = state
            .rebind_entry_path(
                &doc_id,
                RebindEntryTarget {
                    new_path: &target_buf,
                    new_format,
                    new_file_size_bytes: new_fp.size_bytes,
                    new_caps,
                    new_baseline: new_fp.clone(),
                    runtime: new_runtime,
                },
            )
            .map_err(|e| e.to_string())?;

        Ok(SaveAsTextResult {
            saved_path: meta.path.clone(),
            file_size_bytes: new_fp.size_bytes,
            rebound: true,
            meta: Some(meta),
            session: Some(session),
        })
    } else {
        Ok(SaveAsTextResult {
            saved_path: target_buf.to_string_lossy().into_owned(),
            file_size_bytes: new_fp.size_bytes,
            rebound: false,
            meta: None,
            session: None,
        })
    }
}

/// Reload a text document from disk after an external conflict, resetting dirty state and recovery draft.
#[tauri::command]
pub async fn reload_text_document(
    doc_id: String,
    encoding_override: Option<TextEncoding>,
    state: State<'_, AppState>,
) -> Result<TextEditPayload, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let path = entry.original_path.clone();
    let draft_path = state.draft_path_for(&entry.canonical_path);
    let doc_id_clone = doc_id.clone();

    let result = tauri::async_runtime::spawn_blocking(move || -> Result<ReadDiskResult, String> {
        let result = read_text_payload_from_disk(
            doc_id_clone,
            path,
            draft_path.clone(),
            encoding_override,
            false,
        )?;
        // Only after the read worked: until then the draft may be the only copy of the text.
        if draft_path.exists() {
            let _ = fs::remove_file(&draft_path);
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("Failed reloading text document: {e}"))??;

    state
        .sync_text_read_baseline(
            &doc_id,
            result.payload.file_size_bytes,
            result.payload.baseline_fingerprint.clone(),
            result.payload.is_read_only,
            result.runtime,
            true,
        )
        .map_err(|e| e.to_string())?;

    Ok(result.payload)
}

/// Fast stat + fingerprint check to detect external edits or read-only attribute changes on focus.
#[tauri::command]
pub async fn check_edit_file_status(
    doc_id: String,
    state: State<'_, AppState>,
) -> Result<EditFileStatus, String> {
    let entry = state.get_entry(&doc_id).map_err(|e| e.to_string())?;
    let path = entry.original_path.clone();
    let baseline = state
        .edit_sessions
        .read()
        .ok()
        .and_then(|guard| guard.get(&doc_id).map(|s| s.baseline.clone()));

    tauri::async_runtime::spawn_blocking(move || -> Result<EditFileStatus, String> {
        match fs::metadata(&path) {
            Ok(meta) => {
                let disk_read_only = meta.permissions().readonly();
                let disk_size_bytes = meta.len();
                let matches_disk = match baseline {
                    Some(fp) => fp.matches_disk(&path).unwrap_or(false),
                    None => true,
                };
                Ok(EditFileStatus {
                    matches_disk,
                    disk_exists: true,
                    disk_read_only,
                    disk_size_bytes,
                })
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(EditFileStatus {
                matches_disk: false,
                disk_exists: false,
                disk_read_only: false,
                disk_size_bytes: 0,
            }),
            Err(err) => Err(err.to_string()),
        }
    })
    .await
    .map_err(|e| format!("Failed checking file status: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn read_with_draft(
        name: &str,
        file_text: &str,
        draft_text: &str,
        draft_matches_file: bool,
    ) -> Result<TextEditPayload, Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "pinpane-draft-{name}-{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir)?;
        let path = dir.join("note.txt");
        let draft_path = dir.join("note.draft.json");
        fs::write(&path, file_text)?;
        let baseline_blake3 = if draft_matches_file {
            FileFingerprint::capture(&path)?.blake3_hex
        } else {
            "fingerprint-of-an-older-version".to_owned()
        };
        let draft = RecoveryDraftFile {
            baseline_blake3,
            content: draft_text.to_owned(),
        };
        fs::write(&draft_path, serde_json::to_vec(&draft)?)?;
        let result = read_text_payload_from_disk("doc".to_owned(), path, draft_path, None, true);
        fs::remove_dir_all(&dir)?;
        Ok(result?.payload)
    }

    #[test]
    fn matching_draft_is_offered() -> TestResult {
        let payload = read_with_draft("matching", "on disk", "typed", true)?;
        assert!(payload.has_recovery_draft);
        assert_eq!(payload.recovery_draft_content.as_deref(), Some("typed"));
        assert!(!payload.recovery_draft_is_stale);
        Ok(())
    }

    #[test]
    fn draft_older_than_the_file_is_offered_as_stale() -> TestResult {
        let payload = read_with_draft("stale", "changed on disk", "typed", false)?;
        assert!(payload.has_recovery_draft);
        assert_eq!(payload.recovery_draft_content.as_deref(), Some("typed"));
        assert!(payload.recovery_draft_is_stale);
        Ok(())
    }

    #[test]
    fn draft_equal_to_the_file_is_not_offered() -> TestResult {
        let payload = read_with_draft("equal", "same", "same", false)?;
        assert!(!payload.has_recovery_draft);
        assert!(payload.recovery_draft_content.is_none());
        assert!(!payload.recovery_draft_is_stale);
        Ok(())
    }
}
