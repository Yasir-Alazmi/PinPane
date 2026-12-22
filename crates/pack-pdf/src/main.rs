#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufWriter, Write};
use std::process::ExitCode;

use doc_core::atomic::backup_path_for;
use doc_core::{AtomicFileWriter, BackupPolicy, DocError, EditSessionMeta};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use pack_sdk::{
    PDF_STUDIO_PACK_ID, PROTOCOL_VERSION, PackHandshake, PackMethod, PackRequest, PackResponse,
    PdfAnnotation, PdfAnnotationKind, PdfApplyResult, PdfApplyStatus, PdfEditPlan, PdfPageOp,
};

fn build_handshake() -> PackHandshake {
    PackHandshake {
        pack_id: PDF_STUDIO_PACK_ID.to_owned(),
        pack_version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: PROTOCOL_VERSION,
        capabilities: vec![
            "annotate".to_owned(),
            "pageOps".to_owned(),
            "merge".to_owned(),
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

    let mut doc = Document::load(&plan.source_path)
        .map_err(|err| format!("Failed loading source PDF via lopdf: {err}"))?;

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

    for ann in &plan.annotations {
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
    }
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

fn norm_rect_to_pdf(norm: [f64; 4], page_box: [f64; 4]) -> [f64; 4] {
    let [bx0, by0, bx1, by1] = page_box;
    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let x = norm[0].clamp(0.0, 1.0);
    let y = norm[1].clamp(0.0, 1.0);
    let w = norm[2].clamp(0.002, 1.0 - x);
    let h = norm[3].clamp(0.002, 1.0 - y);
    let x0 = bx0 + x * bw;
    let x1 = bx0 + (x + w) * bw;
    let y1 = by1 - y * bh;
    let y0 = (by1 - (y + h) * bh).max(by0);
    [x0, y0.min(y1), x1, y1.max(y0)]
}

fn norm_point_to_pdf(nx: f64, ny: f64, page_box: [f64; 4]) -> (f64, f64) {
    let [bx0, by0, bx1, by1] = page_box;
    let bw = bx1 - bx0;
    let bh = by1 - by0;
    let px = bx0 + nx.clamp(0.0, 1.0) * bw;
    let py = (by1 - ny.clamp(0.0, 1.0) * bh).clamp(by0, by1);
    (px, py)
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

fn build_ext_gstate_resources(alpha: f32) -> Dictionary {
    let mut gs = Dictionary::new();
    gs.set("Type", Object::Name(b"ExtGState".to_vec()));
    gs.set("ca", Object::Real(alpha));
    gs.set("CA", Object::Real(alpha));
    let mut gs_map = Dictionary::new();
    gs_map.set("GS1", Object::Dictionary(gs));
    let mut resources = Dictionary::new();
    resources.set("ExtGState", Object::Dictionary(gs_map));
    resources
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
    let rgb = parse_hex_color(&ann.color);
    let opacity = (ann.opacity.clamp(0.05, 1.0)) as f32;
    let stroke_w = ann.stroke_width.clamp(0.5, 24.0);

    let mut annot = Dictionary::new();
    annot.set("Type", Object::Name(b"Annot".to_vec()));
    annot.set("F", Object::Integer(4)); // Print flag
    annot.set("C", color_array(rgb));
    annot.set("CA", Object::Real(opacity));
    if !ann.id.is_empty() {
        annot.set("NM", encode_pdf_utf16be(&ann.id));
    }

    match ann.kind {
        PdfAnnotationKind::Highlight => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.04]);
            let rect = norm_rect_to_pdf(norm, page_box);
            let w = (rect[2] - rect[0]).max(1.0);
            let h = (rect[3] - rect[1]).max(1.0);
            annot.set("Subtype", Object::Name(b"Highlight".to_vec()));
            annot.set("Rect", rect_array(rect));
            // QuadPoints: top-left, top-right, bottom-left, bottom-right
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
                rgb[0], rgb[1], rgb[2], w, h
            );
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Rect => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.25, 0.15]);
            let rect = norm_rect_to_pdf(norm, page_box);
            let w = (rect[2] - rect[0]).max(2.0);
            let h = (rect[3] - rect[1]).max(2.0);
            annot.set("Subtype", Object::Name(b"Square".to_vec()));
            annot.set("Rect", rect_array(rect));
            let mut bs = Dictionary::new();
            bs.set("W", f32_obj(stroke_w));
            annot.set("BS", Object::Dictionary(bs));

            let half = (stroke_w / 2.0).min(w / 4.0).min(h / 4.0);
            let stream = format!(
                "q /GS1 gs {:.4} {:.4} {:.4} RG {:.3} w {:.3} {:.3} {:.3} {:.3} re S Q\n",
                rgb[0],
                rgb[1],
                rgb[2],
                stroke_w,
                half,
                half,
                (w - 2.0 * half).max(1.0),
                (h - 2.0 * half).max(1.0)
            );
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity),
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
                .map(|p| norm_point_to_pdf(p.x, p.y, page_box))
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
                let lx = first_x - rect[0];
                let ly = first_y - rect[1];
                stream.push_str(&format!("{lx:.3} {ly:.3} m "));
                if pdf_pts.len() == 1 {
                    stream.push_str(&format!("{:.3} {ly:.3} l ", lx + 0.5));
                } else {
                    for &(px, py) in pdf_pts.iter().skip(1) {
                        let lx = px - rect[0];
                        let ly = py - rect[1];
                        stream.push_str(&format!("{lx:.3} {ly:.3} l "));
                    }
                }
            }
            stream.push_str("S Q\n");
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::Note => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.04, 0.04]);
            let (px, py) = norm_point_to_pdf(norm[0], norm[1], page_box);
            let size = 22.0;
            let rect = [
                px.clamp(page_box[0], (page_box[2] - size).max(page_box[0])),
                (py - size).clamp(page_box[1], (page_box[3] - size).max(page_box[1])),
                (px + size).clamp(page_box[0] + size, page_box[2]),
                py.clamp(page_box[1] + size, page_box[3]),
            ];
            let w = (rect[2] - rect[0]).max(16.0);
            let h = (rect[3] - rect[1]).max(16.0);
            annot.set("Subtype", Object::Name(b"Text".to_vec()));
            annot.set("Rect", rect_array(rect));
            annot.set("Name", Object::Name(b"Comment".to_vec()));
            if let Some(ref text) = ann.text {
                annot.set("Contents", encode_pdf_utf16be(text));
            }
            // Crisp sticky-note icon appearance stream (rounded-corner note + 3 horizontal lines)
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
            let ap_id = add_form_xobject(
                doc,
                [0.0, 0.0, w, h],
                build_ext_gstate_resources(opacity),
                stream.into_bytes(),
            );
            annot.set("AP", build_ap_dict(ap_id));
        }
        PdfAnnotationKind::FreeText => {
            let norm = ann.rect.unwrap_or([0.1, 0.1, 0.3, 0.08]);
            let rect = norm_rect_to_pdf(norm, page_box);
            let w = (rect[2] - rect[0]).max(8.0);
            let h = (rect[3] - rect[1]).max(8.0);
            let font_size = ann.font_size.unwrap_or(14.0).clamp(6.0, 96.0);

            annot.set("Subtype", Object::Name(b"FreeText".to_vec()));
            annot.set("Rect", rect_array(rect));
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

            let ap_id = if let Some(ref b64) = ann.stamp_png_base64
                && !b64.trim().is_empty()
            {
                build_png_stamp_ap(doc, b64, w, h, opacity)?
            } else {
                build_helvetica_freetext_ap(
                    doc,
                    ann.text.as_deref().unwrap_or(""),
                    w,
                    h,
                    font_size,
                    rgb,
                    opacity,
                )
            };
            annot.set("AP", build_ap_dict(ap_id));
        }
    }

    let annot_id = doc.add_object(Object::Dictionary(annot));
    append_page_annot(doc, page_id, annot_id)
}

fn build_png_stamp_ap(
    doc: &mut Document,
    b64: &str,
    w: f64,
    h: f64,
    opacity: f32,
) -> Result<ObjectId, String> {
    let png_bytes = decode_base64_str(b64)?;
    let img = image::load_from_memory(&png_bytes)
        .map_err(|err| format!("Failed decoding FreeText stamp PNG: {err}"))?
        .to_rgba8();
    let img_w = img.width();
    let img_h = img.height();
    if img_w == 0 || img_h == 0 {
        return Err("FreeText stamp PNG has zero dimensions".to_owned());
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
    let img_id = doc.add_object(Object::Stream(img_stream));

    let mut xobj_map = Dictionary::new();
    xobj_map.set("Im1", Object::Reference(img_id));
    let mut resources = build_ext_gstate_resources(opacity);
    resources.set("XObject", Object::Dictionary(xobj_map));

    let stream = format!("q /GS1 gs {w:.3} 0 0 {h:.3} 0 0 cm /Im1 Do Q\n");
    Ok(add_form_xobject(
        doc,
        [0.0, 0.0, w, h],
        resources,
        stream.into_bytes(),
    ))
}

fn build_helvetica_freetext_ap(
    doc: &mut Document,
    text: &str,
    w: f64,
    h: f64,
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
    let mut resources = build_ext_gstate_resources(opacity);
    resources.set("Font", Object::Dictionary(font_map));

    let escaped = escape_pdf_ascii(text);
    let baseline_y = (h - font_size).max(2.0);
    let stream = format!(
        "q /GS1 gs BT /F1 {font_size:.2} Tf {:.4} {:.4} {:.4} rg 2 {baseline_y:.2} Td ({escaped}) Tj ET Q\n",
        rgb[0], rgb[1], rgb[2]
    );
    add_form_xobject(doc, [0.0, 0.0, w, h], resources, stream.into_bytes())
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

    #[test]
    fn annotations_highlight_rect_ink_note_and_freetext_png_stamp()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = make_temp_dir("annots")?;
        let src = dir.join("doc.pdf");
        let dst = dir.join("annotated.pdf");
        create_sample_pdf(&src, 1)?;

        // Build a tiny 4x4 RGBA PNG in memory to verify FreeText PNG stamp + /SMask embedding.
        let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 200, 180]));
        let mut png_cursor = io::Cursor::new(Vec::new());
        img.write_to(&mut png_cursor, image::ImageFormat::Png)?;
        let stamp_b64 = format!(
            "data:image/png;base64,{}",
            encode_base64_for_test(&png_cursor.into_inner())
        );

        let plan = PdfEditPlan {
            source_path: src,
            target_path: dst.clone(),
            page_ops: Vec::new(),
            annotations: vec![
                PdfAnnotation {
                    id: "hl-1".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::Highlight,
                    color: "#fde047".to_owned(),
                    opacity: 0.35,
                    stroke_width: 2.0,
                    rect: Some([0.1, 0.1, 0.4, 0.05]),
                    points: Vec::new(),
                    text: None,
                    font_size: None,
                    stamp_png_base64: None,
                },
                PdfAnnotation {
                    id: "sq-1".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::Rect,
                    color: "#ef4444".to_owned(),
                    opacity: 1.0,
                    stroke_width: 2.5,
                    rect: Some([0.2, 0.25, 0.3, 0.15]),
                    points: Vec::new(),
                    text: None,
                    font_size: None,
                    stamp_png_base64: None,
                },
                PdfAnnotation {
                    id: "ink-1".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::Ink,
                    color: "#3b82f6".to_owned(),
                    opacity: 1.0,
                    stroke_width: 3.0,
                    rect: None,
                    points: vec![
                        PdfPoint { x: 0.1, y: 0.5 },
                        PdfPoint { x: 0.2, y: 0.55 },
                        PdfPoint { x: 0.35, y: 0.52 },
                    ],
                    text: None,
                    font_size: None,
                    stamp_png_base64: None,
                },
                PdfAnnotation {
                    id: "note-1".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::Note,
                    color: "#f59e0b".to_owned(),
                    opacity: 1.0,
                    stroke_width: 1.0,
                    rect: Some([0.7, 0.2, 0.04, 0.04]),
                    points: Vec::new(),
                    text: Some("ملاحظة مهمة".to_owned()),
                    font_size: None,
                    stamp_png_base64: None,
                },
                PdfAnnotation {
                    id: "ft-1".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::FreeText,
                    color: "#111827".to_owned(),
                    opacity: 1.0,
                    stroke_width: 1.0,
                    rect: Some([0.15, 0.7, 0.35, 0.08]),
                    points: Vec::new(),
                    text: Some("عنوان عربي".to_owned()),
                    font_size: Some(16.0),
                    stamp_png_base64: Some(stamp_b64),
                },
                PdfAnnotation {
                    id: "ft-ascii".to_owned(),
                    page_index: 0,
                    kind: PdfAnnotationKind::FreeText,
                    color: "#111827".to_owned(),
                    opacity: 1.0,
                    stroke_width: 1.0,
                    rect: Some([0.15, 0.82, 0.35, 0.06]),
                    points: Vec::new(),
                    text: Some("ASCII fallback".to_owned()),
                    font_size: Some(12.0),
                    stamp_png_base64: None,
                },
            ],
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
        let annots = reloaded
            .get_dictionary(pages[0])?
            .get(b"Annots")?
            .as_array()?;
        assert_eq!(annots.len(), 6);

        let mut subtypes = Vec::new();
        for a in annots {
            let id = a.as_reference()?;
            let d = reloaded.get_dictionary(id)?;
            assert!(d.has(b"AP"), "annotation must include /AP appearance stream");
            subtypes.push(String::from_utf8_lossy(d.get(b"Subtype")?.as_name()?).into_owned());
        }
        assert_eq!(
            subtypes,
            vec!["Highlight", "Square", "Ink", "Text", "FreeText", "FreeText"]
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
}
