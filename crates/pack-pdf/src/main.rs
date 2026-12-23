#![forbid(unsafe_code)]

mod vector_text;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufWriter, Cursor, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use doc_core::atomic::backup_path_for;
use doc_core::{AtomicFileWriter, BackupPolicy, DocError, EditSessionMeta};
use image::ImageEncoder;
use image::codecs::jpeg::JpegEncoder;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::encryption::DecryptionError;
use lopdf::{
    Dictionary, Document, EncryptionState, EncryptionVersion, Object, ObjectId, Permissions,
    Stream, StringFormat,
};
use pack_sdk::{
    PDF_STUDIO_PACK_ID, PROTOCOL_VERSION, PackHandshake, PackMethod, PackRequest, PackResponse,
    PdfAnnotation, PdfAnnotationKind, PdfApplyResult, PdfApplyStatus, PdfCompressPreset,
    PdfCompressResult, PdfEditPlan, PdfFormFieldUpdate, PdfHeaderFooterSpec, PdfPageOp,
    PdfSearchableOcrLine, PdfTextReplacement, PdfWatermarkSpec,
};

fn build_handshake() -> PackHandshake {
    PackHandshake {
        pack_id: PDF_STUDIO_PACK_ID.to_owned(),
        pack_version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: PROTOCOL_VERSION,
        capabilities: vec![
            "annotate".to_owned(),
            "editText".to_owned(),
            "ocrLayer".to_owned(),
            "shapes".to_owned(),
            "imageStamp".to_owned(),
            "redact".to_owned(),
            "pageOps".to_owned(),
            "merge".to_owned(),
            "extract".to_owned(),
            "split".to_owned(),
            "watermark".to_owned(),
            "headerFooter".to_owned(),
            "compress".to_owned(),
            "protect".to_owned(),
            "unlock".to_owned(),
            "save".to_owned(),
        ],
        supported_extensions: vec!["pdf".to_owned()],
    }
}

fn write_json_line<W: Write>(writer: &mut W, value: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value).map_err(io::Error::other)?;
    writer.write_all(b"\n")?;
    writer.flush()
}

fn handle_request(req: PackRequest) -> (PackResponse, bool) {
    match req.method {
        PackMethod::Handshake => match serde_json::to_value(build_handshake()) {
            Ok(val) => (PackResponse::success(req.id, val), false),
            Err(err) => (
                PackResponse::err(req.id, "serialization_error", err.to_string()),
                false,
            ),
        },
        PackMethod::PdfApplyEdits { plan } => match apply_pdf_edits(&plan) {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => (PackResponse::success(req.id, val), false),
                Err(err) => (
                    PackResponse::err(req.id, "serialization_error", err.to_string()),
                    false,
                ),
            },
            Err(err) => (PackResponse::err(req.id, "pdf_edit_error", err), false),
        },
        PackMethod::PdfExtractPages {
            source_path,
            target_path,
            page_indices,
            password,
        } => match extract_pdf_pages(&source_path, &target_path, &page_indices, password.as_deref()) {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => (PackResponse::success(req.id, val), false),
                Err(err) => (
                    PackResponse::err(req.id, "serialization_error", err.to_string()),
                    false,
                ),
            },
            Err(err) => (PackResponse::err(req.id, "pdf_extract_error", err), false),
        },
        PackMethod::PdfCompress {
            source_path,
            target_path,
            preset,
            password,
        } => match compress_pdf(&source_path, &target_path, preset, password.as_deref()) {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => (PackResponse::success(req.id, val), false),
                Err(err) => (
                    PackResponse::err(req.id, "serialization_error", err.to_string()),
                    false,
                ),
            },
            Err(err) => (PackResponse::err(req.id, "pdf_compress_error", err), false),
        },
        PackMethod::PdfProtect {
            source_path,
            target_path,
            current_password,
            user_password,
            owner_password,
            allow_print,
            allow_copy,
            allow_modify,
        } => match protect_pdf(
            &source_path,
            &target_path,
            current_password.as_deref(),
            &user_password,
            owner_password.as_deref(),
            allow_print,
            allow_copy,
            allow_modify,
        ) {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => (PackResponse::success(req.id, val), false),
                Err(err) => (
                    PackResponse::err(req.id, "serialization_error", err.to_string()),
                    false,
                ),
            },
            Err(err) => (PackResponse::err(req.id, "pdf_protect_error", err), false),
        },
        PackMethod::PdfUnlock {
            source_path,
            target_path,
            password,
        } => match unlock_pdf(&source_path, &target_path, &password) {
            Ok(result) => match serde_json::to_value(result) {
                Ok(val) => (PackResponse::success(req.id, val), false),
                Err(err) => (
                    PackResponse::err(req.id, "serialization_error", err.to_string()),
                    false,
                ),
            },
            Err(err) => (PackResponse::err(req.id, "pdf_unlock_error", err), false),
        },
        PackMethod::Shutdown => (
            PackResponse::success(req.id, serde_json::json!({ "shuttingDown": true })),
            true,
        ),
        _ => (
            PackResponse::err(
                req.id,
                "unsupported_method",
                "Method is not supported by pinpane-pack-pdf",
            ),
            false,
        ),
    }
}

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|arg| arg == "--healthcheck") {
        let stdout = io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        if let Err(err) = write_json_line(&mut out, &build_handshake()) {
            eprintln!("pinpane-pack-pdf healthcheck write failed: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = BufWriter::new(stdout.lock());
    let mut line = String::new();

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let (resp, should_exit) = match serde_json::from_str::<PackRequest>(trimmed) {
                    Ok(req) => handle_request(req),
                    Err(err) => (
                        PackResponse::err(
                            0,
                            "invalid_request",
                            format!("Invalid JSON-RPC request: {err}"),
                        ),
                        false,
                    ),
                };
                if let Err(err) = write_json_line(&mut writer, &resp) {
                    eprintln!("pinpane-pack-pdf stdout write failed: {err}");
                    return ExitCode::FAILURE;
                }
                if should_exit {
                    break;
                }
            }
            Err(err) => {
                eprintln!("pinpane-pack-pdf stdin read failed: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    ExitCode::SUCCESS
}

/// Apply page operations and annotations to a PDF and write the result atomically.
fn apply_pdf_edits(plan: &PdfEditPlan) -> Result<PdfApplyResult, String> {
    if EditSessionMeta::is_disk_read_only(&plan.target_path) {
        let size = fs::metadata(&plan.target_path).ok().map(|m| m.len());
        return Ok(PdfApplyResult {
            status: PdfApplyStatus::ReadOnly,
            file_size_bytes: size,
            page_count: None,
            baseline: None,
            backup_created: false,
            detail: Some("Target PDF is read-only on disk".to_owned()),
        });
    }

    if plan.expected_baseline.is_some() && !plan.force_overwrite && !plan.target_path.exists() {
        return Ok(PdfApplyResult {
            status: PdfApplyStatus::ExternalConflict,
            file_size_bytes: None,
            page_count: None,
            baseline: None,
            backup_created: false,
            detail: Some("Target PDF was removed or moved on disk".to_owned()),
        });
    }

    let mut doc = load_pdf_maybe_decrypt(&plan.source_path, plan.source_password.as_deref())?;

    let pages_id = find_root_pages_id(&doc)?;
    let mut page_ids: Vec<ObjectId> = ordered_page_ids(&doc);
    if page_ids.is_empty() {
        return Err("Source PDF contains zero pages".to_owned());
    }

    // Materialize inherited page boxes/resources on existing pages before structural edits.
    for &pid in &page_ids {
        materialize_inherited_page_attrs(&mut doc, pid);
    }

    for op in &plan.page_ops {
        apply_page_op(&mut doc, pages_id, &mut page_ids, op)?;
    }

    // Group text replacements, OCR searchable layers, and permanent redactions per page so each
    // modified page gets one clean `q ... Q` wrapped content overlay.
    let mut replacements_by_page: BTreeMap<usize, Vec<&PdfTextReplacement>> = BTreeMap::new();
    for rep in &plan.text_replacements {
        if rep.page_index >= page_ids.len() {
            return Err(format!(
                "Text replacement '{}' references pageIndex {} out of {} pages",
                rep.id,
                rep.page_index,
                page_ids.len()
            ));
        }
        replacements_by_page
            .entry(rep.page_index)
            .or_default()
            .push(rep);
    }

    let mut ocr_by_page: BTreeMap<usize, Vec<&PdfSearchableOcrLine>> = BTreeMap::new();
    for line in &plan.ocr_text_layers {
        if line.page_index >= page_ids.len() {
            continue;
        }
        ocr_by_page.entry(line.page_index).or_default().push(line);
    }

    let mut redacts_by_page: BTreeMap<usize, Vec<&PdfAnnotation>> = BTreeMap::new();
    // Remove modified/deleted existing annotations (sorted descending per page) before appending new ones.
    for ann in &plan.annotations {
        if ann.kind == PdfAnnotationKind::Redact {
            if ann.page_index >= page_ids.len() {
                return Err(format!(
                    "Redaction '{}' references pageIndex {} out of {} pages",
                    ann.id,
                    ann.page_index,
                    page_ids.len()
                ));
            }
            redacts_by_page
                .entry(ann.page_index)
                .or_default()
                .push(ann);
        }
    }

    let mut overlay_pages: BTreeSet<usize> = BTreeSet::new();
    overlay_pages.extend(replacements_by_page.keys().copied());
    overlay_pages.extend(ocr_by_page.keys().copied());
    overlay_pages.extend(redacts_by_page.keys().copied());

    let mut img_seq: usize = 0;
    let mut font_seq: usize = 0;
    let mut gs_seq: usize = 0;
    for page_idx in overlay_pages {
        let page_id = page_ids[page_idx];
        let reps = replacements_by_page
            .get(&page_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let ocr_lines = ocr_by_page
            .get(&page_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let redacts = redacts_by_page
            .get(&page_idx)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        apply_page_content_burnins(
            &mut doc,
            page_id,
            reps,
            ocr_lines,
            redacts,
            &mut img_seq,
            &mut font_seq,
            &mut gs_seq,
        )?;
    }

    // Remove modified/deleted existing annotations (sorted descending per page) before appending new ones.
    if !plan.remove_annot_indices.is_empty() {
        let mut removals_by_page: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for rem in &plan.remove_annot_indices {
            if rem.page_index < page_ids.len() {
                removals_by_page
                    .entry(rem.page_index)
                    .or_default()
                    .push(rem.annot_index);
            }
        }
        for (page_idx, mut indices) in removals_by_page {
            indices.sort_unstable();
            indices.dedup();
            indices.reverse();
            let page_id = page_ids[page_idx];
            remove_page_annots_by_indices(&mut doc, page_id, &indices);
        }
    }

    for ann in &plan.annotations {
        if ann.kind == PdfAnnotationKind::Redact {
            continue;
        }
        let page_id = *page_ids.get(ann.page_index).ok_or_else(|| {
            format!(
                "Annotation '{}' references pageIndex {} out of {} pages",
                ann.id,
                ann.page_index,
                page_ids.len()
            )
        })?;
        apply_annotation(&mut doc, page_id, ann)?;
    }

    if !plan.form_field_updates.is_empty() || plan.flatten_forms {
        apply_form_field_updates(
            &mut doc,
            &page_ids,
            &plan.form_field_updates,
            plan.flatten_forms,
        )?;
    }

    if let Some(ref wm) = plan.watermark {
        apply_document_watermark(&mut doc, &page_ids, wm, &mut font_seq, &mut gs_seq)?;
    }

    if let Some(ref hf) = plan.header_footer {
        let mut hf_seq: usize = 0;
        apply_header_footer(&mut doc, &page_ids, hf, &mut font_seq, &mut gs_seq, &mut hf_seq)?;
    }

    doc.prune_objects();

    let mut out_bytes = Vec::new();
    doc.save_to(&mut out_bytes)
        .map_err(|err| format!("Failed serializing modified PDF: {err}"))?;

    let backup_policy = BackupPolicy::from_settings(plan.create_backup, &plan.backup_policy);
    let bak_path = backup_path_for(&plan.target_path);
    let had_bak_before = bak_path.exists();
    let target_existed = plan.target_path.exists();

    match AtomicFileWriter::write_atomic_guarded(
        &plan.target_path,
        plan.expected_baseline.as_ref(),
        &out_bytes,
        backup_policy,
        plan.force_overwrite,
    ) {
        Ok(new_fp) => {
            let backup_created = match backup_policy {
                BackupPolicy::Disabled => false,
                BackupPolicy::OriginalOnce => target_existed && !had_bak_before && bak_path.exists(),
                BackupPolicy::EverySave => target_existed && bak_path.exists(),
            };
            Ok(PdfApplyResult {
                status: PdfApplyStatus::Saved,
                file_size_bytes: Some(new_fp.size_bytes),
                page_count: Some(page_ids.len()),
                baseline: Some(new_fp),
                backup_created,
                detail: None,
            })
        }
        Err(DocError::ExternalConflict { .. }) => {
            let size = fs::metadata(&plan.target_path).ok().map(|m| m.len());
            Ok(PdfApplyResult {
                status: PdfApplyStatus::ExternalConflict,
                file_size_bytes: size,
                page_count: None,
                baseline: None,
                backup_created: false,
                detail: Some("Target PDF was modified externally on disk".to_owned()),
            })
        }
        Err(other) => Err(other.to_string()),
    }
}

fn ordered_page_ids(doc: &Document) -> Vec<ObjectId> {
    let pages: BTreeMap<u32, ObjectId> = doc.get_pages();
    pages.into_values().collect()
}

fn find_root_pages_id(doc: &Document) -> Result<ObjectId, String> {
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .map_err(|err| format!("Missing PDF /Root catalog reference: {err}"))?
        .as_reference()
        .map_err(|err| format!("Invalid PDF /Root reference: {err}"))?;
    let catalog = doc
        .get_dictionary(catalog_id)
        .map_err(|err| format!("Failed reading PDF /Root catalog: {err}"))?;
    catalog
        .get(b"Pages")
        .map_err(|err| format!("Missing /Pages entry in PDF catalog: {err}"))?
        .as_reference()
        .map_err(|err| format!("Invalid /Pages reference in PDF catalog: {err}"))
}

fn rebuild_page_tree(
    doc: &mut Document,
    pages_id: ObjectId,
    page_ids: &[ObjectId],
) -> Result<(), String> {
    for &pid in page_ids {
        if let Ok(page_dict) = doc.get_dictionary_mut(pid) {
            page_dict.set("Parent", Object::Reference(pages_id));
        }
    }
    let kids: Vec<Object> = page_ids.iter().copied().map(Object::Reference).collect();
    let count = i64::try_from(page_ids.len()).unwrap_or(0);
    let pages_dict = doc
        .get_dictionary_mut(pages_id)
        .map_err(|err| format!("Failed accessing root /Pages dictionary: {err}"))?;
    pages_dict.set("Kids", Object::Array(kids));
    pages_dict.set("Count", Object::Integer(count));
    Ok(())
}

/// Copy inherited `/MediaBox`, `/CropBox`, `/Resources`, and `/Rotate` down onto leaf pages so
/// reparenting or merging never loses page dimensions or fonts.
fn materialize_inherited_page_attrs(doc: &mut Document, page_id: ObjectId) {
    for key in [b"MediaBox".as_slice(), b"CropBox", b"Resources", b"Rotate"] {
        let has_direct = doc
            .get_dictionary(page_id)
            .ok()
            .is_some_and(|d| d.has(key));
        if has_direct {
            continue;
        }
        if let Some(val) = find_inherited_attr(doc, page_id, key)
            && let Ok(page_dict) = doc.get_dictionary_mut(page_id)
        {
            page_dict.set(key.to_vec(), val);
        }
    }
}

fn find_inherited_attr(doc: &Document, start_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = Some(start_id);
    let mut depth = 0usize;
    while let Some(id) = current {
        if depth > 32 {
            break;
        }
        depth += 1;
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(val) = dict.get(key) {
            return Some(val.clone());
        }
        current = dict.get(b"Parent").ok().and_then(|o| o.as_reference().ok());
    }
    None
}

fn apply_page_op(
    doc: &mut Document,
    pages_id: ObjectId,
    page_ids: &mut Vec<ObjectId>,
    op: &PdfPageOp,
) -> Result<(), String> {
    match op {
        PdfPageOp::Rotate {
            page_index,
            delta_deg,
        } => {
            let page_id = *page_ids.get(*page_index).ok_or_else(|| {
                format!(
                    "Rotate pageIndex {page_index} out of bounds (pages={})",
                    page_ids.len()
                )
            })?;
            let current = doc
                .get_dictionary(page_id)
                .ok()
                .and_then(|d| d.get(b"Rotate").ok())
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0);
            let next = (current + i64::from(*delta_deg)).rem_euclid(360);
            let page_dict = doc
                .get_dictionary_mut(page_id)
                .map_err(|err| format!("Failed updating /Rotate on page {page_index}: {err}"))?;
            page_dict.set("Rotate", Object::Integer(next));
            Ok(())
        }
        PdfPageOp::Delete { page_index } => {
            if page_ids.len() <= 1 {
                return Err("Cannot delete the last remaining page of a PDF".to_owned());
            }
            if *page_index >= page_ids.len() {
                return Err(format!(
                    "Delete pageIndex {page_index} out of bounds (pages={})",
                    page_ids.len()
                ));
            }
            page_ids.remove(*page_index);
            rebuild_page_tree(doc, pages_id, page_ids)
        }
        PdfPageOp::Reorder { order } => {
            if order.len() != page_ids.len() {
                return Err(format!(
                    "Reorder length {} does not match current page count {}",
                    order.len(),
                    page_ids.len()
                ));
            }
            let mut seen = vec![false; page_ids.len()];
            let mut reordered = Vec::with_capacity(page_ids.len());
            for &idx in order {
                let slot = seen.get_mut(idx).ok_or_else(|| {
                    format!(
                        "Reorder index {idx} out of bounds (pages={})",
                        page_ids.len()
                    )
                })?;
                if *slot {
                    return Err(format!("Duplicate page index {idx} in reorder operation"));
                }
                *slot = true;
                if let Some(&pid) = page_ids.get(idx) {
                    reordered.push(pid);
                }
            }
            *page_ids = reordered;
            rebuild_page_tree(doc, pages_id, page_ids)
        }
        PdfPageOp::MergeFile {
            source_path,
            insert_at,
        } => {
            let mut other = Document::load(source_path).map_err(|err| {
                format!("Failed loading merge PDF '{}': {err}", source_path.display())
            })?;
            let other_pre_pages = ordered_page_ids(&other);
            if other_pre_pages.is_empty() {
                return Err(format!(
                    "Merge PDF '{}' contains zero pages",
                    source_path.display()
                ));
            }
            for &pid in &other_pre_pages {
                materialize_inherited_page_attrs(&mut other, pid);
            }

            let next_id = doc.max_id.saturating_add(1);
            other.renumber_objects_with(next_id);

            let other_catalog_id = other
                .trailer
                .get(b"Root")
                .ok()
                .and_then(|o| o.as_reference().ok());
            let other_pages_id = find_root_pages_id(&other).ok();
            let imported_page_ids = ordered_page_ids(&other);

            for (obj_id, obj) in other.objects {
                if Some(obj_id) == other_catalog_id || Some(obj_id) == other_pages_id {
                    continue;
                }
                doc.objects.insert(obj_id, obj);
            }
            if other.max_id > doc.max_id {
                doc.max_id = other.max_id;
            }

            let pos = insert_at.map_or(page_ids.len(), |idx| idx.min(page_ids.len()));
            page_ids.splice(pos..pos, imported_page_ids);
            rebuild_page_tree(doc, pages_id, page_ids)
        }
        PdfPageOp::Duplicate {
            page_index,
            insert_at,
        } => {
            let src_page_id = *page_ids.get(*page_index).ok_or_else(|| {
                format!(
                    "Duplicate pageIndex {page_index} out of bounds (pages={})",
                    page_ids.len()
                )
            })?;
            let new_page_id = clone_page_object(doc, pages_id, src_page_id)?;
            let pos = insert_at.map_or(page_ids.len(), |idx| idx.min(page_ids.len()));
            page_ids.insert(pos, new_page_id);
            rebuild_page_tree(doc, pages_id, page_ids)
        }
        PdfPageOp::InsertBlank {
            insert_at,
            width_pt,
            height_pt,
        } => {
            let w = width_pt.clamp(72.0, 5000.0);
            let h = height_pt.clamp(72.0, 5000.0);
            let mut page_dict = Dictionary::new();
            page_dict.set("Type", Object::Name(b"Page".to_vec()));
            page_dict.set("Parent", Object::Reference(pages_id));
            page_dict.set("MediaBox", rect_array([0.0, 0.0, w, h]));
            page_dict.set("Resources", Object::Dictionary(Dictionary::new()));
            let new_page_id = doc.add_object(Object::Dictionary(page_dict));
            let pos = (*insert_at).min(page_ids.len());
            page_ids.insert(pos, new_page_id);
            rebuild_page_tree(doc, pages_id, page_ids)
        }
    }
}

/// Deep-clone a page dictionary, its `/Contents` stream(s), and its `/Annots` entries so
/// subsequent edits/redactions/deletions on one copy never mutate the other copy.
fn clone_page_object(
    doc: &mut Document,
    pages_id: ObjectId,
    src_page_id: ObjectId,
) -> Result<ObjectId, String> {
    materialize_inherited_page_attrs(doc, src_page_id);
    let mut cloned_dict = doc
        .get_dictionary(src_page_id)
        .map_err(|err| format!("Failed reading source page dict for duplication: {err}"))?
        .clone();
    let new_page_id = doc.new_object_id();

    // Clone `/Contents` streams so surgical text stripping never mutates shared streams.
    if let Ok(contents_obj) = cloned_dict.get(b"Contents").cloned() {
        match contents_obj {
            Object::Reference(cid) => {
                if let Ok(obj) = doc.get_object(cid).cloned() {
                    match obj {
                        Object::Array(arr) => {
                            let mut new_arr = Vec::with_capacity(arr.len());
                            for item in arr {
                                if let Ok(sid) = item.as_reference()
                                    && let Ok(st_obj) = doc.get_object(sid).cloned()
                                {
                                    let new_sid = doc.add_object(st_obj);
                                    new_arr.push(Object::Reference(new_sid));
                                } else {
                                    new_arr.push(item);
                                }
                            }
                            cloned_dict.set("Contents", Object::Array(new_arr));
                        }
                        other => {
                            let new_cid = doc.add_object(other);
                            cloned_dict.set("Contents", Object::Reference(new_cid));
                        }
                    }
                }
            }
            Object::Array(arr) => {
                let mut new_arr = Vec::with_capacity(arr.len());
                for item in arr {
                    if let Ok(sid) = item.as_reference()
                        && let Ok(st_obj) = doc.get_object(sid).cloned()
                    {
                        let new_sid = doc.add_object(st_obj);
                        new_arr.push(Object::Reference(new_sid));
                    } else {
                        new_arr.push(item);
                    }
                }
                cloned_dict.set("Contents", Object::Array(new_arr));
            }
            _ => {}
        }
    }

    // Clone `/Annots` array and each referenced annotation dictionary independently.
    if let Ok(annots_obj) = cloned_dict.get(b"Annots").cloned() {
        let resolved_arr = match annots_obj {
            Object::Reference(arr_id) => match doc.get_object(arr_id).cloned() {
                Ok(Object::Array(arr)) => Some(arr),
                _ => None,
            },
            Object::Array(arr) => Some(arr),
            _ => None,
        };
        if let Some(arr) = resolved_arr {
            let mut new_annots = Vec::with_capacity(arr.len());
            for item in arr {
                if let Ok(aid) = item.as_reference()
                    && let Ok(mut a_obj) = doc.get_object(aid).cloned()
                {
                    if let Object::Dictionary(ref mut adict) = a_obj
                        && adict.has(b"P")
                    {
                        adict.set("P", Object::Reference(new_page_id));
                    }
                    let new_aid = doc.add_object(a_obj);
                    new_annots.push(Object::Reference(new_aid));
                } else {
                    new_annots.push(item);
                }
            }
            cloned_dict.set("Annots", Object::Array(new_annots));
        }
    }

    cloned_dict.set("Parent", Object::Reference(pages_id));
    doc.objects
        .insert(new_page_id, Object::Dictionary(cloned_dict));
    Ok(new_page_id)
}

/// Load a PDF via `lopdf`, decrypting automatically when encrypted.
fn load_pdf_maybe_decrypt(path: &Path, password: Option<&str>) -> Result<Document, String> {
    let mut doc = match password {
        Some(pw) => Document::load_with_password(path, pw),
        None => Document::load(path),
    }
    .map_err(|err| match err {
        lopdf::Error::InvalidPassword
        | lopdf::Error::Decryption(DecryptionError::IncorrectPassword) => {
            "INCORRECT_PASSWORD".to_owned()
        }
        other => format!("Failed loading source PDF via lopdf: {other}"),
    })?;
    if doc.is_encrypted() {
        // Document::load already tries empty password; if still encrypted, password is required.
        return Err("INCORRECT_PASSWORD".to_owned());
    }
    doc.encryption_state = None;
    Ok(doc)
}

/// Extract a chosen list of 0-based page indices from `source_path` into a new standalone PDF.
fn extract_pdf_pages(
    source_path: &Path,
    target_path: &Path,
    page_indices: &[usize],
    password: Option<&str>,
) -> Result<PdfApplyResult, String> {
    if page_indices.is_empty() {
        return Err("Cannot extract zero pages from a PDF".to_owned());
    }
    if EditSessionMeta::is_disk_read_only(target_path) {
        let size = fs::metadata(target_path).ok().map(|m| m.len());
        return Ok(PdfApplyResult {
            status: PdfApplyStatus::ReadOnly,
            file_size_bytes: size,
            page_count: None,
            baseline: None,
            backup_created: false,
            detail: Some("Target PDF path is read-only on disk".to_owned()),
        });
    }

    let mut doc = load_pdf_maybe_decrypt(source_path, password)?;
    let pages_id = find_root_pages_id(&doc)?;
    let orig_pages = ordered_page_ids(&doc);
    if orig_pages.is_empty() {
        return Err("Source PDF contains zero pages".to_owned());
    }

    for &idx in page_indices {
        if idx >= orig_pages.len() {
            return Err(format!(
                "Extract pageIndex {idx} out of bounds (pages={})",
                orig_pages.len()
            ));
        }
    }

    let mut seen: BTreeSet<usize> = BTreeSet::new();
    let mut kept_ids: Vec<ObjectId> = Vec::with_capacity(page_indices.len());
    for &idx in page_indices {
        let pid = orig_pages[idx];
        materialize_inherited_page_attrs(&mut doc, pid);
        if seen.insert(idx) {
            kept_ids.push(pid);
        } else {
            let dup_id = clone_page_object(&mut doc, pages_id, pid)?;
            kept_ids.push(dup_id);
        }
    }

    // Remove /Outlines from catalog so extracted/split PDFs have no dangling bookmarks.
    if let Ok(catalog_id) = doc
        .trailer
        .get(b"Root")
        .and_then(|o| o.as_reference())
        && let Ok(cat_dict) = doc.get_dictionary_mut(catalog_id)
    {
        cat_dict.remove(b"Outlines");
    }

    rebuild_page_tree(&mut doc, pages_id, &kept_ids)?;
    doc.prune_objects();

    let mut out_bytes = Vec::new();
    doc.save_to(&mut out_bytes)
        .map_err(|err| format!("Failed serializing extracted PDF: {err}"))?;

    let new_fp = AtomicFileWriter::write_atomic_guarded(
        target_path,
        None,
        &out_bytes,
        BackupPolicy::Disabled,
        true,
    )
    .map_err(|err| err.to_string())?;

    Ok(PdfApplyResult {
        status: PdfApplyStatus::Saved,
        file_size_bytes: Some(new_fp.size_bytes),
        page_count: Some(kept_ids.len()),
        baseline: Some(new_fp),
        backup_created: false,
        detail: None,
    })
}

/// Optimize & compress a PDF (`Lossless`, `Balanced`, or `Compact`) and save atomically.
fn compress_pdf(
    source_path: &Path,
    target_path: &Path,
    preset: PdfCompressPreset,
    password: Option<&str>,
) -> Result<PdfCompressResult, String> {
    let before_bytes = fs::metadata(source_path)
        .map_err(|err| format!("Failed reading source PDF metadata: {err}"))?
        .len();
    if EditSessionMeta::is_disk_read_only(target_path) {
        return Ok(PdfCompressResult {
            status: PdfApplyStatus::ReadOnly,
            before_bytes,
            after_bytes: before_bytes,
            saved_bytes: 0,
            recompressed_images: 0,
            baseline: None,
            detail: Some("Target PDF is read-only on disk".to_owned()),
        });
    }

    let mut doc = load_pdf_maybe_decrypt(source_path, password)?;
    doc.prune_objects();

    let mut recompressed_images: usize = 0;
    if !matches!(preset, PdfCompressPreset::Lossless) {
        let (max_dim, quality) = match preset {
            PdfCompressPreset::Lossless => (u32::MAX, 95u8),
            PdfCompressPreset::Balanced => (1600u32, 78u8),
            PdfCompressPreset::Compact => (1100u32, 62u8),
        };
        let obj_ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
        for oid in obj_ids {
            let Some(Object::Stream(stream)) = doc.objects.get_mut(&oid) else {
                continue;
            };
            let is_image = stream
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                == Some(b"Image");
            if !is_image {
                continue;
            }
            // Skip alpha masks, bitonal masks, and tiny icons/logos.
            if stream.dict.has(b"SMask")
                || stream.dict.has(b"Mask")
                || stream
                    .dict
                    .get(b"ImageMask")
                    .ok()
                    .and_then(|o| o.as_bool().ok())
                    == Some(true)
            {
                continue;
            }
            let bpc = stream
                .dict
                .get(b"BitsPerComponent")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(8);
            if bpc != 8 {
                continue;
            }
            let w = stream
                .dict
                .get(b"Width")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let h = stream
                .dict
                .get(b"Height")
                .ok()
                .and_then(|o| o.as_i64().ok())
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            if w < 200 || h < 200 || w > 12_000 || h > 12_000 {
                continue;
            }

            let filter_name = stream
                .dict
                .get(b"Filter")
                .ok()
                .and_then(|o| o.as_name().ok())
                .map(|n| n.to_vec());
            let cs_name = stream
                .dict
                .get(b"ColorSpace")
                .ok()
                .and_then(|o| o.as_name().ok())
                .map(|n| n.to_vec());

            let orig_len = stream.content.len();
            let decoded_img: Option<image::DynamicImage> = match filter_name.as_deref() {
                Some(b"DCTDecode") => {
                    image::load_from_memory_with_format(&stream.content, image::ImageFormat::Jpeg)
                        .ok()
                }
                Some(b"FlateDecode") | None => {
                    let raw = if filter_name.is_some() {
                        stream.decompressed_content().ok()
                    } else {
                        Some(stream.content.clone())
                    };
                    match (raw, cs_name.as_deref()) {
                        (Some(bytes), Some(b"DeviceRGB"))
                            if bytes.len() == (w as usize) * (h as usize) * 3 =>
                        {
                            image::RgbImage::from_raw(w, h, bytes).map(image::DynamicImage::ImageRgb8)
                        }
                        (Some(bytes), Some(b"DeviceGray"))
                            if bytes.len() == (w as usize) * (h as usize) =>
                        {
                            image::GrayImage::from_raw(w, h, bytes)
                                .map(image::DynamicImage::ImageLuma8)
                        }
                        _ => None,
                    }
                }
                _ => None,
            };

            let Some(img) = decoded_img else {
                continue;
            };
            let resized = if w.max(h) > max_dim {
                img.resize(max_dim, max_dim, image::imageops::FilterType::Triangle)
            } else {
                img
            };
            let rgb = resized.to_rgb8();
            let (nw, nh) = (rgb.width(), rgb.height());
            let mut jpeg_buf = Vec::new();
            if JpegEncoder::new_with_quality(Cursor::new(&mut jpeg_buf), quality)
                .write_image(rgb.as_raw(), nw, nh, image::ExtendedColorType::Rgb8)
                .is_err()
            {
                continue;
            }
            // Only replace if strictly at least 10% smaller than original stream bytes.
            if jpeg_buf.len() * 10 < orig_len * 9 {
                stream.content = jpeg_buf;
                stream.dict.set("Width", Object::Integer(i64::from(nw)));
                stream.dict.set("Height", Object::Integer(i64::from(nh)));
                stream.dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
                stream.dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
                stream.dict.set("BitsPerComponent", Object::Integer(8));
                stream.dict.remove(b"DecodeParms");
                stream.dict.set(
                    "Length",
                    Object::Integer(i64::try_from(stream.content.len()).unwrap_or(0)),
                );
                recompressed_images += 1;
            }
        }
    }

    doc.compress();

    let mut out_bytes = Vec::new();
    doc.save_to(&mut out_bytes)
        .map_err(|err| format!("Failed serializing compressed PDF: {err}"))?;

    let new_fp = AtomicFileWriter::write_atomic_guarded(
        target_path,
        None,
        &out_bytes,
        BackupPolicy::Disabled,
        true,
    )
    .map_err(|err| err.to_string())?;

    let after_bytes = new_fp.size_bytes;
    let saved_bytes = before_bytes.saturating_sub(after_bytes);
    Ok(PdfCompressResult {
        status: PdfApplyStatus::Saved,
        before_bytes,
        after_bytes,
        saved_bytes,
        recompressed_images,
        baseline: Some(new_fp),
        detail: None,
    })
}

/// Protect a PDF with PDF 2.0 AES-256 (`V=5, R=6`) encryption and granular permissions.
#[allow(clippy::too_many_arguments)]
fn protect_pdf(
    source_path: &Path,
    target_path: &Path,
    current_password: Option<&str>,
    user_password: &str,
    owner_password: Option<&str>,
    allow_print: bool,
    allow_copy: bool,
    allow_modify: bool,
) -> Result<PdfApplyResult, String> {
    if user_password.is_empty() {
        return Err("User password cannot be empty".to_owned());
    }
    if EditSessionMeta::is_disk_read_only(target_path) {
        let size = fs::metadata(target_path).ok().map(|m| m.len());
        return Ok(PdfApplyResult {
            status: PdfApplyStatus::ReadOnly,
            file_size_bytes: size,
            page_count: None,
            baseline: None,
            backup_created: false,
            detail: Some("Target PDF path is read-only on disk".to_owned()),
        });
    }

    let mut doc = load_pdf_maybe_decrypt(source_path, current_password)?;
    let page_count = ordered_page_ids(&doc).len();

    let mut fek = [0u8; 32];
    getrandom::fill(&mut fek)
        .map_err(|err| format!("Failed generating AES-256 encryption key: {err}"))?;

    let mut perms = Permissions::COPYABLE_FOR_ACCESSIBILITY;
    if allow_print {
        perms |= Permissions::PRINTABLE | Permissions::PRINTABLE_IN_HIGH_QUALITY;
    }
    if allow_copy {
        perms |= Permissions::COPYABLE;
    }
    if allow_modify {
        perms |= Permissions::MODIFIABLE
            | Permissions::ANNOTABLE
            | Permissions::FILLABLE
            | Permissions::ASSEMBLABLE;
    }

    let owner_pw = owner_password
        .filter(|s| !s.is_empty())
        .unwrap_or(user_password);
    let aes256: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), aes256)]),
        file_encryption_key: &fek,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner_pw,
        user_password,
        permissions: perms,
    })
    .map_err(|err| format!("Failed building AES-256 encryption state: {err}"))?;

    doc.version = "2.0".to_owned();
    doc.encrypt(&state)
        .map_err(|err| format!("Failed encrypting PDF with AES-256: {err}"))?;

    let mut out_bytes = Vec::new();
    doc.save_to(&mut out_bytes)
        .map_err(|err| format!("Failed serializing encrypted PDF: {err}"))?;

    let new_fp = AtomicFileWriter::write_atomic_guarded(
        target_path,
        None,
        &out_bytes,
        BackupPolicy::Disabled,
        true,
    )
    .map_err(|err| err.to_string())?;

    Ok(PdfApplyResult {
        status: PdfApplyStatus::Saved,
        file_size_bytes: Some(new_fp.size_bytes),
        page_count: Some(page_count),
        baseline: Some(new_fp),
        backup_created: false,
        detail: None,
    })
}

/// Permanently remove password protection from an encrypted PDF and write an unlocked copy.
fn unlock_pdf(
    source_path: &Path,
    target_path: &Path,
    password: &str,
) -> Result<PdfApplyResult, String> {
    if EditSessionMeta::is_disk_read_only(target_path) {
        let size = fs::metadata(target_path).ok().map(|m| m.len());
        return Ok(PdfApplyResult {
            status: PdfApplyStatus::ReadOnly,
            file_size_bytes: size,
            page_count: None,
            baseline: None,
            backup_created: false,
            detail: Some("Target PDF path is read-only on disk".to_owned()),
        });
    }

    let mut doc = load_pdf_maybe_decrypt(source_path, Some(password))?;
    let page_count = ordered_page_ids(&doc).len();

    let mut out_bytes = Vec::new();
    doc.save_to(&mut out_bytes)
        .map_err(|err| format!("Failed serializing unlocked PDF: {err}"))?;

    let new_fp = AtomicFileWriter::write_atomic_guarded(
        target_path,
        None,
        &out_bytes,
        BackupPolicy::Disabled,
        true,
    )
    .map_err(|err| err.to_string())?;

    Ok(PdfApplyResult {
        status: PdfApplyStatus::Saved,
        file_size_bytes: Some(new_fp.size_bytes),
        page_count: Some(page_count),
        baseline: Some(new_fp),
        backup_created: false,
        detail: None,
    })
}

/// Burn a document-wide 100% vector TrueType text watermark (Arabic & English) onto target pages.
fn apply_document_watermark(
    doc: &mut Document,
    page_ids: &[ObjectId],
    wm: &PdfWatermarkSpec,
    font_seq: &mut usize,
    gs_seq: &mut usize,
) -> Result<(), String> {
    let trimmed = wm.text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let rgb = parse_hex_color(&wm.color);
    let opacity = wm.opacity.clamp(0.05, 0.85) as f32;
    let fs = wm.font_size_pt.clamp(12.0, 144.0);
    let font_family = wm.font_family.as_deref().unwrap_or("Segoe UI");

    for (page_idx, &page_id) in page_ids.iter().enumerate() {
        if !wm.page_indices.is_empty() && !wm.page_indices.contains(&page_idx) {
            continue;
        }
        let page_box = resolve_page_box(doc, page_id);
        let rot_deg = page_rotate_deg(doc, page_id);
        let (disp_w, _disp_h) = display_size_for_pdf_rect(page_box, rot_deg);
        let box_w = (disp_w * 1.15).max(160.0);
        let box_h = (fs * 1.6).max(36.0);

        let spec = vector_text::VectorTextSpec {
            text: trimmed,
            font_family,
            orig_font_name: None,
            font_size_pt: fs,
            bold: true,
            italic: false,
            underline: false,
            strikethrough: false,
            color_rgb: rgb,
            fill_rgb: None,
            border_rgb: None,
            border_width_pt: 0.0,
            opacity,
            align: "center",
            direction: "auto",
            line_height: 1.2,
            target_rect: [0.0, 0.0, box_w, box_h],
            page_box: [0.0, 0.0, box_w, box_h],
            exact_anchor: None,
        };

        let Ok(vec_out) = vector_text::build_vector_text_ops(doc, &spec, font_seq, gs_seq) else {
            continue;
        };
        insert_page_resource(doc, page_id, b"Font", &vec_out.font_res_name, vec_out.font_id)?;
        if let Some((gs_name, gs_obj)) = vec_out.gs_id {
            insert_page_resource(doc, page_id, b"ExtGState", &gs_name, gs_obj)?;
        }

        let cx = (page_box[0] + page_box[2]) * 0.5;
        let cy = (page_box[1] + page_box[3]) * 0.5;
        let local_cx = box_w * 0.5;
        let local_cy = box_h - vec_out.content_height_pt * 0.5;
        let rad = (-wm.angle_deg + (rot_deg as f64)).to_radians();
        let cos = rad.cos();
        let sin = rad.sin();
        let ops = format!(
            "q 1 0 0 1 {cx:.3} {cy:.3} cm {cos:.5} {sin:.5} {:.5} {cos:.5} 0 0 cm 1 0 0 1 {:.3} {:.3} cm\n{}\nQ\n",
            -sin, -local_cx, -local_cy, vec_out.ops
        );
        append_page_content_overlay(doc, page_id, ops.into_bytes())?;
    }
    Ok(())
}

/// Burn vector TrueType header/footer & page number strips onto target pages via rotation-safe Form XObjects.
fn apply_header_footer(
    doc: &mut Document,
    page_ids: &[ObjectId],
    hf: &PdfHeaderFooterSpec,
    font_seq: &mut usize,
    gs_seq: &mut usize,
    hf_seq: &mut usize,
) -> Result<(), String> {
    let any_slot = [
        &hf.header_left,
        &hf.header_center,
        &hf.header_right,
        &hf.footer_left,
        &hf.footer_center,
        &hf.footer_right,
    ]
    .iter()
    .any(|s| !s.trim().is_empty());
    if !any_slot {
        return Ok(());
    }

    let total_str = page_ids.len().to_string();
    let rgb = parse_hex_color(&hf.color);
    let margin = hf.margin_pt.clamp(10.0, 96.0);
    let side_margin = margin.max(24.0);
    let fs = hf.font_size_pt.clamp(6.0, 36.0);
    let strip_h = (fs * 1.6).max(16.0);
    let font_family = hf.font_family.as_deref().unwrap_or("Segoe UI");

    for (page_idx, &page_id) in page_ids.iter().enumerate() {
        if !hf.page_indices.is_empty() && !hf.page_indices.contains(&page_idx) {
            continue;
        }
        let page_num_str = hf.start_page_number.saturating_add(page_idx).to_string();
        let expand = |raw: &str| -> String {
            raw.trim()
                .replace("{page}", &page_num_str)
                .replace("{total}", &total_str)
        };

        let page_box = resolve_page_box(doc, page_id);
        let rot_deg = page_rotate_deg(doc, page_id);
        let (disp_w, disp_h) = display_size_for_pdf_rect(page_box, rot_deg);
        let right_x = (disp_w - side_margin).max(side_margin + 24.0);
        let header_rect = [
            side_margin,
            (disp_h - margin - strip_h).max(0.0),
            right_x,
            disp_h - margin,
        ];
        let footer_rect = [
            side_margin,
            margin,
            right_x,
            (margin + strip_h).min(disp_h),
        ];

        let slots = [
            (expand(&hf.header_left), header_rect, "left"),
            (expand(&hf.header_center), header_rect, "center"),
            (expand(&hf.header_right), header_rect, "right"),
            (expand(&hf.footer_left), footer_rect, "left"),
            (expand(&hf.footer_center), footer_rect, "center"),
            (expand(&hf.footer_right), footer_rect, "right"),
        ];

        let mut form_fonts = Dictionary::new();
        let mut form_gs = Dictionary::new();
        let mut combined_ops = String::new();

        for (text, target_rect, align) in slots {
            if text.is_empty() {
                continue;
            }
            let spec = vector_text::VectorTextSpec {
                text: &text,
                font_family,
                orig_font_name: None,
                font_size_pt: fs,
                bold: false,
                italic: false,
                underline: false,
                strikethrough: false,
                color_rgb: rgb,
                fill_rgb: None,
                border_rgb: None,
                border_width_pt: 0.0,
                opacity: 1.0,
                align,
                direction: "auto",
                line_height: 1.2,
                target_rect,
                page_box: [0.0, 0.0, disp_w, disp_h],
                exact_anchor: None,
            };
            if let Ok(vec_out) = vector_text::build_vector_text_ops(doc, &spec, font_seq, gs_seq) {
                form_fonts.set(
                    vec_out.font_res_name.as_bytes().to_vec(),
                    Object::Reference(vec_out.font_id),
                );
                if let Some((gs_name, gs_obj)) = vec_out.gs_id {
                    form_gs.set(gs_name.as_bytes().to_vec(), Object::Reference(gs_obj));
                }
                combined_ops.push_str(&vec_out.ops);
            }
        }

        if combined_ops.is_empty() {
            continue;
        }

        let mut form_res = Dictionary::new();
        form_res.set("Font", Object::Dictionary(form_fonts));
        if !form_gs.is_empty() {
            form_res.set("ExtGState", Object::Dictionary(form_gs));
        }

        let form_id = add_rotated_form_xobject(
            doc,
            disp_w,
            disp_h,
            rot_deg,
            form_res,
            combined_ops.into_bytes(),
        );
        let xobj_name = format!("PinHF{}", *hf_seq);
        *hf_seq += 1;
        insert_page_resource(doc, page_id, b"XObject", &xobj_name, form_id)?;

        let draw_op = format!(
            "q 1 0 0 1 {:.3} {:.3} cm /{xobj_name} Do Q\n",
            page_box[0], page_box[1]
        );
        append_page_content_overlay(doc, page_id, draw_op.into_bytes())?;
    }

    Ok(())
}

fn resolve_page_box(doc: &Document, page_id: ObjectId) -> [f64; 4] {
    for key in [b"CropBox".as_slice(), b"MediaBox"] {
        if let Some(obj) = find_inherited_attr(doc, page_id, key) {
            let resolved = match obj {
                Object::Reference(r) => doc.get_object(r).ok().cloned(),
                other => Some(other),
            };
            if let Some(Object::Array(arr)) = resolved
                && arr.len() == 4
            {
                let vals: Vec<f64> = arr.iter().filter_map(obj_as_f64).collect();
                if vals.len() == 4 {
                    let x0 = vals[0].min(vals[2]);
                    let y0 = vals[1].min(vals[3]);
                    let x1 = vals[0].max(vals[2]);
                    let y1 = vals[1].max(vals[3]);
                    if (x1 - x0) > 1.0 && (y1 - y0) > 1.0 {
                        return [x0, y0, x1, y1];
                    }
                }
            }
        }
    }
    [0.0, 0.0, 612.0, 792.0]
}

fn obj_as_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Real(v) => Some(f64::from(*v)),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

fn parse_hex_color(color: &str) -> [f32; 3] {
    let trimmed = color.trim().trim_start_matches('#');
    if trimmed.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..2], 16),
            u8::from_str_radix(&trimmed[2..4], 16),
            u8::from_str_radix(&trimmed[4..6], 16),
        )
    {
        return [
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
        ];
    }
    if trimmed.len() == 3
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&trimmed[0..1], 16),
            u8::from_str_radix(&trimmed[1..2], 16),
            u8::from_str_radix(&trimmed[2..3], 16),
        )
    {
        return [
            f32::from(r * 17) / 255.0,
            f32::from(g * 17) / 255.0,
            f32::from(b * 17) / 255.0,
        ];
    }
    [0.98, 0.85, 0.2]
}

fn encode_pdf_utf16be(text: &str) -> Object {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.push(0xFE);
    bytes.push(0xFF);
    for unit in text.encode_utf16() {
        let [hi, lo] = unit.to_be_bytes();
        bytes.push(hi);
        bytes.push(lo);
    }
    Object::String(bytes, StringFormat::Literal)
}

fn escape_pdf_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if !ch.is_ascii() || ch.is_ascii_control() {
            out.push(' ');
            continue;
        }
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c => out.push(c),
        }
    }
    out
}

fn page_rotate_deg(doc: &Document, page_id: ObjectId) -> i64 {
    find_inherited_attr(doc, page_id, b"Rotate")
        .and_then(|o| o.as_i64().ok())
        .map_or(0, |v| v.rem_euclid(360))
}

fn display_norm_point_to_unrotated(nx: f64, ny: f64, rot_deg: i64) -> (f64, f64) {
    let dx = nx.clamp(0.0, 1.0);
    let dy = ny.clamp(0.0, 1.0);
    match rot_deg.rem_euclid(360) {
        90 => (dy, 1.0 - dx),
        180 => (1.0 - dx, 1.0 - dy),
        270 => (1.0 - dy, dx),
        _ => (dx, dy),
    }
}

fn display_norm_rect_to_pdf(norm: [f64; 4], page_box: [f64; 4], rot_deg: i64) -> [f64; 4] {
    let [bx0, by0, bx1, by1] = page_box;
    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let x = norm[0].clamp(0.0, 1.0);
    let y = norm[1].clamp(0.0, 1.0);
    let w = norm[2].clamp(0.002, 1.0 - x);
    let h = norm[3].clamp(0.002, 1.0 - y);

    let (ux_a, uy_a) = display_norm_point_to_unrotated(x, y, rot_deg);
    let (ux_b, uy_b) = display_norm_point_to_unrotated(x + w, y + h, rot_deg);
    let ux0 = ux_a.min(ux_b);
    let ux1 = ux_a.max(ux_b);
    let uy0 = uy_a.min(uy_b);
    let uy1 = uy_a.max(uy_b);

    let x0 = bx0 + ux0 * bw;
    let x1 = bx0 + ux1 * bw;
    let y1 = by1 - uy0 * bh;
    let y0 = (by1 - uy1 * bh).max(by0);
    [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
}

fn display_norm_point_to_pdf(nx: f64, ny: f64, page_box: [f64; 4], rot_deg: i64) -> (f64, f64) {
    let [bx0, by0, bx1, by1] = page_box;
    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let (ux, uy) = display_norm_point_to_unrotated(nx, ny, rot_deg);
    let px = bx0 + ux * bw;
    let py = (by1 - uy * bh).clamp(by0, by1);
    (px, py)
}

fn append_page_content_overlay(
    doc: &mut Document,
    page_id: ObjectId,
    overlay_ops: Vec<u8>,
) -> Result<(), String> {
    if overlay_ops.is_empty() {
        return Ok(());
    }

    let existing_streams: Vec<ObjectId> = match doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Contents").ok())
        .cloned()
    {
        Some(Object::Reference(r)) => match doc.get_object(r) {
            Ok(Object::Array(arr)) => arr.iter().filter_map(|o| o.as_reference().ok()).collect(),
            _ => vec![r],
        },
        Some(Object::Array(arr)) => arr.iter().filter_map(|o| o.as_reference().ok()).collect(),
        _ => Vec::new(),
    };

    let prefix_id = doc.add_object(Object::Stream(Stream::new(
        Dictionary::new(),
        b"q\n".to_vec(),
    )));
    let mut suffix_bytes = Vec::with_capacity(overlay_ops.len() + 4);
    suffix_bytes.extend_from_slice(b"\nQ\n");
    suffix_bytes.extend_from_slice(&overlay_ops);
    let mut suffix_stream = Stream::new(Dictionary::new(), suffix_bytes);
    let _ = suffix_stream.compress();
    let suffix_id = doc.add_object(Object::Stream(suffix_stream));

    let mut new_contents = Vec::with_capacity(existing_streams.len() + 2);
    new_contents.push(Object::Reference(prefix_id));
    for sid in existing_streams {
        new_contents.push(Object::Reference(sid));
    }
    new_contents.push(Object::Reference(suffix_id));

    let page_dict = doc
        .get_dictionary_mut(page_id)
        .map_err(|err| format!("Failed updating /Contents on page: {err}"))?;
    page_dict.set("Contents", Object::Array(new_contents));
    Ok(())
}

fn insert_page_resource(
    doc: &mut Document,
    page_id: ObjectId,
    category: &[u8],
    name: &str,
    obj_ref: ObjectId,
) -> Result<(), String> {
    let mut resources_dict = match doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Resources").ok())
        .cloned()
    {
        Some(Object::Reference(res_id)) => doc
            .get_dictionary(res_id)
            .cloned()
            .unwrap_or_else(|_| Dictionary::new()),
        Some(Object::Dictionary(d)) => d,
        _ => Dictionary::new(),
    };

    let mut subdict = match resources_dict.get(category).ok().cloned() {
        Some(Object::Reference(sub_id)) => doc
            .get_dictionary(sub_id)
            .cloned()
            .unwrap_or_else(|_| Dictionary::new()),
        Some(Object::Dictionary(d)) => d,
        _ => Dictionary::new(),
    };

    subdict.set(name.as_bytes().to_vec(), Object::Reference(obj_ref));
    resources_dict.set(category.to_vec(), Object::Dictionary(subdict));

    let page_dict = doc
        .get_dictionary_mut(page_id)
        .map_err(|err| format!("Failed updating /Resources on page: {err}"))?;
    page_dict.set("Resources", Object::Dictionary(resources_dict));
    Ok(())
}

fn build_unicode_searchable_font(doc: &mut Document, used_units: &BTreeSet<u16>) -> ObjectId {
    // Build a spec-compliant /ToUnicode CMap mapping each UTF-16BE code unit to itself.
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /PinPane-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n\
         <0000> <FFFF>\n\
         endcodespacerange\n",
    );

    let units: Vec<u16> = used_units.iter().copied().collect();
    for chunk in units.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for &u in chunk {
            cmap.push_str(&format!("<{u:04X}> <{u:04X}>\n"));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str(
        "endcmap\n\
         CMapName currentdict /CMap defineresource pop\n\
         end\n\
         end\n",
    );

    let mut cmap_stream = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = cmap_stream.compress();
    let cmap_id = doc.add_object(Object::Stream(cmap_stream));

    let mut fd = Dictionary::new();
    fd.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    fd.set("FontName", Object::Name(b"PinPaneUnicode".to_vec()));
    fd.set("Flags", Object::Integer(32));
    fd.set(
        "FontBBox",
        Object::Array(vec![
            Object::Integer(0),
            Object::Integer(-200),
            Object::Integer(1000),
            Object::Integer(900),
        ]),
    );
    fd.set("ItalicAngle", Object::Integer(0));
    fd.set("Ascent", Object::Integer(800));
    fd.set("Descent", Object::Integer(-200));
    fd.set("CapHeight", Object::Integer(700));
    fd.set("StemV", Object::Integer(80));
    let fd_id = doc.add_object(Object::Dictionary(fd));

    let mut cid_sys = Dictionary::new();
    cid_sys.set(
        "Registry",
        Object::String(b"Adobe".to_vec(), StringFormat::Literal),
    );
    cid_sys.set(
        "Ordering",
        Object::String(b"Identity".to_vec(), StringFormat::Literal),
    );
    cid_sys.set("Supplement", Object::Integer(0));

    let mut cid_font = Dictionary::new();
    cid_font.set("Type", Object::Name(b"Font".to_vec()));
    cid_font.set("Subtype", Object::Name(b"CIDFontType2".to_vec()));
    cid_font.set("BaseFont", Object::Name(b"PinPaneUnicode".to_vec()));
    cid_font.set("CIDSystemInfo", Object::Dictionary(cid_sys));
    cid_font.set("FontDescriptor", Object::Reference(fd_id));
    cid_font.set("DW", Object::Integer(500));
    let cid_font_id = doc.add_object(Object::Dictionary(cid_font));

    let mut type0 = Dictionary::new();
    type0.set("Type", Object::Name(b"Font".to_vec()));
    type0.set("Subtype", Object::Name(b"Type0".to_vec()));
    type0.set("BaseFont", Object::Name(b"PinPaneUnicode".to_vec()));
    type0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    type0.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(cid_font_id)]),
    );
    type0.set("ToUnicode", Object::Reference(cmap_id));
    doc.add_object(Object::Dictionary(type0))
}

fn is_rtl_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0590..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
    )
}

/// Convert logical Unicode text into PDF left-to-right visual order using full UAX #9 BiDi
/// (`unicode_bidi`) so PDFium, Adobe Acrobat, and Chrome extract mixed Arabic+English+Numbers cleanly.
fn to_pdf_visual_order(text: &str) -> String {
    if !text.chars().any(is_rtl_char) {
        return text.to_owned();
    }
    let default_level = Some(unicode_bidi::Level::rtl());
    let bidi = unicode_bidi::BidiInfo::new(text, default_level);
    let mut out = String::with_capacity(text.len());
    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for rr in runs {
            let seg = &text[rr.clone()];
            if seg.is_empty() {
                continue;
            }
            if levels[rr.start].is_rtl() {
                for ch in seg.chars().rev() {
                    out.push(ch);
                }
            } else {
                out.push_str(seg);
            }
        }
    }
    out
}

fn encode_utf16be_hex(text: &str) -> String {
    let visual = to_pdf_visual_order(text);
    let mut out = String::with_capacity(visual.len() * 4);
    for u in visual.encode_utf16() {
        out.push_str(&format!("{u:04X}"));
    }
    out
}

fn format_invisible_unicode_text_op(
    font_name: &str,
    text: &str,
    rect: [f64; 4],
    font_size_pt: f64,
) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return String::new();
    }

    let w = (rect[2] - rect[0]).max(4.0);
    let h = (rect[3] - rect[1]).max(4.0);
    let fs = font_size_pt.clamp(6.0, (h / (lines.len() as f64)).clamp(6.0, 72.0));
    let line_step = (h / (lines.len() as f64)).max(fs);

    let mut ops = String::new();
    for (i, line) in lines.iter().enumerate() {
        let hex = encode_utf16be_hex(line);
        if hex.is_empty() {
            continue;
        }
        let char_count = line.encode_utf16().count().max(1) as f64;
        let est_w = (char_count * fs * 0.5).max(1.0);
        let tz = ((w / est_w) * 100.0).clamp(25.0, 220.0);
        let y = (rect[3] - ((i as f64) + 0.82) * line_step).clamp(rect[1], rect[3]);
        ops.push_str(&format!(
            "q BT /{font_name} {fs:.2} Tf 3 Tr {tz:.1} Tz {:.2} {y:.2} Td <{hex}> Tj ET Q\n",
            rect[0]
        ));
    }
    ops
}

#[allow(clippy::too_many_arguments)]
fn apply_page_content_burnins(
    doc: &mut Document,
    page_id: ObjectId,
    replacements: &[&PdfTextReplacement],
    ocr_lines: &[&PdfSearchableOcrLine],
    redacts: &[&PdfAnnotation],
    img_seq: &mut usize,
    font_seq: &mut usize,
    gs_seq: &mut usize,
) -> Result<(), String> {
    let page_box = resolve_page_box(doc, page_id);
    let rot_deg = page_rotate_deg(doc, page_id);

    // Step 1: Gradient-preserving surgical removal of ONLY the targeted digital text operators
    // (for both existing-text replacements AND permanent redactions).
    // Survivor sub-spans (`redact-survivor-*`) are draw-only and never trigger stripping or covers.
    let mut strip_regions: Vec<vector_text::TargetStripRegion> =
        Vec::with_capacity(replacements.len() + redacts.len());
    let mut rep_strip_slot: Vec<Option<usize>> = Vec::with_capacity(replacements.len());
    for rep in replacements {
        if rep.id.starts_with("redact-survivor-") {
            rep_strip_slot.push(None);
            continue;
        }
        let pdf_rect = rep
            .orig_pdf_rect
            .unwrap_or_else(|| display_norm_rect_to_pdf(rep.orig_rect, page_box, rot_deg));
        let slot = strip_regions.len();
        strip_regions.push(vector_text::TargetStripRegion {
            pdf_rect,
            baseline_y_pt: rep.baseline_y_pt,
            font_size_pt: rep.font_size_pt,
        });
        rep_strip_slot.push(Some(slot));
    }
    for ann in redacts {
        let norm = ann.rect.unwrap_or([0.1, 0.1, 0.25, 0.06]);
        let pdf_rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
        strip_regions.push(vector_text::TargetStripRegion {
            pdf_rect,
            baseline_y_pt: None,
            font_size_pt: None,
        });
    }

    let strip_hits = if !strip_regions.is_empty() {
        vector_text::surgical_strip_page_text(doc, page_id, &strip_regions).unwrap_or_else(|_| {
            vec![0usize; strip_regions.len()]
        })
    } else {
        Vec::new()
    };

    // Collect UTF-16 code units for invisible 3 Tr searchable OCR layers (and PNG fallback).
    let mut used_units: BTreeSet<u16> = BTreeSet::new();
    for line in ocr_lines {
        for u in line.text.trim().encode_utf16() {
            used_units.insert(u);
        }
    }

    let mut ops = String::new();
    let mut fallback_reps_needing_3tr: Vec<(&PdfTextReplacement, [f64; 4])> = Vec::new();

    // 1. Burn in existing-text replacements as 100% VECTOR TrueType CIDFontType2 text!
    for (ri, rep) in replacements.iter().enumerate() {
        let is_survivor = rep.id.starts_with("redact-survivor-");
        let stripped_count = rep_strip_slot
            .get(ri)
            .and_then(|s| *s)
            .and_then(|slot| strip_hits.get(slot).copied())
            .unwrap_or(0);
        // Only paint opaque background cover for scanned OCR blocks or if surgical strip matched 0 ops.
        let need_cover = !is_survivor && (rep.paint_cover || stripped_count == 0);
        if need_cover {
            let orig = rep
                .orig_pdf_rect
                .unwrap_or_else(|| display_norm_rect_to_pdf(rep.orig_rect, page_box, rot_deg));
            let pad = 0.8;
            let x0 = (orig[0] - pad).max(page_box[0]);
            let y0 = (orig[1] - pad).max(page_box[1]);
            let x1 = (orig[2] + pad).min(page_box[2]);
            let y1 = (orig[3] + pad).min(page_box[3]);
            let cw = (x1 - x0).max(1.0);
            let ch = (y1 - y0).max(1.0);
            let bg = if rep.cover_color.trim().is_empty() {
                [1.0f32, 1.0, 1.0]
            } else {
                parse_hex_color(&rep.cover_color)
            };
            ops.push_str(&format!(
                "q {:.4} {:.4} {:.4} rg {x0:.2} {y0:.2} {cw:.2} {ch:.2} re f Q\n",
                bg[0], bg[1], bg[2]
            ));
        }

        if !rep.new_text.trim().is_empty() {
            let target = display_norm_rect_to_pdf(rep.new_rect, page_box, rot_deg);
            let th = (target[3] - target[1]).max(4.0);
            let fs = rep
                .font_size_pt
                .unwrap_or_else(|| (th * 0.75).clamp(6.0, 72.0));
            let moved = rep.moved_or_resized.unwrap_or(false);
            let exact_anchor = if !moved
                && let (Some(ox), Some(rx), Some(by)) =
                    (rep.origin_x_pt, rep.right_x_pt, rep.baseline_y_pt)
            {
                Some((ox, rx, by))
            } else {
                None
            };
            let color_rgb = rep
                .color
                .as_deref()
                .map(parse_hex_color)
                .unwrap_or([0.07, 0.09, 0.15]);
            let fill_rgb = rep
                .fill_color
                .as_deref()
                .map(str::trim)
                .filter(|s| {
                    !s.is_empty()
                        && !s.eq_ignore_ascii_case("transparent")
                        && !s.eq_ignore_ascii_case("none")
                })
                .map(parse_hex_color);
            let spec = vector_text::VectorTextSpec {
                text: &rep.new_text,
                font_family: rep.font_family.as_deref().unwrap_or("Segoe UI"),
                orig_font_name: rep.orig_font_name.as_deref(),
                font_size_pt: fs,
                bold: rep.bold.unwrap_or(false),
                italic: rep.italic.unwrap_or(false),
                underline: rep.underline.unwrap_or(false),
                strikethrough: rep.strikethrough.unwrap_or(false),
                color_rgb,
                fill_rgb,
                border_rgb: None,
                border_width_pt: 0.0,
                opacity: rep.opacity.unwrap_or(1.0).clamp(0.05, 1.0) as f32,
                align: rep.align.as_deref().unwrap_or("left"),
                direction: rep.direction.as_deref().unwrap_or("auto"),
                line_height: rep.line_height.unwrap_or(1.25),
                target_rect: target,
                page_box,
                exact_anchor,
            };

            if let Ok(vec_out) = vector_text::build_vector_text_ops(doc, &spec, font_seq, gs_seq) {
                insert_page_resource(doc, page_id, b"Font", &vec_out.font_res_name, vec_out.font_id)?;
                if let Some((gs_name, gs_obj)) = vec_out.gs_id {
                    insert_page_resource(doc, page_id, b"ExtGState", &gs_name, gs_obj)?;
                }
                ops.push_str(&vec_out.ops);
            } else {
                // Emergency fallback when no system TTF fonts exist: PNG + 3 Tr layer
                if let Some(ref b64) = rep.rendered_png_base64
                    && !b64.trim().is_empty()
                {
                    let tw = (target[2] - target[0]).max(4.0);
                    let img_id = embed_rgba_png_xobject(doc, b64)?;
                    let img_name = format!("PinImg{}", *img_seq);
                    *img_seq += 1;
                    insert_page_resource(doc, page_id, b"XObject", &img_name, img_id)?;
                    ops.push_str(&format!(
                        "q {tw:.3} 0 0 {th:.3} {:.3} {:.3} cm /{img_name} Do Q\n",
                        target[0], target[1]
                    ));
                }
                for u in rep.new_text.trim().encode_utf16() {
                    used_units.insert(u);
                }
                fallback_reps_needing_3tr.push((rep, target));
            }
        }
    }

    let font_name = "PinUniF0";
    if !used_units.is_empty() {
        let font_id = build_unicode_searchable_font(doc, &used_units);
        insert_page_resource(doc, page_id, b"Font", font_name, font_id)?;
    }
    for (rep, target) in fallback_reps_needing_3tr {
        let th = (target[3] - target[1]).max(4.0);
        let fs = rep.font_size_pt.unwrap_or_else(|| (th * 0.75).clamp(6.0, 72.0));
        ops.push_str(&format_invisible_unicode_text_op(
            font_name,
            &rep.new_text,
            target,
            fs,
        ));
    }

    // 2. Burn in invisible searchable OCR text layers (`3 Tr`).
    for line in ocr_lines {
        if line.text.trim().is_empty() {
            continue;
        }
        let rect = display_norm_rect_to_pdf(line.rect, page_box, rot_deg);
        ops.push_str(&format_invisible_unicode_text_op(
            font_name,
            &line.text,
            rect,
            line.font_size_pt,
        ));
    }

    // 3. Burn in permanent redactions directly into the page content stream.
    for ann in redacts {
        let norm = ann.rect.unwrap_or([0.1, 0.1, 0.25, 0.06]);
        let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
        let rw = (rect[2] - rect[0]).max(2.0);
        let rh = (rect[3] - rect[1]).max(2.0);
        let rgb = parse_hex_color(&ann.color);
        ops.push_str(&format!(
            "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {rw:.2} {rh:.2} re f Q\n",
            rgb[0], rgb[1], rgb[2], rect[0], rect[1]
        ));
        if let Some(ref b64) = ann.stamp_png_base64
            && !b64.trim().is_empty()
        {
            let img_id = embed_rgba_png_xobject(doc, b64)?;
            let img_name = format!("PinImg{}", *img_seq);
            *img_seq += 1;
            insert_page_resource(doc, page_id, b"XObject", &img_name, img_id)?;
            ops.push_str(&format!(
                "q {rw:.3} 0 0 {rh:.3} {:.3} {:.3} cm /{img_name} Do Q\n",
                rect[0], rect[1]
            ));
        }
    }

    append_page_content_overlay(doc, page_id, ops.into_bytes())
}

fn f32_obj(v: f64) -> Object {
    Object::Real(v as f32)
}

fn rect_array(rect: [f64; 4]) -> Object {
    Object::Array(vec![
        f32_obj(rect[0]),
        f32_obj(rect[1]),
        f32_obj(rect[2]),
        f32_obj(rect[3]),
    ])
}

fn color_array(rgb: [f32; 3]) -> Object {
    Object::Array(vec![
        Object::Real(rgb[0]),
        Object::Real(rgb[1]),
        Object::Real(rgb[2]),
    ])
}

fn build_ext_gstate_resources(alpha: f32, blend_mode: Option<&str>) -> Dictionary {
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(alpha));
    gs.set("CA", Object::Real(alpha));
    if let Some(bm) = blend_mode {
        gs.set("BM", Object::Name(bm.as_bytes().to_vec()));
    }
    let mut gs_map = Dictionary::new();
    gs_map.set("GS1", Object::Dictionary(gs));
    let mut resources = Dictionary::new();
    resources.set("ExtGState", Object::Dictionary(gs_map));
    resources
}

fn display_size_for_pdf_rect(rect: [f64; 4], rot_deg: i64) -> (f64, f64) {
    let pdf_w = (rect[2] - rect[0]).max(2.0);
    let pdf_h = (rect[3] - rect[1]).max(2.0);
    if matches!(rot_deg.rem_euclid(360), 90 | 270) {
        (pdf_h, pdf_w)
    } else {
        (pdf_w, pdf_h)
    }
}

fn add_form_xobject(
    doc: &mut Document,
    bbox: [f64; 4],
    resources: Dictionary,
    content: Vec<u8>,
) -> ObjectId {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Form".to_vec()));
    dict.set("FormType", Object::Integer(1));
    dict.set("BBox", rect_array(bbox));
    dict.set("Resources", Object::Dictionary(resources));
    doc.add_object(Object::Stream(Stream::new(dict, content)))
}

/// Build an `/AP /N` Form XObject in display-upright `[0, 0, disp_w, disp_h]` space with a
/// counter-rotation `/Matrix` so annotations appear upright on `0°/90°/180°/270°` pages.
fn add_rotated_form_xobject(
    doc: &mut Document,
    disp_w: f64,
    disp_h: f64,
    rot_deg: i64,
    resources: Dictionary,
    content: Vec<u8>,
) -> ObjectId {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Form".to_vec()));
    dict.set("FormType", Object::Integer(1));
    dict.set("BBox", rect_array([0.0, 0.0, disp_w, disp_h]));
    match rot_deg.rem_euclid(360) {
        90 => {
            dict.set(
                "Matrix",
                Object::Array(vec![
                    f32_obj(0.0),
                    f32_obj(1.0),
                    f32_obj(-1.0),
                    f32_obj(0.0),
                    f32_obj(disp_h),
                    f32_obj(0.0),
                ]),
            );
        }
        180 => {
            dict.set(
                "Matrix",
                Object::Array(vec![
                    f32_obj(-1.0),
                    f32_obj(0.0),
                    f32_obj(0.0),
                    f32_obj(-1.0),
                    f32_obj(disp_w),
                    f32_obj(disp_h),
                ]),
            );
        }
        270 => {
            dict.set(
                "Matrix",
                Object::Array(vec![
                    f32_obj(0.0),
                    f32_obj(-1.0),
                    f32_obj(1.0),
                    f32_obj(0.0),
                    f32_obj(0.0),
                    f32_obj(disp_w),
                ]),
            );
        }
        _ => {}
    }
    dict.set("Resources", Object::Dictionary(resources));
    doc.add_object(Object::Stream(Stream::new(dict, content)))
}

fn build_pinpane_annot_meta(ann: &PdfAnnotation) -> Option<String> {
    let mut map = serde_json::Map::new();
    if let Some(ref v) = ann.font_family {
        map.insert("fontFamily".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.font_size {
        map.insert("fontSize".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.bold {
        map.insert("bold".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.italic {
        map.insert("italic".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.underline {
        map.insert("underline".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.strikethrough {
        map.insert("strikethrough".to_owned(), serde_json::json!(v));
    }
    if let Some(ref v) = ann.align {
        map.insert("align".to_owned(), serde_json::json!(v));
    }
    if let Some(ref v) = ann.direction {
        map.insert("direction".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.line_height {
        map.insert("lineHeight".to_owned(), serde_json::json!(v));
    }
    if let Some(ref v) = ann.fill_color {
        map.insert("fillColor".to_owned(), serde_json::json!(v));
    }
    if let Some(ref v) = ann.border_color {
        map.insert("borderColor".to_owned(), serde_json::json!(v));
    }
    if let Some(v) = ann.arrow_end {
        map.insert("arrowEnd".to_owned(), serde_json::json!(v));
    }
    if map.is_empty() {
        None
    } else {
        serde_json::to_string(&map).ok()
    }
}

fn remove_page_annots_by_indices(doc: &mut Document, page_id: ObjectId, desc_indices: &[usize]) {
    if desc_indices.is_empty() {
        return;
    }
    let existing_ref = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Annots").ok())
        .and_then(|o| o.as_reference().ok());

    if let Some(arr_ref) = existing_ref
        && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_ref)
    {
        for &idx in desc_indices {
            if idx < arr.len() {
                arr.remove(idx);
            }
        }
        return;
    }

    if let Ok(page_dict) = doc.get_dictionary_mut(page_id)
        && let Ok(Object::Array(arr)) = page_dict.get_mut(b"Annots")
    {
        for &idx in desc_indices {
            if idx < arr.len() {
                arr.remove(idx);
            }
        }
    }
}

fn build_ap_dict(normal_ref: ObjectId) -> Object {
    let mut ap = Dictionary::new();
    ap.set("N", Object::Reference(normal_ref));
    Object::Dictionary(ap)
}

fn apply_annotation(
    doc: &mut Document,
    page_id: ObjectId,
    ann: &PdfAnnotation,
) -> Result<(), String> {
    let page_box = resolve_page_box(doc, page_id);
    let rot_deg = page_rotate_deg(doc, page_id);
    let rgb = parse_hex_color(&ann.color);
    let opacity = (ann.opacity.clamp(0.05, 1.0)) as f32;
    let stroke_w = ann.stroke_width.clamp(0.5, 24.0);
    let fill_rgb = ann
        .fill_color
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("transparent") && !s.eq_ignore_ascii_case("none"))
        .map(parse_hex_color);

    let mut annot = Dictionary::new();
    annot.set("Type", Object::Name(b"Annot".to_vec()));
    annot.set("F", Object::Integer(4)); // Print flag
    annot.set("C", color_array(rgb));
    annot.set("CA", Object::Real(opacity));
    if !ann.id.is_empty() {
        annot.set("NM", encode_pdf_utf16be(&ann.id));
    }
    if let Some(meta_json) = build_pinpane_annot_meta(ann) {
        annot.set(
            "PinPaneMeta",
            Object::String(meta_json.into_bytes(), StringFormat::Literal),
        );
    }

    match ann.kind {
        PdfAnnotationKind::Highlight => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.04]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (disp_w, disp_h) = display_size_for_pdf_rect(rect, rot_deg);
            annot.set("Subtype", Object::Name(b"Highlight".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set(
                "QuadPoints",
                Object::Array(vec![
                    f32_obj(rect[0]),
                    f32_obj(rect[3]),
                    f32_obj(rect[2]),
                    f32_obj(rect[3]),
                    f32_obj(rect[0]),
                    f32_obj(rect[1]),
                    f32_obj(rect[2]),
                    f32_obj(rect[1]),
                ]),
            );
            let stream = format!(
                "q /GS1 gs {:.4} {:.4} {:.4} rg 0 0 {:.3} {:.3} re f Q\n",
                rgb[0], rgb[1], rgb[2], disp_w, disp_h
            );
            let ap_id = add_rotated_form_xobject(
                doc,
                disp_w,
                disp_h,
                rot_deg,
                build_ext_gstate_resources(opacity, Some("Multiply")),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Underline => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.03]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (disp_w, disp_h) = display_size_for_pdf_rect(rect, rot_deg);
            let lw = stroke_w.clamp(1.0, 6.0);
            annot.set("Subtype", Object::Name(b"Underline".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set(
                "QuadPoints",
                Object::Array(vec![
                    f32_obj(rect[0]),
                    f32_obj(rect[3]),
                    f32_obj(rect[2]),
                    f32_obj(rect[3]),
                    f32_obj(rect[0]),
                    f32_obj(rect[1]),
                    f32_obj(rect[2]),
                    f32_obj(rect[1]),
                ]),
            );
            let y_line = (lw * 0.6).min(disp_h * 0.45);
            let stream = format!(
                "q /GS1 gs {:.4} {:.4} {:.4} RG {lw:.2} w 0 {y_line:.2} m {disp_w:.2} {y_line:.2} l S Q\n",
                rgb[0], rgb[1], rgb[2]
            );
            let ap_id = add_rotated_form_xobject(
                doc,
                disp_w,
                disp_h,
                rot_deg,
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::StrikeOut => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.03]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (disp_w, disp_h) = display_size_for_pdf_rect(rect, rot_deg);
            let lw = stroke_w.clamp(1.0, 6.0);
            annot.set("Subtype", Object::Name(b"StrikeOut".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set(
                "QuadPoints",
                Object::Array(vec![
                    f32_obj(rect[0]),
                    f32_obj(rect[3]),
                    f32_obj(rect[2]),
                    f32_obj(rect[3]),
                    f32_obj(rect[0]),
                    f32_obj(rect[1]),
                    f32_obj(rect[2]),
                    f32_obj(rect[1]),
                ]),
            );
            let y_mid = disp_h * 0.5;
            let stream = format!(
                "q /GS1 gs {:.4} {:.4} {:.4} RG {lw:.2} w 0 {y_mid:.2} m {disp_w:.2} {y_mid:.2} l S Q\n",
                rgb[0], rgb[1], rgb[2]
            );
            let ap_id = add_rotated_form_xobject(
                doc,
                disp_w,
                disp_h,
                rot_deg,
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Rect => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.25, 0.15]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (w, h) = display_size_for_pdf_rect(rect, rot_deg);
            annot.set("Subtype", Object::Name(b"Square".to_vec()));
            annot.set("Rect", rect_array(rect));
            if let Some(fc) = fill_rgb {
                annot.set("IC", color_array(fc));
            }
            let mut bs = Dictionary::new();
            bs.set("W", f32_obj(stroke_w));
            annot.set("BS", Object::Dictionary(bs));

            let half = (stroke_w / 2.0).min(w / 4.0).min(h / 4.0);
            let rw = (w - 2.0 * half).max(1.0);
            let rh = (h - 2.0 * half).max(1.0);
            let stream = if let Some(fc) = fill_rgb {
                format!(
                    "q /GS1 gs {:.4} {:.4} {:.4} rg {:.4} {:.4} {:.4} RG {stroke_w:.3} w {half:.3} {half:.3} {rw:.3} {rh:.3} re B Q\n",
                    fc[0], fc[1], fc[2], rgb[0], rgb[1], rgb[2]
                )
            } else {
                format!(
                    "q /GS1 gs {:.4} {:.4} {:.4} RG {stroke_w:.3} w {half:.3} {half:.3} {rw:.3} {rh:.3} re S Q\n",
                    rgb[0], rgb[1], rgb[2]
                )
            };
            let ap_id = add_rotated_form_xobject(
                doc,
                w,
                h,
                rot_deg,
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Ellipse => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.2, 0.15]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (w, h) = display_size_for_pdf_rect(rect, rot_deg);
            annot.set("Subtype", Object::Name(b"Circle".to_vec()));
            annot.set("Rect", rect_array(rect));
            if let Some(fc) = fill_rgb {
                annot.set("IC", color_array(fc));
            }
            let mut bs = Dictionary::new();
            bs.set("W", f32_obj(stroke_w));
            annot.set("BS", Object::Dictionary(bs));

            let half = (stroke_w / 2.0).min(w / 4.0).min(h / 4.0);
            let cx = w * 0.5;
            let cy = h * 0.5;
            let rx = (w * 0.5 - half).max(0.5);
            let ry = (h * 0.5 - half).max(0.5);
            let kx = rx * 0.552_284_749_8;
            let ky = ry * 0.552_284_749_8;
            let op = if fill_rgb.is_some() { "B" } else { "S" };
            let fill_cmd = fill_rgb
                .map(|fc| format!("{:.4} {:.4} {:.4} rg ", fc[0], fc[1], fc[2]))
                .unwrap_or_default();
            let stream = format!(
                "q /GS1 gs {fill_cmd}{:.4} {:.4} {:.4} RG {stroke_w:.3} w \
                 {:.3} {:.3} m \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {op} Q\n",
                rgb[0],
                rgb[1],
                rgb[2],
                cx + rx,
                cy,
                cx + rx,
                cy + ky,
                cx + kx,
                cy + ry,
                cx,
                cy + ry,
                cx - kx,
                cy + ry,
                cx - rx,
                cy + ky,
                cx - rx,
                cy,
                cx - rx,
                cy - ky,
                cx - kx,
                cy - ry,
                cx,
                cy - ry,
                cx + kx,
                cy - ry,
                cx + rx,
                cy - ky,
                cx + rx,
                cy,
            );
            let ap_id = add_rotated_form_xobject(
                doc,
                w,
                h,
                rot_deg,
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Line => {
            let (p0, p1) = if ann.points.len() >= 2 {
                (
                    display_norm_point_to_pdf(ann.points[0].x, ann.points[0].y, page_box, rot_deg),
                    display_norm_point_to_pdf(ann.points[1].x, ann.points[1].y, page_box, rot_deg),
                )
            } else if let Some(r) = ann.rect {
                let pr = display_norm_rect_to_pdf(r, page_box, rot_deg);
                ((pr[0], pr[1]), (pr[2], pr[3]))
            } else {
                return Ok(());
            };
            let arrow = ann.arrow_end.unwrap_or(false);
            let pad = (stroke_w * 3.5).max(10.0);
            let rect = [
                p0.0.min(p1.0) - pad,
                p0.1.min(p1.1) - pad,
                p0.0.max(p1.0) + pad,
                p0.1.max(p1.1) + pad,
            ];
            let w = (rect[2] - rect[0]).max(4.0);
            let h = (rect[3] - rect[1]).max(4.0);

            annot.set("Subtype", Object::Name(b"Line".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set(
                "L",
                Object::Array(vec![
                    f32_obj(p0.0),
                    f32_obj(p0.1),
                    f32_obj(p1.0),
                    f32_obj(p1.1),
                ]),
            );
            if arrow {
                annot.set(
                    "LE",
                    Object::Array(vec![
                        Object::Name(b"None".to_vec()),
                        Object::Name(b"ClosedArrow".to_vec()),
                    ]),
                );
            }
            let mut bs = Dictionary::new();
            bs.set("W", f32_obj(stroke_w));
            annot.set("BS", Object::Dictionary(bs));

            let lx0 = p0.0 - rect[0];
            let ly0 = p0.1 - rect[1];
            let lx1 = p1.0 - rect[0];
            let ly1 = p1.1 - rect[1];
            let dx = lx1 - lx0;
            let dy = ly1 - ly0;
            let len = dx.hypot(dy).max(1.0);
            let ux = dx / len;
            let uy = dy / len;
            let head_len = (stroke_w * 3.8).clamp(8.0, 22.0);
            // Shorten the arrow shaft so its round cap sits cleanly inside the arrowhead triangle.
            let (sx1, sy1) = if arrow && len > head_len * 0.8 {
                (lx1 - ux * (head_len * 0.72), ly1 - uy * (head_len * 0.72))
            } else {
                (lx1, ly1)
            };
            let mut stream = format!(
                "q /GS1 gs 1 J 1 j {:.4} {:.4} {:.4} RG {stroke_w:.3} w {lx0:.3} {ly0:.3} m {sx1:.3} {sy1:.3} l S ",
                rgb[0], rgb[1], rgb[2]
            );
            if arrow {
                let head_w = head_len * 0.45;
                let bx = lx1 - ux * head_len;
                let by = ly1 - uy * head_len;
                let px = -uy * head_w;
                let py = ux * head_w;
                stream.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg {lx1:.3} {ly1:.3} m {:.3} {:.3} l {:.3} {:.3} l h f ",
                    rgb[0],
                    rgb[1],
                    rgb[2],
                    bx + px,
                    by + py,
                    bx - px,
                    by - py
                ));
            }
            stream.push_str("Q\n");
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Ink => {
            if ann.points.is_empty() {
                return Ok(());
            }
            let pdf_pts: Vec<(f64, f64)> = ann
                .points
                .iter()
                .map(|p| display_norm_point_to_pdf(p.x, p.y, page_box, rot_deg))
                .collect();
            let mut min_x = f64::INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for &(px, py) in &pdf_pts {
                min_x = min_x.min(px);
                min_y = min_y.min(py);
                max_x = max_x.max(px);
                max_y = max_y.max(py);
            }
            let pad = stroke_w.max(2.0);
            let rect = [min_x - pad, min_y - pad, max_x + pad, max_y + pad];
            let w = (rect[2] - rect[0]).max(2.0);
            let h = (rect[3] - rect[1]).max(2.0);

            annot.set("Subtype", Object::Name(b"Ink".to_vec()));
            annot.set("Rect", rect_array(rect));
            let mut ink_coords = Vec::with_capacity(pdf_pts.len() * 2);
            for &(px, py) in &pdf_pts {
                ink_coords.push(f32_obj(px));
                ink_coords.push(f32_obj(py));
            }
            annot.set(
                "InkList",
                Object::Array(vec![Object::Array(ink_coords)]),
            );
            let mut bs = Dictionary::new();
            bs.set("W", f32_obj(stroke_w));
            annot.set("BS", Object::Dictionary(bs));

            let mut stream = format!(
                "q /GS1 gs 1 J 1 j {:.4} {:.4} {:.4} RG {:.3} w ",
                rgb[0], rgb[1], rgb[2], stroke_w
            );
            if let Some(&(first_x, first_y)) = pdf_pts.first() {
                let mut cur = (first_x - rect[0], first_y - rect[1]);
                stream.push_str(&format!("{:.3} {:.3} m ", cur.0, cur.1));
                if pdf_pts.len() == 1 {
                    stream.push_str(&format!("{:.3} {:.3} l ", cur.0 + 0.5, cur.1));
                } else if pdf_pts.len() == 2 {
                    let end = (pdf_pts[1].0 - rect[0], pdf_pts[1].1 - rect[1]);
                    stream.push_str(&format!("{:.3} {:.3} l ", end.0, end.1));
                } else {
                    // Smooth midpoint quadratic-to-cubic Bezier curve through all interior points.
                    for i in 1..pdf_pts.len() - 1 {
                        let ctrl = (pdf_pts[i].0 - rect[0], pdf_pts[i].1 - rect[1]);
                        let next = (pdf_pts[i + 1].0 - rect[0], pdf_pts[i + 1].1 - rect[1]);
                        let mid = ((ctrl.0 + next.0) * 0.5, (ctrl.1 + next.1) * 0.5);
                        let c1 = (
                            cur.0 + (2.0 / 3.0) * (ctrl.0 - cur.0),
                            cur.1 + (2.0 / 3.0) * (ctrl.1 - cur.1),
                        );
                        let c2 = (
                            mid.0 + (2.0 / 3.0) * (ctrl.0 - mid.0),
                            mid.1 + (2.0 / 3.0) * (ctrl.1 - mid.1),
                        );
                        stream.push_str(&format!(
                            "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c ",
                            c1.0, c1.1, c2.0, c2.1, mid.0, mid.1
                        ));
                        cur = mid;
                    }
                    let last = (
                        pdf_pts[pdf_pts.len() - 1].0 - rect[0],
                        pdf_pts[pdf_pts.len() - 1].1 - rect[1],
                    );
                    stream.push_str(&format!("{:.3} {:.3} l ", last.0, last.1));
                }
            }
            stream.push_str("S Q\n");
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Note => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.04, 0.04]);
            let (px, py) = display_norm_point_to_pdf(norm[0], norm[1], page_box, rot_deg);
            let size = 22.0;
            let rect = [
                px.clamp(page_box[0], (page_box[2] - size).max(page_box[0])),
                (py - size).clamp(page_box[1], (page_box[3] - size).max(page_box[1])),
                (px + size).clamp(page_box[0] + size, page_box[2]),
                py.clamp(page_box[1] + size, page_box[3]),
            ];
            let (w, h) = display_size_for_pdf_rect(rect, rot_deg);
            annot.set("Subtype", Object::Name(b"Text".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set("Name", Object::Name(b"Comment".to_vec()));
            if let Some(ref text) = ann.text {
                annot.set("Contents", encode_pdf_utf16be(text));
            }
            let stream = format!(
                "q /GS1 gs {:.4} {:.4} {:.4} rg 0.25 0.22 0.18 RG 1.2 w \
                 1 1 {:.3} {:.3} re B \
                 0.25 0.22 0.18 RG 1.0 w \
                 4 {:.3} m {:.3} {:.3} l \
                 4 {:.3} m {:.3} {:.3} l \
                 4 {:.3} m {:.3} {:.3} l S Q\n",
                rgb[0],
                rgb[1],
                rgb[2],
                w - 2.0,
                h - 2.0,
                h * 0.68,
                w - 4.0,
                h * 0.68,
                h * 0.48,
                w - 4.0,
                h * 0.48,
                h * 0.28,
                w * 0.65,
                h * 0.28
            );
            let ap_id = add_rotated_form_xobject(
                doc,
                w,
                h,
                rot_deg,
                build_ext_gstate_resources(opacity, None),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::FreeText => {
            let mut norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.08]);
            let mut rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (mut disp_w, mut disp_h) = display_size_for_pdf_rect(rect, rot_deg);
            let font_size = ann.font_size.unwrap_or(14.0).clamp(6.0, 96.0);
            let border_rgb = ann
                .border_color
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("transparent") && !s.eq_ignore_ascii_case("none"))
                .map(parse_hex_color);

            annot.set("Subtype", Object::Name(b"FreeText".to_vec()));
            annot.set(
                "DA",
                Object::String(
                    format!("/Helv {font_size:.1} Tf {:.3} {:.3} {:.3} rg", rgb[0], rgb[1], rgb[2])
                        .into_bytes(),
                    StringFormat::Literal,
                ),
            );
            if let Some(ref text) = ann.text {
                annot.set("Contents", encode_pdf_utf16be(text));
            }

            let ap_id = if let Some(ref text) = ann.text
                && !text.trim().is_empty()
            {
                let mut f_seq = 0usize;
                let mut g_seq = 0usize;
                let make_spec = |dw: f64, dh: f64| vector_text::VectorTextSpec {
                    text,
                    font_family: ann.font_family.as_deref().unwrap_or("Segoe UI"),
                    orig_font_name: None,
                    font_size_pt: font_size,
                    bold: ann.bold.unwrap_or(false),
                    italic: ann.italic.unwrap_or(false),
                    underline: ann.underline.unwrap_or(false),
                    strikethrough: ann.strikethrough.unwrap_or(false),
                    color_rgb: rgb,
                    fill_rgb,
                    border_rgb,
                    border_width_pt: stroke_w.clamp(0.5, 8.0),
                    opacity,
                    align: ann.align.as_deref().unwrap_or("left"),
                    direction: ann.direction.as_deref().unwrap_or("auto"),
                    line_height: ann.line_height.unwrap_or(1.35),
                    target_rect: [0.0, 0.0, dw, dh],
                    page_box: [0.0, 0.0, dw, dh],
                    exact_anchor: None,
                };
                let first_spec = make_spec(disp_w, disp_h);
                if let Ok(mut vec_out) =
                    vector_text::build_vector_text_ops(doc, &first_spec, &mut f_seq, &mut g_seq)
                {
                    // Auto-expand FreeText height downward when wrapped lines exceed box height so
                    // multi-line text is never clipped by the Form XObject /BBox!
                    if vec_out.content_height_pt > disp_h + 0.5 {
                        let disp_page_h = if matches!(rot_deg.rem_euclid(360), 90 | 270) {
                            (page_box[2] - page_box[0]).max(72.0)
                        } else {
                            (page_box[3] - page_box[1]).max(72.0)
                        };
                        let needed_norm_h = (vec_out.content_height_pt / disp_page_h).min(1.0 - norm[1]);
                        if needed_norm_h > norm[3] {
                            norm[3] = needed_norm_h;
                            rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
                            let (nw, nh) = display_size_for_pdf_rect(rect, rot_deg);
                            disp_w = nw;
                            disp_h = nh;
                            let expanded_spec = make_spec(disp_w, disp_h);
                            if let Ok(rebuilt) = vector_text::build_vector_text_ops(
                                doc,
                                &expanded_spec,
                                &mut f_seq,
                                &mut g_seq,
                            ) {
                                vec_out = rebuilt;
                            }
                        }
                    }
                    let mut font_map = Dictionary::new();
                    font_map.set(
                        vec_out.font_res_name.as_bytes().to_vec(),
                        Object::Reference(vec_out.font_id),
                    );
                    let mut resources = Dictionary::new();
                    resources.set("Font", Object::Dictionary(font_map));
                    if let Some((gs_name, gs_obj)) = vec_out.gs_id {
                        let mut gs_map = Dictionary::new();
                        gs_map.set(gs_name.as_bytes().to_vec(), Object::Reference(gs_obj));
                        resources.set("ExtGState", Object::Dictionary(gs_map));
                    }
                    add_rotated_form_xobject(
                        doc,
                        disp_w,
                        disp_h,
                        rot_deg,
                        resources,
                        vec_out.ops.into_bytes(),
                    )
                } else if let Some(ref b64) = ann.stamp_png_base64
                    && !b64.trim().is_empty()
                {
                    build_png_stamp_ap(doc, b64, disp_w, disp_h, rot_deg, opacity)?
                } else {
                    build_helvetica_freetext_ap(doc, text, disp_w, disp_h, rot_deg, font_size, rgb, opacity)
                }
            } else if let Some(ref b64) = ann.stamp_png_base64
                && !b64.trim().is_empty()
            {
                build_png_stamp_ap(doc, b64, disp_w, disp_h, rot_deg, opacity)?
            } else {
                build_helvetica_freetext_ap(
                    doc,
                    ann.text.as_deref().unwrap_or(""),
                    disp_w,
                    disp_h,
                    rot_deg,
                    font_size,
                    rgb,
                    opacity,
                )
            };
            annot.set("Rect", rect_array(rect));
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Image => {
            let Some(ref b64) = ann.stamp_png_base64 else {
                return Ok(());
            };
            if b64.trim().is_empty() {
                return Ok(());
            }
            let norm = ann.rect.unwrap_or([0.2, 0.2, 0.25, 0.15]);
            let rect = display_norm_rect_to_pdf(norm, page_box, rot_deg);
            let (disp_w, disp_h) = display_size_for_pdf_rect(rect, rot_deg);
            annot.set("Subtype", Object::Name(b"Stamp".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set("Name", Object::Name(b"Draft".to_vec()));
            let ap_id = build_png_stamp_ap(doc, b64, disp_w, disp_h, rot_deg, opacity)?;
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Redact => {
            // Permanent redactions are burned directly into the page content stream above.
            return Ok(());
        }
    }

    let annot_id = doc.add_object(Object::Dictionary(annot));
    append_page_annot(doc, page_id, annot_id)
}

fn resolve_form_attr<'a>(
    doc: &'a Document,
    dict: &'a Dictionary,
    key: &[u8],
) -> Option<&'a Object> {
    let mut cur = dict;
    for _ in 0..8 {
        if let Ok(obj) = cur.get(key) {
            return Some(obj);
        }
        let parent_ref = cur.get(b"Parent").ok()?.as_reference().ok()?;
        cur = doc.get_dictionary(parent_ref).ok()?;
    }
    None
}

fn detect_form_widget_on_state(doc: &Document, dict: &Dictionary) -> String {
    let ap_dict = match dict.get(b"AP").ok() {
        Some(Object::Dictionary(d)) => Some(d),
        Some(Object::Reference(r)) => doc.get_dictionary(*r).ok(),
        _ => None,
    };
    if let Some(ap) = ap_dict {
        let n_dict = match ap.get(b"N").ok() {
            Some(Object::Dictionary(d)) => Some(d),
            Some(Object::Reference(r)) => doc.get_dictionary(*r).ok(),
            _ => None,
        };
        if let Some(nd) = n_dict {
            for (k, _) in nd {
                let name = String::from_utf8_lossy(k);
                if name != "Off" {
                    return name.into_owned();
                }
            }
        }
    }
    "Yes".to_owned()
}

fn parse_form_da_font_size(da: &str) -> f64 {
    let tokens: Vec<&str> = da.split_whitespace().collect();
    for win in tokens.windows(2) {
        if win[1] == "Tf"
            && let Ok(sz) = win[0].parse::<f64>()
            && sz > 1.0
        {
            return sz.clamp(6.0, 48.0);
        }
    }
    11.0
}

fn build_checkbox_ap_xobject(
    doc: &mut Document,
    disp_w: f64,
    disp_h: f64,
    rot_deg: i64,
    checked: bool,
) -> ObjectId {
    let lw = (disp_w.min(disp_h) * 0.08).clamp(0.8, 2.2);
    let mut stream = format!(
        "q 1 1 1 rg 0 0 {disp_w:.3} {disp_h:.3} re f 0.25 0.30 0.38 RG {lw:.3} w {:.3} {:.3} {:.3} {:.3} re S ",
        lw * 0.5,
        lw * 0.5,
        (disp_w - lw).max(1.0),
        (disp_h - lw).max(1.0)
    );
    if checked {
        let cw = (disp_w.min(disp_h) * 0.14).clamp(1.2, 3.2);
        stream.push_str(&format!(
            "0.07 0.32 0.72 RG {cw:.3} w 1 J 1 j {:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l S ",
            disp_w * 0.20,
            disp_h * 0.48,
            disp_w * 0.42,
            disp_h * 0.24,
            disp_w * 0.80,
            disp_h * 0.76
        ));
    }
    stream.push_str("Q\n");
    add_rotated_form_xobject(doc, disp_w, disp_h, rot_deg, Dictionary::new(), stream.into_bytes())
}

fn build_radio_ap_xobject(
    doc: &mut Document,
    disp_w: f64,
    disp_h: f64,
    rot_deg: i64,
    selected: bool,
) -> ObjectId {
    let cx = disp_w * 0.5;
    let cy = disp_h * 0.5;
    let r = (disp_w.min(disp_h) * 0.44).max(2.0);
    let k = 0.552_284_75;
    let lw = (r * 0.16).clamp(0.8, 2.0);
    let mut stream = format!(
        "q 1 1 1 rg 0.25 0.30 0.38 RG {lw:.3} w \
         {:.3} {:.3} m \
         {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
         {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
         {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
         {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c B ",
        cx + r,
        cy,
        cx + r,
        cy + r * k,
        cx + r * k,
        cy + r,
        cx,
        cy + r,
        cx - r * k,
        cy + r,
        cx - r,
        cy + r * k,
        cx - r,
        cy,
        cx - r,
        cy - r * k,
        cx - r * k,
        cy - r,
        cx,
        cy - r,
        cx + r * k,
        cy - r,
        cx + r,
        cy - r * k,
        cx + r,
        cy,
    );
    if selected {
        let ir = r * 0.52;
        stream.push_str(&format!(
            "0.07 0.32 0.72 rg \
             {:.3} {:.3} m \
             {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
             {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
             {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
             {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c f ",
            cx + ir,
            cy,
            cx + ir,
            cy + ir * k,
            cx + ir * k,
            cy + ir,
            cx,
            cy + ir,
            cx - ir * k,
            cy + ir,
            cx - ir,
            cy + ir * k,
            cx - ir,
            cy,
            cx - ir,
            cy - ir * k,
            cx - ir * k,
            cy - ir,
            cx,
            cy - ir,
            cx + ir * k,
            cy - ir,
            cx + ir,
            cy - ir * k,
            cx + ir,
            cy,
        ));
    }
    stream.push_str("Q\n");
    add_rotated_form_xobject(doc, disp_w, disp_h, rot_deg, Dictionary::new(), stream.into_bytes())
}

fn apply_form_field_updates(
    doc: &mut Document,
    page_ids: &[ObjectId],
    updates: &[PdfFormFieldUpdate],
    flatten_forms: bool,
) -> Result<(), String> {
    let mut f_seq: usize = 0;
    let mut g_seq: usize = 0;

    for u in updates {
        let Some(&page_id) = page_ids.get(u.page_index) else {
            continue;
        };
        let rot_deg = page_rotate_deg(doc, page_id);
        let annot_refs: Vec<ObjectId> = match doc
            .get_dictionary(page_id)
            .ok()
            .and_then(|d| d.get(b"Annots").ok())
        {
            Some(Object::Array(arr)) => arr.iter().filter_map(|o| o.as_reference().ok()).collect(),
            Some(Object::Reference(r)) => doc
                .get_object(*r)
                .ok()
                .and_then(|o| o.as_array().ok())
                .map(|arr| arr.iter().filter_map(|o| o.as_reference().ok()).collect())
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let Some(&widget_id) = annot_refs.get(u.annot_index) else {
            continue;
        };
        let Ok(widget_dict_cloned) = doc.get_dictionary(widget_id).cloned() else {
            continue;
        };
        if !widget_dict_cloned.has(b"F")
            && let Ok(wd) = doc.get_dictionary_mut(widget_id)
        {
            wd.set("F", Object::Integer(4));
        }
        let Some(ft_name) = resolve_form_attr(doc, &widget_dict_cloned, b"FT")
            .and_then(|o| o.as_name().ok())
            .map(|n| String::from_utf8_lossy(n).into_owned())
        else {
            continue;
        };
        let ff = resolve_form_attr(doc, &widget_dict_cloned, b"Ff")
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0);
        let parent_id = widget_dict_cloned
            .get(b"Parent")
            .ok()
            .and_then(|o| o.as_reference().ok());
        let rect = widget_dict_cloned
            .get(b"Rect")
            .ok()
            .and_then(|o| o.as_array().ok())
            .filter(|a| a.len() == 4)
            .and_then(|a| Some([obj_as_f64(&a[0])?, obj_as_f64(&a[1])?, obj_as_f64(&a[2])?, obj_as_f64(&a[3])?]))
            .unwrap_or([0.0, 0.0, 120.0, 20.0]);
        let (disp_w, disp_h) = display_size_for_pdf_rect(rect, rot_deg);

        match ft_name.as_str() {
            "Tx" | "Ch" => {
                let multiline = ft_name == "Tx" && (ff & (1 << 12)) != 0;
                let da_fs = resolve_form_attr(doc, &widget_dict_cloned, b"DA")
                    .and_then(|o| match o {
                        Object::String(b, _) => Some(String::from_utf8_lossy(b).into_owned()),
                        _ => None,
                    })
                    .as_deref()
                    .map_or(11.0, parse_form_da_font_size);
                let align = match resolve_form_attr(doc, &widget_dict_cloned, b"Q")
                    .and_then(|o| o.as_i64().ok())
                    .unwrap_or(0)
                {
                    1 => "center",
                    2 => "right",
                    _ => "left",
                };
                let font_size = if multiline {
                    da_fs.clamp(7.0, 24.0)
                } else {
                    da_fs.min((disp_h * 0.72).max(6.0)).clamp(6.0, 24.0)
                };

                let encoded_v = encode_pdf_utf16be(&u.value);
                if let Ok(wd) = doc.get_dictionary_mut(widget_id) {
                    wd.set("V", encoded_v.clone());
                }
                if let Some(pid) = parent_id
                    && let Ok(pd) = doc.get_dictionary_mut(pid)
                {
                    pd.set("V", encoded_v);
                }

                let ap_id = if !u.value.trim().is_empty() {
                    let spec = vector_text::VectorTextSpec {
                        text: &u.value,
                        font_family: "Segoe UI",
                        orig_font_name: None,
                        font_size_pt: font_size,
                        bold: false,
                        italic: false,
                        underline: false,
                        strikethrough: false,
                        color_rgb: [0.07, 0.09, 0.15],
                        fill_rgb: None,
                        border_rgb: None,
                        border_width_pt: 0.0,
                        opacity: 1.0,
                        align,
                        direction: "auto",
                        line_height: 1.25,
                        target_rect: [2.0, 1.0, (disp_w - 2.0).max(4.0), (disp_h - 1.0).max(4.0)],
                        page_box: [0.0, 0.0, disp_w, disp_h],
                        exact_anchor: None,
                    };
                    if let Ok(vec_out) =
                        vector_text::build_vector_text_ops(doc, &spec, &mut f_seq, &mut g_seq)
                    {
                        let mut font_map = Dictionary::new();
                        font_map.set(
                            vec_out.font_res_name.as_bytes().to_vec(),
                            Object::Reference(vec_out.font_id),
                        );
                        let mut resources = Dictionary::new();
                        resources.set("Font", Object::Dictionary(font_map));
                        if let Some((gs_name, gs_obj)) = vec_out.gs_id {
                            let mut gs_map = Dictionary::new();
                            gs_map.set(gs_name.as_bytes().to_vec(), Object::Reference(gs_obj));
                            resources.set("ExtGState", Object::Dictionary(gs_map));
                        }
                        add_rotated_form_xobject(
                            doc,
                            disp_w,
                            disp_h,
                            rot_deg,
                            resources,
                            vec_out.ops.into_bytes(),
                        )
                    } else {
                        build_helvetica_freetext_ap(
                            doc,
                            &u.value,
                            disp_w,
                            disp_h,
                            rot_deg,
                            font_size,
                            [0.07, 0.09, 0.15],
                            1.0,
                        )
                    }
                } else {
                    add_rotated_form_xobject(
                        doc,
                        disp_w,
                        disp_h,
                        rot_deg,
                        Dictionary::new(),
                        b"q Q\n".to_vec(),
                    )
                };
                if let Ok(wd) = doc.get_dictionary_mut(widget_id) {
                    wd.set("AP", build_ap_dict(ap_id));
                }
            }
            "Btn" => {
                let is_radio = (ff & (1 << 15)) != 0;
                let on_state = detect_form_widget_on_state(doc, &widget_dict_cloned);
                if is_radio {
                    let selected_name = u.value.trim();
                    let is_this_selected =
                        !selected_name.is_empty() && selected_name == on_state;
                    let v_name = if selected_name.is_empty() {
                        b"Off".to_vec()
                    } else {
                        selected_name.as_bytes().to_vec()
                    };
                    if let Some(pid) = parent_id
                        && let Ok(pd) = doc.get_dictionary_mut(pid)
                    {
                        pd.set("V", Object::Name(v_name.clone()));
                    } else if let Ok(wd) = doc.get_dictionary_mut(widget_id) {
                        wd.set("V", Object::Name(v_name));
                    }
                    let on_ap = build_radio_ap_xobject(doc, disp_w, disp_h, rot_deg, true);
                    let off_ap = build_radio_ap_xobject(doc, disp_w, disp_h, rot_deg, false);
                    let mut n_dict = Dictionary::new();
                    n_dict.set(on_state.as_bytes().to_vec(), Object::Reference(on_ap));
                    n_dict.set("Off", Object::Reference(off_ap));
                    let mut ap_dict = Dictionary::new();
                    ap_dict.set("N", Object::Dictionary(n_dict));
                    if let Ok(wd) = doc.get_dictionary_mut(widget_id) {
                        wd.set(
                            "AS",
                            Object::Name(if is_this_selected {
                                on_state.as_bytes().to_vec()
                            } else {
                                b"Off".to_vec()
                            }),
                        );
                        wd.set("AP", Object::Dictionary(ap_dict));
                    }
                } else {
                    let is_checked = matches!(u.value.as_str(), "true" | "1")
                        || (!u.value.is_empty() && u.value == on_state);
                    let state_bytes = if is_checked {
                        on_state.as_bytes().to_vec()
                    } else {
                        b"Off".to_vec()
                    };
                    let on_ap = build_checkbox_ap_xobject(doc, disp_w, disp_h, rot_deg, true);
                    let off_ap = build_checkbox_ap_xobject(doc, disp_w, disp_h, rot_deg, false);
                    let mut n_dict = Dictionary::new();
                    n_dict.set(on_state.as_bytes().to_vec(), Object::Reference(on_ap));
                    n_dict.set("Off", Object::Reference(off_ap));
                    let mut ap_dict = Dictionary::new();
                    ap_dict.set("N", Object::Dictionary(n_dict));
                    if let Ok(wd) = doc.get_dictionary_mut(widget_id) {
                        wd.set("V", Object::Name(state_bytes.clone()));
                        wd.set("AS", Object::Name(state_bytes));
                        wd.set("AP", Object::Dictionary(ap_dict));
                    }
                }
            }
            _ => {}
        }
    }

    // Clear /NeedAppearances so viewers render our crisp vector /AP /N streams directly.
    if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
        let acro_ref = doc
            .get_dictionary(cat_id)
            .ok()
            .and_then(|c| c.get(b"AcroForm").ok())
            .and_then(|o| o.as_reference().ok());
        if let Some(af_id) = acro_ref {
            if let Ok(af) = doc.get_dictionary_mut(af_id) {
                af.set("NeedAppearances", Object::Boolean(false));
            }
        } else if let Ok(cat) = doc.get_dictionary_mut(cat_id)
            && let Ok(Object::Dictionary(af)) = cat.get_mut(b"AcroForm")
        {
            af.set("NeedAppearances", Object::Boolean(false));
        }
    }

    if flatten_forms {
        let mut flat_seq: usize = 0;
        for &page_id in page_ids {
            let annot_items: Vec<Object> = match doc
                .get_dictionary(page_id)
                .ok()
                .and_then(|d| d.get(b"Annots").ok())
            {
                Some(Object::Array(arr)) => arr.clone(),
                Some(Object::Reference(r)) => doc
                    .get_object(*r)
                    .ok()
                    .and_then(|o| o.as_array().ok().cloned())
                    .unwrap_or_default(),
                _ => continue,
            };
            let mut widget_indices: Vec<usize> = Vec::new();
            let mut overlay = String::new();

            for (idx, item) in annot_items.iter().enumerate() {
                let dict = match item {
                    Object::Reference(r) => match doc.get_dictionary(*r) {
                        Ok(d) => d.clone(),
                        Err(_) => continue,
                    },
                    Object::Dictionary(d) => d.clone(),
                    _ => continue,
                };
                let is_widget = dict
                    .get(b"Subtype")
                    .ok()
                    .and_then(|o| o.as_name().ok())
                    .is_some_and(|n| n == b"Widget");
                if !is_widget {
                    continue;
                }
                widget_indices.push(idx);

                let Some(rect) = dict
                    .get(b"Rect")
                    .ok()
                    .and_then(|o| o.as_array().ok())
                    .filter(|a| a.len() == 4)
                    .and_then(|a| {
                        Some([obj_as_f64(&a[0])?, obj_as_f64(&a[1])?, obj_as_f64(&a[2])?, obj_as_f64(&a[3])?])
                    })
                else {
                    continue;
                };

                // Resolve active /AP /N stream ObjectId (either direct stream or subdict[AS]).
                let ap_stream_id: Option<ObjectId> = (|| {
                    let ap_dict = match dict.get(b"AP").ok()? {
                        Object::Dictionary(d) => d.clone(),
                        Object::Reference(r) => doc.get_dictionary(*r).ok()?.clone(),
                        _ => return None,
                    };
                    match ap_dict.get(b"N").ok()? {
                        Object::Reference(r) => match doc.get_object(*r).ok()? {
                            Object::Stream(_) => Some(*r),
                            Object::Dictionary(nd) => {
                                let state = dict
                                    .get(b"AS")
                                    .ok()
                                    .and_then(|o| o.as_name().ok())
                                    .unwrap_or(b"Off");
                                nd.get(state).ok()?.as_reference().ok()
                            }
                            _ => None,
                        },
                        Object::Dictionary(nd) => {
                            let state = dict
                                .get(b"AS")
                                .ok()
                                .and_then(|o| o.as_name().ok())
                                .unwrap_or(b"Off");
                            nd.get(state).ok()?.as_reference().ok()
                        }
                        _ => None,
                    }
                })();

                if let Some(xobj_id) = ap_stream_id {
                    let bbox = doc
                        .get_object(xobj_id)
                        .ok()
                        .and_then(|o| match o {
                            Object::Stream(s) => s.dict.get(b"BBox").ok(),
                            _ => None,
                        })
                        .and_then(|o| o.as_array().ok())
                        .filter(|a| a.len() == 4)
                        .and_then(|a| {
                            Some([
                                obj_as_f64(&a[0])?,
                                obj_as_f64(&a[1])?,
                                obj_as_f64(&a[2])?,
                                obj_as_f64(&a[3])?,
                            ])
                        })
                        .unwrap_or([0.0, 0.0, (rect[2] - rect[0]).max(1.0), (rect[3] - rect[1]).max(1.0)]);

                    let bw = (bbox[2] - bbox[0]).abs().max(1.0);
                    let bh = (bbox[3] - bbox[1]).abs().max(1.0);
                    let rw = (rect[2] - rect[0]).abs().max(1.0);
                    let rh = (rect[3] - rect[1]).abs().max(1.0);
                    // Account for /Matrix if rotated, otherwise map bbox directly to widget rect.
                    let has_matrix = doc
                        .get_object(xobj_id)
                        .ok()
                        .is_some_and(|o| matches!(o, Object::Stream(s) if s.dict.has(b"Matrix")));
                    let (sx, sy) = if has_matrix {
                        (1.0, 1.0)
                    } else {
                        (rw / bw, rh / bh)
                    };
                    let tx = rect[0] - bbox[0] * sx;
                    let ty = rect[1] - bbox[1] * sy;

                    flat_seq += 1;
                    let xname = format!("PinFlatF{flat_seq}");
                    insert_page_resource(doc, page_id, b"XObject", &xname, xobj_id)?;
                    overlay.push_str(&format!(
                        "q {sx:.5} 0 0 {sy:.5} {tx:.3} {ty:.3} cm /{xname} Do Q\n"
                    ));
                }
            }

            if !overlay.is_empty() {
                append_page_content_overlay(doc, page_id, overlay.into_bytes())?;
            }
            if !widget_indices.is_empty() {
                widget_indices.reverse();
                remove_page_annots_by_indices(doc, page_id, &widget_indices);
            }
        }

        // Clear /AcroForm /Fields array in Catalog.
        if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(|o| o.as_reference()) {
            let acro_ref = doc
                .get_dictionary(cat_id)
                .ok()
                .and_then(|c| c.get(b"AcroForm").ok())
                .and_then(|o| o.as_reference().ok());
            if let Some(af_id) = acro_ref {
                if let Ok(af) = doc.get_dictionary_mut(af_id) {
                    af.set("Fields", Object::Array(Vec::new()));
                }
            } else if let Ok(cat) = doc.get_dictionary_mut(cat_id)
                && let Ok(Object::Dictionary(af)) = cat.get_mut(b"AcroForm")
            {
                af.set("Fields", Object::Array(Vec::new()));
            }
        }
    }

    Ok(())
}

fn embed_rgba_png_xobject(doc: &mut Document, b64: &str) -> Result<ObjectId, String> {
    let png_bytes = decode_base64_str(b64)?;
    let img = image::load_from_memory(&png_bytes)
        .map_err(|err| format!("Failed decoding stamp image: {err}"))?
        .to_rgba8();
    let img_w = img.width();
    let img_h = img.height();
    if img_w == 0 || img_h == 0 {
        return Err("Stamp image has zero dimensions".to_owned());
    }

    let pixel_count = usize::try_from(img_w)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(img_h).unwrap_or(0));
    let mut rgb_bytes = Vec::with_capacity(pixel_count.saturating_mul(3));
    let mut alpha_bytes = Vec::with_capacity(pixel_count);
    for px in img.pixels() {
        rgb_bytes.push(px[0]);
        rgb_bytes.push(px[1]);
        rgb_bytes.push(px[2]);
        alpha_bytes.push(px[3]);
    }

    let mut smask_dict = Dictionary::new();
    smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
    smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    smask_dict.set("Width", Object::Integer(i64::from(img_w)));
    smask_dict.set("Height", Object::Integer(i64::from(img_h)));
    smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
    smask_dict.set("BitsPerComponent", Object::Integer(8));
    let mut smask_stream = Stream::new(smask_dict, alpha_bytes);
    let _ = smask_stream.compress();
    let smask_id = doc.add_object(Object::Stream(smask_stream));

    let mut img_dict = Dictionary::new();
    img_dict.set("Type", Object::Name(b"XObject".to_vec()));
    img_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    img_dict.set("Width", Object::Integer(i64::from(img_w)));
    img_dict.set("Height", Object::Integer(i64::from(img_h)));
    img_dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    img_dict.set("BitsPerComponent", Object::Integer(8));
    img_dict.set("SMask", Object::Reference(smask_id));
    let mut img_stream = Stream::new(img_dict, rgb_bytes);
    let _ = img_stream.compress();
    Ok(doc.add_object(Object::Stream(img_stream)))
}

fn build_png_stamp_ap(
    doc: &mut Document,
    b64: &str,
    w: f64,
    h: f64,
    rot_deg: i64,
    opacity: f32,
) -> Result<ObjectId, String> {
    let img_id = embed_rgba_png_xobject(doc, b64)?;
    let mut xobj_map = Dictionary::new();
    xobj_map.set("Im1", Object::Reference(img_id));
    let mut resources = build_ext_gstate_resources(opacity, None);
    resources.set("XObject", Object::Dictionary(xobj_map));

    let stream = format!("q /GS1 gs {w:.3} 0 0 {h:.3} 0 0 cm /Im1 Do Q\n");
    Ok(add_rotated_form_xobject(
        doc,
        w,
        h,
        rot_deg,
        resources,
        stream.into_bytes(),
    ))
}

#[allow(clippy::too_many_arguments)]
fn build_helvetica_freetext_ap(
    doc: &mut Document,
    text: &str,
    w: f64,
    h: f64,
    rot_deg: i64,
    font_size: f64,
    rgb: [f32; 3],
    opacity: f32,
) -> ObjectId {
    let mut font_dict = Dictionary::new();
    font_dict.set("Type", Object::Name(b"Font".to_vec()));
    font_dict.set("Subtype", Object::Name(b"Type1".to_vec()));
    font_dict.set("BaseFont", Object::Name(b"Helvetica".to_vec()));
    let font_id = doc.add_object(Object::Dictionary(font_dict));

    let mut font_map = Dictionary::new();
    font_map.set("F1", Object::Reference(font_id));
    let mut resources = build_ext_gstate_resources(opacity, None);
    resources.set("Font", Object::Dictionary(font_map));

    let escaped = escape_pdf_ascii(text);
    let baseline_y = (h - font_size).max(2.0);
    let stream = format!(
        "q /GS1 gs BT /F1 {font_size:.2} Tf {:.4} {:.4} {:.4} rg 2 {baseline_y:.2} Td ({escaped}) Tj ET Q\n",
        rgb[0], rgb[1], rgb[2]
    );
    add_rotated_form_xobject(doc, w, h, rot_deg, resources, stream.into_bytes())
}

fn append_page_annot(
    doc: &mut Document,
    page_id: ObjectId,
    annot_id: ObjectId,
) -> Result<(), String> {
    let existing_ref = doc
        .get_dictionary(page_id)
        .ok()
        .and_then(|d| d.get(b"Annots").ok())
        .and_then(|o| o.as_reference().ok());

    if let Some(arr_ref) = existing_ref
        && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_ref)
    {
        arr.push(Object::Reference(annot_id));
        return Ok(());
    }

    let page_dict = doc
        .get_dictionary_mut(page_id)
        .map_err(|err| format!("Failed accessing page dictionary for /Annots: {err}"))?;
    match page_dict.get_mut(b"Annots") {
        Ok(Object::Array(arr)) => {
            arr.push(Object::Reference(annot_id));
        }
        _ => {
            page_dict.set("Annots", Object::Array(vec![Object::Reference(annot_id)]));
        }
    }
    Ok(())
}

/// Pure-Rust base64 decoder supporting optional `data:...;base64,` prefix and ASCII whitespace.
fn decode_base64_str(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim();
    let payload = trimmed
        .find("base64,")
        .map_or(trimmed, |idx| &trimmed[idx + 7..]);

    let mut out = Vec::with_capacity((payload.len() * 3) / 4);
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad = 0usize;

    for b in payload.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => return Err(format!("Invalid base64 byte: 0x{b:02x}")),
        };
        quad[qlen] = val;
        qlen += 1;
        if qlen == 4 {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            if pad < 2 {
                out.push((quad[1] << 4) | (quad[2] >> 2));
            }
            if pad == 0 {
                out.push((quad[2] << 6) | quad[3]);
            }
            qlen = 0;
            pad = 0;
        }
    }
    if qlen != 0 {
        return Err("Truncated base64 input".to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc_core::FileFingerprint;
    use pack_sdk::PdfPoint;
    use std::path::PathBuf;

    fn make_temp_dir(label: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!(
            "pinpane_pack_pdf_{label}_{}",
            std::process::id()
        ));
        if dir.exists() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn create_sample_pdf(
        path: &PathBuf,
        page_count: usize,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let mut kids = Vec::with_capacity(page_count);

        for idx in 0..page_count {
            let content_stream = Stream::new(
                Dictionary::new(),
                format!("q 0 0 0 rg 10 10 50 50 re f Q % page {idx}").into_bytes(),
            );
            let content_id = doc.add_object(Object::Stream(content_stream));
            let mut page = Dictionary::new();
            page.set("Type", Object::Name(b"Page".to_vec()));
            page.set("Parent", Object::Reference(pages_id));
            page.set(
                "MediaBox",
                Object::Array(vec![
                    Object::Integer(0),
                    Object::Integer(0),
                    Object::Integer(612),
                    Object::Integer(792),
                ]),
            );
            page.set("Contents", Object::Reference(content_id));
            page.set("Resources", Object::Dictionary(Dictionary::new()));
            let page_id = doc.add_object(Object::Dictionary(page));
            kids.push(Object::Reference(page_id));
        }

        let mut pages = Dictionary::new();
        pages.set("Type", Object::Name(b"Pages".to_vec()));
        pages.set("Kids", Object::Array(kids));
        pages.set(
            "Count",
            Object::Integer(i64::try_from(page_count).unwrap_or(0)),
        );
        doc.objects.insert(pages_id, Object::Dictionary(pages));

        let mut catalog = Dictionary::new();
        catalog.set("Type", Object::Name(b"Catalog".to_vec()));
        catalog.set("Pages", Object::Reference(pages_id));
        let catalog_id = doc.add_object(Object::Dictionary(catalog));
        doc.trailer.set("Root", Object::Reference(catalog_id));

        let mut bytes = Vec::new();
        doc.save_to(&mut bytes)?;
        fs::write(path, bytes)?;
        Ok(())
    }

    fn encode_base64_for_test(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            out.push(char::from(TABLE[usize::from(b0 >> 2)]));
            out.push(char::from(
                TABLE[usize::from(((b0 & 0x03) << 4) | (b1 >> 4))],
            ));
            if chunk.len() > 1 {
                out.push(char::from(
                    TABLE[usize::from(((b1 & 0x0F) << 2) | (b2 >> 6))],
                ));
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(char::from(TABLE[usize::from(b2 & 0x3F)]));
            } else {
                out.push('=');
            }
        }
        out
    }

    #[test]
    fn rotate_delete_reorder_and_reload_pdf() -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("page_ops")?;
        let src = dir.join("three.pdf");
        let dst = dir.join("out.pdf");
        create_sample_pdf(&src, 3)?;

        let plan = PdfEditPlan {
            source_path: src.clone(),
            target_path: dst.clone(),
            page_ops: vec![
                PdfPageOp::Rotate {
                    page_index: 0,
                    delta_deg: 90,
                },
                PdfPageOp::Rotate {
                    page_index: 2,
                    delta_deg: -90,
                },
                PdfPageOp::Delete { page_index: 1 },
                PdfPageOp::Reorder { order: vec![1, 0] },
            ],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };

        let res = apply_pdf_edits(&plan)?;
        assert_eq!(res.status, PdfApplyStatus::Saved);
        assert_eq!(res.page_count, Some(2));

        let reloaded = Document::load(&dst)?;
        let pages = ordered_page_ids(&reloaded);
        assert_eq!(pages.len(), 2);
        // After deleting index 1, old page 2 (270 deg) moved to index 0; old page 0 (90 deg) moved to index 1.
        let r0 = reloaded
            .get_dictionary(pages[0])?
            .get(b"Rotate")?
            .as_i64()?;
        let r1 = reloaded
            .get_dictionary(pages[1])?
            .get(b"Rotate")?
            .as_i64()?;
        assert_eq!(r0, 270);
        assert_eq!(r1, 90);

        // Deleting last remaining page must fail cleanly.
        let single = dir.join("single.pdf");
        create_sample_pdf(&single, 1)?;
        let del_last = PdfEditPlan {
            source_path: single.clone(),
            target_path: single,
            page_ops: vec![PdfPageOp::Delete { page_index: 0 }],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };
        assert!(apply_pdf_edits(&del_last).is_err());

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn merge_two_pdfs_at_index_and_end() -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("merge")?;
        let base = dir.join("base.pdf");
        let extra = dir.join("extra.pdf");
        let dst = dir.join("merged.pdf");
        create_sample_pdf(&base, 2)?;
        create_sample_pdf(&extra, 2)?;

        let plan = PdfEditPlan {
            source_path: base,
            target_path: dst.clone(),
            page_ops: vec![
                PdfPageOp::MergeFile {
                    source_path: extra.clone(),
                    insert_at: Some(1),
                },
                PdfPageOp::MergeFile {
                    source_path: extra,
                    insert_at: None,
                },
            ],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };

        let res = apply_pdf_edits(&plan)?;
        assert_eq!(res.status, PdfApplyStatus::Saved);
        assert_eq!(res.page_count, Some(6));

        let reloaded = Document::load(&dst)?;
        assert_eq!(reloaded.get_pages().len(), 6);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    fn empty_ann(id: &str, kind: PdfAnnotationKind, color: &str) -> PdfAnnotation {
        PdfAnnotation {
            id: id.to_owned(),
            page_index: 0,
            orig_page_index: Some(0),
            kind,
            color: color.to_owned(),
            opacity: 1.0,
            stroke_width: 2.0,
            rect: None,
            points: Vec::new(),
            text: None,
            font_size: None,
            stamp_png_base64: None,
            fill_color: None,
            border_color: None,
            font_family: None,
            bold: None,
            italic: None,
            underline: None,
            strikethrough: None,
            align: None,
            direction: None,
            line_height: None,
            arrow_end: None,
        }
    }

    #[test]
    fn annotations_highlight_rect_ink_note_and_freetext_png_stamp()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("annots")?;
        let src = dir.join("doc.pdf");
        let dst = dir.join("annotated.pdf");
        create_sample_pdf(&src, 1)?;

        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 200, 180]));
        let mut png_cursor = io::Cursor::new(Vec::new());
        img.write_to(&mut png_cursor, image::ImageFormat::Png)?;
        let stamp_b64 = format!(
            "data:image/png;base64,{}",
            encode_base64_for_test(&png_cursor.into_inner())
        );

        let mut hl = empty_ann("hl-1", PdfAnnotationKind::Highlight, "#fde047");
        hl.opacity = 0.35;
        hl.rect = Some([0.1, 0.1, 0.4, 0.05]);

        let mut sq = empty_ann("sq-1", PdfAnnotationKind::Rect, "#ef4444");
        sq.stroke_width = 2.5;
        sq.rect = Some([0.2, 0.25, 0.3, 0.15]);
        sq.fill_color = Some("#fee2e2".to_owned());

        let mut ink = empty_ann("ink-1", PdfAnnotationKind::Ink, "#3b82f6");
        ink.stroke_width = 3.0;
        ink.points = vec![
            PdfPoint { x: 0.1, y: 0.5 },
            PdfPoint { x: 0.2, y: 0.55 },
            PdfPoint { x: 0.35, y: 0.52 },
        ];

        let mut note = empty_ann("note-1", PdfAnnotationKind::Note, "#f59e0b");
        note.stroke_width = 1.0;
        note.rect = Some([0.7, 0.2, 0.04, 0.04]);
        note.text = Some("ملاحظة مهمة".to_owned());

        let mut ft = empty_ann("ft-1", PdfAnnotationKind::FreeText, "#111827");
        ft.stroke_width = 1.0;
        ft.rect = Some([0.15, 0.7, 0.35, 0.08]);
        ft.text = Some("عنوان عربي".to_owned());
        ft.font_size = Some(16.0);
        ft.stamp_png_base64 = Some(stamp_b64.clone());

        let mut ft_ascii = empty_ann("ft-ascii", PdfAnnotationKind::FreeText, "#111827");
        ft_ascii.stroke_width = 1.0;
        ft_ascii.rect = Some([0.15, 0.82, 0.35, 0.06]);
        ft_ascii.text = Some("ASCII fallback".to_owned());
        ft_ascii.font_size = Some(12.0);

        let mut ul = empty_ann("ul-1", PdfAnnotationKind::Underline, "#2563eb");
        ul.rect = Some([0.1, 0.3, 0.3, 0.03]);

        let mut so = empty_ann("so-1", PdfAnnotationKind::StrikeOut, "#dc2626");
        so.rect = Some([0.1, 0.35, 0.3, 0.03]);

        let mut el = empty_ann("el-1", PdfAnnotationKind::Ellipse, "#10b981");
        el.rect = Some([0.55, 0.4, 0.2, 0.12]);
        el.fill_color = Some("#d1fae5".to_owned());

        let mut arrow = empty_ann("arr-1", PdfAnnotationKind::Line, "#7c3aed");
        arrow.points = vec![PdfPoint { x: 0.1, y: 0.6 }, PdfPoint { x: 0.4, y: 0.65 }];
        arrow.arrow_end = Some(true);

        let mut pic = empty_ann("img-1", PdfAnnotationKind::Image, "#000000");
        pic.rect = Some([0.6, 0.6, 0.2, 0.12]);
        pic.stamp_png_base64 = Some(stamp_b64.clone());

        let mut redact = empty_ann("red-1", PdfAnnotationKind::Redact, "#000000");
        redact.rect = Some([0.1, 0.9, 0.3, 0.04]);

        let plan = PdfEditPlan {
            source_path: src,
            target_path: dst.clone(),
            page_ops: Vec::new(),
            annotations: vec![hl, sq, ink, note, ft, ft_ascii, ul, so, el, arrow, pic, redact],
            remove_annot_indices: Vec::new(),
            text_replacements: vec![PdfTextReplacement {
                id: "rep-1".to_owned(),
                page_index: 0,
                orig_page_index: 0,
                orig_rect: [0.1, 0.05, 0.4, 0.04],
                new_rect: [0.1, 0.05, 0.45, 0.045],
                remove_object_indices: Vec::new(),
                paint_cover: true,
                cover_color: "#ffffff".to_owned(),
                new_text: "النص الجديد Edited".to_owned(),
                rendered_png_base64: Some(stamp_b64),
                font_size_pt: Some(14.0),
                orig_pdf_rect: None,
                baseline_y_pt: None,
                origin_x_pt: None,
                right_x_pt: None,
                orig_font_name: None,
                font_family: Some("Segoe UI".to_owned()),
                bold: Some(true),
                italic: Some(false),
                underline: Some(false),
                strikethrough: Some(false),
                color: Some("#111827".to_owned()),
                fill_color: None,
                align: Some("right".to_owned()),
                direction: Some("rtl".to_owned()),
                line_height: Some(1.25),
                opacity: Some(1.0),
                moved_or_resized: Some(false),
            }],
            ocr_text_layers: vec![PdfSearchableOcrLine {
                page_index: 0,
                rect: [0.1, 0.45, 0.5, 0.04],
                text: "سطر OCR searchable".to_owned(),
                font_size_pt: 12.0,
            }],
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };

        let res = apply_pdf_edits(&plan)?;
        assert_eq!(res.status, PdfApplyStatus::Saved);
        assert_eq!(res.page_count, Some(1));

        let reloaded = Document::load(&dst)?;
        let pages = ordered_page_ids(&reloaded);
        let page_dict = reloaded.get_dictionary(pages[0])?;

        // Redact is burned directly into /Contents, so 11 annotations remain in /Annots.
        let annots = page_dict.get(b"Annots")?.as_array()?;
        assert_eq!(annots.len(), 11);

        let mut subtypes = Vec::new();
        for a in annots {
            let id = a.as_reference()?;
            let d = reloaded.get_dictionary(id)?;
            assert!(d.has(b"AP"), "annotation must include /AP appearance stream");
            subtypes.push(String::from_utf8_lossy(d.get(b"Subtype")?.as_name()?).into_owned());
        }
        assert_eq!(
            subtypes,
            vec![
                "Highlight",
                "Square",
                "Ink",
                "Text",
                "FreeText",
                "FreeText",
                "Underline",
                "StrikeOut",
                "Circle",
                "Line",
                "Stamp",
            ]
        );

        // Verify /Resources has PinUniF0 (OCR searchable font) and either PinVecF0 (vector font)
        // or PinImg0 (emergency PNG fallback on headless hosts without system fonts).
        let resources = page_dict.get(b"Resources")?.as_dict()?;
        let fonts = resources.get(b"Font")?.as_dict()?;
        assert!(fonts.has(b"PinUniF0"), "must register PinUniF0 searchable Unicode font");
        let has_vector = fonts.has(b"PinVecF0");
        let has_png_fallback = resources
            .get(b"XObject")
            .ok()
            .and_then(|o| o.as_dict().ok())
            .is_some_and(|x| x.has(b"PinImg0"));
        assert!(
            has_vector || has_png_fallback,
            "must embed either PinVecF0 true vector font or PinImg0 fallback"
        );

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn atomic_save_creates_backup_and_detects_external_conflict()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("backup_conflict")?;
        let target = dir.join("live.pdf");
        create_sample_pdf(&target, 2)?;
        let baseline = FileFingerprint::capture(&target)?;

        // First save with matching baseline creates .bak and updates baseline.
        let plan_ok = PdfEditPlan {
            source_path: target.clone(),
            target_path: target.clone(),
            page_ops: vec![PdfPageOp::Rotate {
                page_index: 0,
                delta_deg: 90,
            }],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: Some(baseline.clone()),
            create_backup: true,
            backup_policy: "original_once".to_owned(),
            force_overwrite: false,
        };
        let res_ok = apply_pdf_edits(&plan_ok)?;
        assert_eq!(res_ok.status, PdfApplyStatus::Saved);
        assert!(res_ok.backup_created);
        assert!(backup_path_for(&target).exists());

        // Second save reusing stale baseline without force_overwrite must return ExternalConflict.
        let plan_conflict = PdfEditPlan {
            source_path: target.clone(),
            target_path: target.clone(),
            page_ops: vec![PdfPageOp::Rotate {
                page_index: 0,
                delta_deg: 90,
            }],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: Some(baseline),
            create_backup: true,
            backup_policy: "original_once".to_owned(),
            force_overwrite: false,
        };
        let res_conflict = apply_pdf_edits(&plan_conflict)?;
        assert_eq!(res_conflict.status, PdfApplyStatus::ExternalConflict);
        assert!(!res_conflict.backup_created);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v052_multiply_highlight_bezier_ink_rotated_matrix_bidi_and_annot_removal()
    -> Result<(), Box<dyn std::error::Error>> {
        // 1. Mixed Arabic + English + Numbers BiDi visual order keeps LTR tokens intact.
        let visual = to_pdf_visual_order("اختبار طبقة OCR السرية — SecretOCRToken2026");
        assert!(
            visual.contains("SecretOCRToken2026"),
            "LTR alphanumeric token must stay forward: {visual}"
        );
        assert!(visual.contains("OCR"), "embedded OCR token must stay forward");

        // 2. Highlight Multiply, Ink cubic Bezier, rotated 90-deg FreeText /Matrix, and remove_annot_indices.
        let dir = make_temp_dir("v052_polish")?;
        let src = dir.join("base.pdf");
        let dst1 = dir.join("step1.pdf");
        let dst2 = dir.join("step2.pdf");
        create_sample_pdf(&src, 1)?;

        let mut hl = empty_ann("hl-m", PdfAnnotationKind::Highlight, "#fde047");
        hl.opacity = 0.4;
        hl.rect = Some([0.1, 0.1, 0.4, 0.04]);

        let mut ink = empty_ann("ink-b", PdfAnnotationKind::Ink, "#2563eb");
        ink.points = vec![
            PdfPoint { x: 0.1, y: 0.3 },
            PdfPoint { x: 0.2, y: 0.35 },
            PdfPoint { x: 0.3, y: 0.28 },
            PdfPoint { x: 0.4, y: 0.36 },
        ];

        let mut ft = empty_ann("ft-rot", PdfAnnotationKind::FreeText, "#dc2626");
        ft.rect = Some([0.15, 0.5, 0.3, 0.08]);
        ft.text = Some("Rotated Upright".to_owned());
        ft.font_size = Some(14.0);

        let plan1 = PdfEditPlan {
            source_path: src,
            target_path: dst1.clone(),
            page_ops: vec![PdfPageOp::Rotate {
                page_index: 0,
                delta_deg: 90,
            }],
            annotations: vec![hl, ink, ft],
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };
        assert_eq!(apply_pdf_edits(&plan1)?.status, PdfApplyStatus::Saved);

        let doc1 = Document::load(&dst1)?;
        let p0 = ordered_page_ids(&doc1)[0];
        let annots1 = doc1.get_dictionary(p0)?.get(b"Annots")?.as_array()?;
        assert_eq!(annots1.len(), 3);

        // Check Highlight has /BM /Multiply
        let hl_dict = doc1.get_dictionary(annots1[0].as_reference()?)?;
        let hl_ap_id = hl_dict.get(b"AP")?.as_dict()?.get(b"N")?.as_reference()?;
        let Object::Stream(hl_stream) = doc1.get_object(hl_ap_id)? else {
            return Err("Highlight AP not a stream".into());
        };
        let gs1 = hl_stream
            .dict
            .get(b"Resources")?
            .as_dict()?
            .get(b"ExtGState")?
            .as_dict()?
            .get(b"GS1")?
            .as_dict()?;
        assert_eq!(gs1.get(b"BM")?.as_name()?, b"Multiply");

        // Check Ink AP emits cubic Bezier `c` operator
        let ink_dict = doc1.get_dictionary(annots1[1].as_reference()?)?;
        let ink_ap_id = ink_dict.get(b"AP")?.as_dict()?.get(b"N")?.as_reference()?;
        let Object::Stream(ink_stream) = doc1.get_object(ink_ap_id)? else {
            return Err("Ink AP not a stream".into());
        };
        let ink_ops = String::from_utf8_lossy(&ink_stream.content);
        assert!(ink_ops.contains(" c "), "Ink must emit cubic Bezier curves: {ink_ops}");

        // Check rotated 90-deg FreeText AP carries /Matrix
        let ft_dict = doc1.get_dictionary(annots1[2].as_reference()?)?;
        let ft_ap_id = ft_dict.get(b"AP")?.as_dict()?.get(b"N")?.as_reference()?;
        let Object::Stream(ft_stream) = doc1.get_object(ft_ap_id)? else {
            return Err("FreeText AP not a stream".into());
        };
        assert!(
            ft_stream.dict.has(b"Matrix"),
            "Rotated 90-deg FreeText /AP must carry counter-rotation /Matrix"
        );

        // Remove index 1 (Ink) cleanly, leaving Highlight + FreeText intact
        let plan2 = PdfEditPlan {
            source_path: dst1,
            target_path: dst2.clone(),
            page_ops: Vec::new(),
            annotations: Vec::new(),
            remove_annot_indices: vec![pack_sdk::PdfAnnotRemoval {
                page_index: 0,
                annot_index: 1,
            }],
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };
        assert_eq!(apply_pdf_edits(&plan2)?.status, PdfApplyStatus::Saved);
        let doc2 = Document::load(&dst2)?;
        let p0_2 = ordered_page_ids(&doc2)[0];
        let annots2 = doc2.get_dictionary(p0_2)?.get(b"Annots")?.as_array()?;
        assert_eq!(annots2.len(), 2);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v060_acroform_fill_arabic_english_and_flatten() -> Result<(), Box<dyn std::error::Error>> {
        use lopdf::dictionary;
        let dir = std::env::temp_dir().join(format!("pinpane-pack-pdf-v060-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let src = dir.join("form_src.pdf");
        let dst_filled = dir.join("form_filled.pdf");
        let dst_flat = dir.join("form_flat.pdf");

        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let tx_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Tx",
            "T" => Object::String(b"fullName".to_vec(), StringFormat::Literal),
            "DA" => Object::String(b"/Helv 12 Tf 0 g".to_vec(), StringFormat::Literal),
            "Rect" => vec![72.into(), 660.into(), 320.into(), 686.into()],
        });
        let cb_id = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Btn",
            "T" => Object::String(b"agree".to_vec(), StringFormat::Literal),
            "V" => "Off",
            "AS" => "Off",
            "AP" => dictionary! { "N" => dictionary! { "Yes" => 0, "Off" => 0 } },
            "Rect" => vec![72.into(), 620.into(), 92.into(), 640.into()],
        });
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Annots" => vec![Object::Reference(tx_id), Object::Reference(cb_id)],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![Object::Reference(page_id)],
            }),
        );
        let cat_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "AcroForm" => dictionary! {
                "Fields" => vec![Object::Reference(tx_id), Object::Reference(cb_id)],
            },
        });
        doc.trailer.set("Root", cat_id);
        doc.save(&src)?;

        // 1. Fill editable form (Arabic + English text + checked checkbox)
        let plan_fill = PdfEditPlan {
            source_path: src.clone(),
            target_path: dst_filled.clone(),
            page_ops: Vec::new(),
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: vec![
                PdfFormFieldUpdate {
                    page_index: 0,
                    annot_index: 0,
                    field_name: "fullName".to_owned(),
                    value: "ياسر العازمي — Yasir".to_owned(),
                },
                PdfFormFieldUpdate {
                    page_index: 0,
                    annot_index: 1,
                    field_name: "agree".to_owned(),
                    value: "true".to_owned(),
                },
            ],
            flatten_forms: false,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };
        assert_eq!(apply_pdf_edits(&plan_fill)?.status, PdfApplyStatus::Saved);
        let d1 = Document::load(&dst_filled)?;
        let p0_1 = ordered_page_ids(&d1)[0];
        let a1 = d1.get_dictionary(p0_1)?.get(b"Annots")?.as_array()?;
        assert_eq!(a1.len(), 2);
        let cb_d = d1.get_dictionary(a1[1].as_reference()?)?;
        assert_eq!(cb_d.get(b"AS")?.as_name()?, b"Yes");

        // 2. Flatten form into page contents & strip all widgets
        let plan_flat = PdfEditPlan {
            source_path: dst_filled,
            target_path: dst_flat.clone(),
            page_ops: Vec::new(),
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: true,
            watermark: None,
            header_footer: None,
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };
        assert_eq!(apply_pdf_edits(&plan_flat)?.status, PdfApplyStatus::Saved);
        let d2 = Document::load(&dst_flat)?;
        let p0_2 = ordered_page_ids(&d2)[0];
        let a2 = d2.get_dictionary(p0_2)?.get(b"Annots")?.as_array()?;
        assert!(a2.is_empty(), "Flattening must strip all Widget annotations");
        let raw_content = d2.get_page_content(p0_2);
        let page_content = String::from_utf8_lossy(&raw_content).into_owned();
        assert!(
            page_content.contains("/PinFlatF1 Do") && page_content.contains("/PinFlatF2 Do"),
            "Flattening must paint both widget /AP /N streams onto page: {page_content}"
        );

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v061_duplicate_blank_extract_watermark_and_header_footer()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("v061_all")?;
        let src = dir.join("base.pdf");
        let edited = dir.join("edited.pdf");
        let extracted = dir.join("extracted.pdf");
        create_sample_pdf(&src, 2)?;

        let plan = PdfEditPlan {
            source_path: src.clone(),
            target_path: edited.clone(),
            page_ops: vec![
                PdfPageOp::Duplicate {
                    page_index: 0,
                    insert_at: Some(2),
                },
                PdfPageOp::InsertBlank {
                    insert_at: 1,
                    width_pt: 595.28,
                    height_pt: 841.89,
                },
                PdfPageOp::Rotate {
                    page_index: 1,
                    delta_deg: 90,
                },
            ],
            annotations: Vec::new(),
            remove_annot_indices: Vec::new(),
            text_replacements: Vec::new(),
            ocr_text_layers: Vec::new(),
            form_field_updates: Vec::new(),
            flatten_forms: false,
            watermark: Some(PdfWatermarkSpec {
                text: "سري — CONFIDENTIAL".to_owned(),
                font_size_pt: 54.0,
                color: "#dc2626".to_owned(),
                opacity: 0.25,
                angle_deg: -45.0,
                font_family: Some("Segoe UI".to_owned()),
                page_indices: Vec::new(),
            }),
            header_footer: Some(PdfHeaderFooterSpec {
                header_left: String::new(),
                header_center: "PinPane v0.6.1".to_owned(),
                header_right: String::new(),
                footer_left: String::new(),
                footer_center: "صفحة {page} من {total}".to_owned(),
                footer_right: String::new(),
                font_size_pt: 10.0,
                color: "#334155".to_owned(),
                margin_pt: 24.0,
                start_page_number: 1,
                font_family: Some("Segoe UI".to_owned()),
                page_indices: Vec::new(),
            }),
            source_password: None,
            expected_baseline: None,
            create_backup: false,
            backup_policy: "disabled".to_owned(),
            force_overwrite: true,
        };

        let res = apply_pdf_edits(&plan)?;
        assert_eq!(res.status, PdfApplyStatus::Saved);
        assert_eq!(res.page_count, Some(4));

        let d = Document::load(&edited)?;
        let pages = ordered_page_ids(&d);
        assert_eq!(pages.len(), 4);

        // Verify inserted A4 blank page at index 1 has exact A4 MediaBox and 90-deg rotation.
        let p1_box = resolve_page_box(&d, pages[1]);
        assert!((p1_box[2] - 595.28).abs() < 0.2);
        assert!((p1_box[3] - 841.89).abs() < 0.2);
        assert_eq!(page_rotate_deg(&d, pages[1]), 90);

        // Verify duplicated page 3 has independent /Contents from original page 0.
        let p0_contents = d.get_dictionary(pages[0])?.get(b"Contents")?.clone();
        let p3_contents = d.get_dictionary(pages[3])?.get(b"Contents")?.clone();
        assert_ne!(p0_contents, p3_contents);

        // Verify Header/Footer Form XObject on rotated page 1 carries /Matrix (when fonts available).
        let p1_res = d.get_dictionary(pages[1])?.get(b"Resources")?.as_dict()?;
        if let Ok(xobjs) = p1_res.get(b"XObject").and_then(|o| o.as_dict())
            && let Some(hf_ref) = xobjs
                .iter()
                .find(|(k, _)| k.starts_with(b"PinHF"))
                .and_then(|(_, v)| v.as_reference().ok())
            && let Ok(Object::Stream(st)) = d.get_object(hf_ref)
        {
            assert!(
                st.dict.has(b"Matrix"),
                "Rotated 90-deg Header/Footer Form XObject must carry /Matrix"
            );
        }

        // Verify standalone ExtractPages (extracting [3, 1] -> 2 pages, preserving A4 page at index 1).
        let ext_res = extract_pdf_pages(&edited, &extracted, &[3, 1], None)?;
        assert_eq!(ext_res.status, PdfApplyStatus::Saved);
        assert_eq!(ext_res.page_count, Some(2));
        let d_ext = Document::load(&extracted)?;
        let ext_pages = ordered_page_ids(&d_ext);
        assert_eq!(ext_pages.len(), 2);
        let ext_p1_box = resolve_page_box(&d_ext, ext_pages[1]);
        assert!((ext_p1_box[2] - 595.28).abs() < 0.2);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn v062_compress_protect_aes256_and_unlock() -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("v062_sec_comp")?;
        let src = dir.join("uncompressed.pdf");
        let compressed = dir.join("compressed.pdf");
        let locked = dir.join("locked.pdf");
        let unlocked = dir.join("unlocked.pdf");

        // Create a PDF with a large uncompressed repetitive content stream so Lossless shrinks it.
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let big_ops = "q 0 0 0 rg 10 10 50 50 re f Q\n".repeat(400);
        let content_id = doc.add_object(Object::Stream(Stream::new(
            Dictionary::new(),
            big_ops.into_bytes(),
        )));
        let mut page = Dictionary::new();
        page.set("Type", Object::Name(b"Page".to_vec()));
        page.set("Parent", Object::Reference(pages_id));
        page.set("MediaBox", rect_array([0.0, 0.0, 612.0, 792.0]));
        page.set("Contents", Object::Reference(content_id));
        page.set("Resources", Object::Dictionary(Dictionary::new()));
        let page_id = doc.add_object(Object::Dictionary(page));
        let mut pages = Dictionary::new();
        pages.set("Type", Object::Name(b"Pages".to_vec()));
        pages.set("Kids", Object::Array(vec![Object::Reference(page_id)]));
        pages.set("Count", Object::Integer(1));
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let mut catalog = Dictionary::new();
        catalog.set("Type", Object::Name(b"Catalog".to_vec()));
        catalog.set("Pages", Object::Reference(pages_id));
        let cat_id = doc.add_object(Object::Dictionary(catalog));
        doc.trailer.set("Root", Object::Reference(cat_id));
        doc.save(&src)?;

        // 1. Compress Lossless reduces file size cleanly
        let comp = compress_pdf(&src, &compressed, PdfCompressPreset::Lossless, None)?;
        assert_eq!(comp.status, PdfApplyStatus::Saved);
        assert!(
            comp.after_bytes < comp.before_bytes,
            "compressed {} must be smaller than original {}",
            comp.after_bytes,
            comp.before_bytes
        );

        // 2. Protect with AES-256
        let prot = protect_pdf(
            &compressed,
            &locked,
            None,
            "pass-2026",
            Some("owner-2026"),
            true,
            false,
            false,
        )?;
        assert_eq!(prot.status, PdfApplyStatus::Saved);
        let d_locked = Document::load(&locked)?;
        assert!(d_locked.is_encrypted(), "protected PDF must be encrypted");

        // Wrong password fails cleanly with INCORRECT_PASSWORD
        let wrong = unlock_pdf(&locked, &unlocked, "wrong-pw");
        assert!(
            wrong.as_ref().is_err_and(|e| e.contains("INCORRECT_PASSWORD")),
            "expected INCORRECT_PASSWORD, got: {wrong:?}"
        );

        // 3. Unlock with correct password produces unencrypted PDF
        let unl = unlock_pdf(&locked, &unlocked, "pass-2026")?;
        assert_eq!(unl.status, PdfApplyStatus::Saved);
        let d_unlocked = Document::load(&unlocked)?;
        assert!(!d_unlocked.is_encrypted(), "unlocked PDF must not be encrypted");
        assert_eq!(ordered_page_ids(&d_unlocked).len(), 1);

        fs::remove_dir_all(&dir)?;
        Ok(())
    }
}
