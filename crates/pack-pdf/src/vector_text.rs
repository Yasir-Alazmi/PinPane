use std::collections::BTreeMap;
use std::sync::OnceLock;

use fontdb::{Database, Family, Query, Style, Weight};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use rustybuzz::{Direction, Face as RbFace, UnicodeBuffer};
use ttf_parser::Face as TtfFace;
use unicode_bidi::BidiInfo;

/// 2D affine matrix `[a, b, c, d, e, f]` matching PDF row-vector * matrix multiplication.
#[derive(Clone, Copy, Debug)]
struct Mat([f64; 6]);

impl Mat {
    const ID: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn mul(self, rhs: Self) -> Self {
        let [a1, b1, c1, d1, e1, f1] = self.0;
        let [a2, b2, c2, d2, e2, f2] = rhs.0;
        Self([
            a1 * a2 + b1 * c2,
            a1 * b2 + b1 * d2,
            c1 * a2 + d1 * c2,
            c1 * b2 + d1 * d2,
            e1 * a2 + f1 * c2 + e2,
            e1 * b2 + f1 * d2 + f2,
        ])
    }

    fn translate(tx: f64, ty: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, tx, ty])
    }

    fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
}

fn obj_num(o: &Object) -> Option<f64> {
    match o {
        Object::Real(v) => Some(f64::from(*v)),
        Object::Integer(v) => Some(*v as f64),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct TargetStripRegion {
    /// Target PDF user-space bounding box `[left, bottom, right, top]`.
    pub pdf_rect: [f64; 4],
    /// Optional exact PDF baseline Y for high-precision text-edit stripping.
    pub baseline_y_pt: Option<f64>,
    /// Optional nominal font size in points for baseline tolerance scaling.
    pub font_size_pt: Option<f64>,
}

fn estimate_text_op_width_pt(op: &Operation, cur_fs: f64, trm: Mat) -> f64 {
    let mut glyph_count = 0usize;
    let mut kern_units = 0.0f64;
    let count_str = |bytes: &[u8]| -> usize {
        if bytes.is_empty() {
            return 0;
        }
        // Heuristic: 2-byte CID/Identity-H hex strings typically contain NULs or high bytes in even pairs.
        let looks_cid16 = bytes.len() >= 2
            && bytes.len().is_multiple_of(2)
            && bytes.iter().step_by(2).any(|&b| b == 0 || b > 0x7E);
        if looks_cid16 {
            bytes.len() / 2
        } else {
            bytes.len()
        }
    };
    match op.operator.as_str() {
        "Tj" | "'" => {
            if let Some(Object::String(bytes, _)) = op.operands.first() {
                glyph_count = count_str(bytes);
            }
        }
        "\"" => {
            if let Some(Object::String(bytes, _)) = op.operands.get(2) {
                glyph_count = count_str(bytes);
            }
        }
        "TJ" => {
            if let Some(Object::Array(items)) = op.operands.first() {
                for item in items {
                    match item {
                        Object::String(bytes, _) => glyph_count += count_str(bytes),
                        _ => {
                            if let Some(adj) = obj_num(item) {
                                kern_units -= adj;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    let scale_x = trm.0[0].hypot(trm.0[1]).max(0.1);
    let eff_fs = cur_fs.clamp(4.0, 96.0) * scale_x;
    let base_w = (glyph_count as f64) * eff_fs * 0.48;
    let kern_w = (kern_units / 1000.0) * eff_fs;
    (base_w + kern_w).max(eff_fs * 0.35)
}

fn region_matches_op(region: &TargetStripRegion, px: f64, py: f64, est_w: f64) -> bool {
    let r = region.pdf_rect;
    if let Some(by) = region.baseline_y_pt {
        let fs = region.font_size_pt.unwrap_or(12.0).clamp(5.0, 96.0);
        let y_tol = (fs * 0.32).max(3.5);
        let rw = (r[2] - r[0]).max(0.0);
        let right_edge = if rw > 6.0 { r[2] - 1.5 } else { r[2] - 0.2 };
        (py - by).abs() <= y_tol && px >= r[0] - 2.5 && px <= right_edge
    } else {
        // Redaction fallback: match if the text operator's horizontal span overlaps the redaction box.
        let op_end = (px + est_w).max(px + 2.0);
        py >= r[1] - 4.5 && py <= r[3] + 4.5 && px <= r[2] + 2.0 && op_end >= r[0] - 2.0
    }
}

fn strip_ops_stream(
    raw: &[u8],
    initial_ctm: Mat,
    regions: &[TargetStripRegion],
    hits: &mut [usize],
    form_xobjs: &BTreeMap<Vec<u8>, ObjectId>,
    doc: &mut Document,
    depth: usize,
) -> Result<(Vec<u8>, usize), String> {
    let content = Content::decode(raw).map_err(|e| format!("Content::decode failed: {e}"))?;

    let mut ctm_stack: Vec<Mat> = vec![initial_ctm];
    let mut ctm = initial_ctm;
    let mut tm = Mat::ID;
    let mut tlm = Mat::ID;
    let mut leading = 0.0f64;
    let mut cur_fs = 12.0f64;
    let mut in_text = false;
    let mut removed_here = 0usize;

    let mut new_ops: Vec<Operation> = Vec::with_capacity(content.operations.len());
    for op in content.operations {
        let name = op.operator.as_str();
        match name {
            "q" => {
                ctm_stack.push(ctm);
                new_ops.push(op);
            }
            "Q" => {
                ctm = ctm_stack.pop().unwrap_or(initial_ctm);
                new_ops.push(op);
            }
            "cm" if op.operands.len() == 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_num(&op.operands[0]),
                    obj_num(&op.operands[1]),
                    obj_num(&op.operands[2]),
                    obj_num(&op.operands[3]),
                    obj_num(&op.operands[4]),
                    obj_num(&op.operands[5]),
                ) {
                    ctm = Mat([a, b, c, d, e, f]).mul(ctm);
                }
                new_ops.push(op);
            }
            "BT" => {
                in_text = true;
                tm = Mat::ID;
                tlm = Mat::ID;
                new_ops.push(op);
            }
            "ET" => {
                in_text = false;
                new_ops.push(op);
            }
            "TL" if !op.operands.is_empty() => {
                if let Some(v) = obj_num(&op.operands[0]) {
                    leading = v;
                }
                new_ops.push(op);
            }
            "Tf" if op.operands.len() >= 2 => {
                if let Some(v) = obj_num(&op.operands[1]) {
                    cur_fs = v.abs().clamp(4.0, 96.0);
                }
                new_ops.push(op);
            }
            "Tm" if op.operands.len() == 6 => {
                if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                    obj_num(&op.operands[0]),
                    obj_num(&op.operands[1]),
                    obj_num(&op.operands[2]),
                    obj_num(&op.operands[3]),
                    obj_num(&op.operands[4]),
                    obj_num(&op.operands[5]),
                ) {
                    tm = Mat([a, b, c, d, e, f]);
                    tlm = tm;
                }
                new_ops.push(op);
            }
            "Td" if op.operands.len() == 2 => {
                if let (Some(tx), Some(ty)) = (obj_num(&op.operands[0]), obj_num(&op.operands[1])) {
                    tlm = Mat::translate(tx, ty).mul(tlm);
                    tm = tlm;
                }
                new_ops.push(op);
            }
            "TD" if op.operands.len() == 2 => {
                if let (Some(tx), Some(ty)) = (obj_num(&op.operands[0]), obj_num(&op.operands[1])) {
                    leading = -ty;
                    tlm = Mat::translate(tx, ty).mul(tlm);
                    tm = tlm;
                }
                new_ops.push(op);
            }
            "T*" => {
                tlm = Mat::translate(0.0, -leading).mul(tlm);
                tm = tlm;
                new_ops.push(op);
            }
            "Do" if depth < 2 && !op.operands.is_empty() => {
                if let Ok(xname) = op.operands[0].as_name()
                    && let Some(&form_id) = form_xobjs.get(xname)
                {
                    let _ = strip_form_xobject(doc, form_id, ctm, regions, hits, depth + 1);
                }
                new_ops.push(op);
            }
            "Tj" | "TJ" | "'" | "\"" if in_text => {
                if name == "'" || name == "\"" {
                    tlm = Mat::translate(0.0, -leading).mul(tlm);
                    tm = tlm;
                }
                let trm = tm.mul(ctm);
                let (px, py) = trm.apply(0.0, 0.0);
                let est_w = estimate_text_op_width_pt(&op, cur_fs, trm);
                let mut matched = false;
                for (ri, region) in regions.iter().enumerate() {
                    if region_matches_op(region, px, py, est_w) {
                        hits[ri] = hits[ri].saturating_add(1);
                        matched = true;
                    }
                }
                if matched {
                    removed_here += 1;
                    if name == "'" || name == "\"" {
                        new_ops.push(Operation::new("T*", vec![]));
                    }
                } else {
                    new_ops.push(op);
                }
            }
            _ => new_ops.push(op),
        }
    }

    if removed_here == 0 {
        return Ok((Vec::new(), 0));
    }
    let encoded = Content { operations: new_ops }
        .encode()
        .map_err(|e| format!("Content::encode failed: {e}"))?;
    Ok((encoded, removed_here))
}

fn collect_form_xobjects(doc: &Document, resources_obj: Option<&Object>) -> BTreeMap<Vec<u8>, ObjectId> {
    let mut out = BTreeMap::new();
    let res_dict = match resources_obj {
        Some(Object::Reference(r)) => doc.get_dictionary(*r).ok(),
        Some(Object::Dictionary(d)) => Some(d),
        _ => None,
    };
    let Some(res_dict) = res_dict else {
        return out;
    };
    let xobj_dict = match res_dict.get(b"XObject").ok() {
        Some(Object::Reference(r)) => doc.get_dictionary(*r).ok(),
        Some(Object::Dictionary(d)) => Some(d),
        _ => None,
    };
    let Some(xobj_dict) = xobj_dict else {
        return out;
    };
    for (name, val) in xobj_dict.iter() {
        if let Ok(oid) = val.as_reference()
            && let Ok(Object::Stream(st)) = doc.get_object(oid)
            && st
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|o| o.as_name().ok())
                == Some(b"Form")
        {
            out.insert(name.clone(), oid);
        }
    }
    out
}

fn strip_form_xobject(
    doc: &mut Document,
    form_id: ObjectId,
    parent_ctm: Mat,
    regions: &[TargetStripRegion],
    hits: &mut [usize],
    depth: usize,
) -> Result<(), String> {
    let (raw_bytes, form_mat, nested_forms) = {
        let Ok(Object::Stream(st)) = doc.get_object(form_id) else {
            return Ok(());
        };
        let bytes = st.decompressed_content().unwrap_or_else(|_| st.content.clone());
        let mat = st
            .dict
            .get(b"Matrix")
            .ok()
            .and_then(|o| o.as_array().ok())
            .filter(|a| a.len() == 6)
            .and_then(|a| {
                Some(Mat([
                    obj_num(&a[0])?,
                    obj_num(&a[1])?,
                    obj_num(&a[2])?,
                    obj_num(&a[3])?,
                    obj_num(&a[4])?,
                    obj_num(&a[5])?,
                ]))
            })
            .unwrap_or(Mat::ID);
        let nested = collect_form_xobjects(doc, st.dict.get(b"Resources").ok());
        (bytes, mat, nested)
    };

    let combined_ctm = form_mat.mul(parent_ctm);
    let (encoded, removed) = strip_ops_stream(
        &raw_bytes,
        combined_ctm,
        regions,
        hits,
        &nested_forms,
        doc,
        depth,
    )?;
    if removed > 0
        && let Ok(Object::Stream(st)) = doc.get_object_mut(form_id)
    {
        st.set_plain_content(encoded);
        let _ = st.compress();
    }
    Ok(())
}

/// Surgically removes ONLY `Tj`/`TJ`/`'`/`"` text-showing operators matching `regions`,
/// preserving 100% of `/Shading` gradients, vectors, images, and untouched text.
pub fn surgical_strip_page_text(
    doc: &mut Document,
    page_id: ObjectId,
    regions: &[TargetStripRegion],
) -> Result<Vec<usize>, String> {
    if regions.is_empty() {
        return Ok(Vec::new());
    }
    let mut hits = vec![0usize; regions.len()];
    let raw = doc.get_page_content(page_id);
    if raw.is_empty() {
        return Ok(hits);
    }
    let form_xobjs = doc
        .get_dictionary(page_id)
        .ok()
        .map(|d| collect_form_xobjects(doc, d.get(b"Resources").ok()))
        .unwrap_or_default();

    let (encoded, removed) =
        strip_ops_stream(&raw, Mat::ID, regions, &mut hits, &form_xobjs, doc, 0)?;
    if removed > 0 {
        let mut s = Stream::new(Dictionary::new(), encoded);
        let _ = s.compress();
        let new_cid = doc.add_object(Object::Stream(s));
        doc.get_dictionary_mut(page_id)
            .map_err(|e| format!("Failed updating stripped /Contents: {e}"))?
            .set("Contents", Object::Reference(new_cid));
    }
    Ok(hits)
}

// =============================================================================
// True Vector TrueType + HarfBuzz (rustybuzz) + Subsetter Engine
// =============================================================================

fn load_font_db() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}

fn candidate_families_for(family_hint: &str, orig_font_name: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |s: &str| {
        let t = s.trim();
        if !t.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            out.push(t.to_owned());
        }
    };

    push_unique(family_hint);

    let orig = orig_font_name.unwrap_or("").to_ascii_lowercase();
    let fam_l = family_hint.to_ascii_lowercase();
    let combined = format!("{orig} {fam_l}");

    if combined.contains("nimbusrom")
        || combined.contains("times")
        || combined.contains("computer modern")
        || orig.starts_with("cmr")
        || orig.starts_with("cmbx")
        || orig.starts_with("cmti")
        || orig.starts_with("lmroman")
        || combined.contains("libertine")
        || combined.contains("ptserif")
    {
        for f in ["Times New Roman", "Liberation Serif", "Georgia", "Cambria", "DejaVu Serif"] {
            push_unique(f);
        }
    } else if combined.contains("consola")
        || combined.contains("courier")
        || combined.contains("mono")
        || orig.starts_with("cmtt")
        || orig.starts_with("sftt")
        || orig.starts_with("lmtt")
    {
        for f in ["Consolas", "Courier New", "Liberation Mono", "DejaVu Sans Mono"] {
            push_unique(f);
        }
    } else if combined.contains("calibri") || combined.contains("carlito") {
        for f in ["Calibri", "Carlito", "Segoe UI", "Arial", "Liberation Sans"] {
            push_unique(f);
        }
    } else if combined.contains("cambria") || combined.contains("caladea") {
        for f in ["Cambria", "Caladea", "Times New Roman", "Georgia"] {
            push_unique(f);
        }
    } else if combined.contains("georgia") {
        for f in ["Georgia", "Times New Roman", "Liberation Serif"] {
            push_unique(f);
        }
    } else if combined.contains("amiri") {
        for f in ["Amiri", "Traditional Arabic", "Times New Roman", "Segoe UI"] {
            push_unique(f);
        }
    } else if combined.contains("tahoma") {
        for f in ["Tahoma", "Segoe UI", "Arial", "DejaVu Sans"] {
            push_unique(f);
        }
    } else if combined.contains("arial") || combined.contains("helvetica") || combined.contains("nimbussan") {
        for f in ["Arial", "Helvetica", "Liberation Sans", "Segoe UI", "DejaVu Sans"] {
            push_unique(f);
        }
    }

    for fallback in [
        "Segoe UI",
        "Tahoma",
        "Arial",
        "Times New Roman",
        "DejaVu Sans",
        "Liberation Sans",
        "Noto Sans Arabic",
        "Amiri",
    ] {
        push_unique(fallback);
    }
    out
}

fn glyph_coverage_ratio(font_bytes: &[u8], face_index: u32, text: &str) -> f64 {
    let Ok(ttf) = TtfFace::parse(font_bytes, face_index) else {
        return 0.0;
    };
    let mut total = 0usize;
    let mut covered = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            continue;
        }
        total += 1;
        if ttf.glyph_index(ch).is_some() {
            covered += 1;
        }
    }
    if total == 0 {
        1.0
    } else {
        (covered as f64) / (total as f64)
    }
}

struct LoadedFont {
    bytes: Vec<u8>,
    face_index: u32,
    tag: String,
}

fn resolve_font_for_text(
    family_hint: &str,
    orig_font_name: Option<&str>,
    bold: bool,
    italic: bool,
    sample_text: &str,
) -> Option<LoadedFont> {
    let db = load_font_db();
    let weight = if bold { Weight::BOLD } else { Weight::NORMAL };
    let style = if italic { Style::Italic } else { Style::Normal };
    let candidates = candidate_families_for(family_hint, orig_font_name);

    let mut best: Option<(f64, LoadedFont)> = None;

    for fam in &candidates {
        let query = Query {
            families: &[Family::Name(fam.as_str())],
            weight,
            style,
            ..Query::default()
        };
        if let Some(id) = db.query(&query) {
            let mut loaded: Option<(Vec<u8>, u32)> = None;
            db.with_face_data(id, |data, idx| {
                loaded = Some((data.to_vec(), idx));
            });
            if let Some((bytes, face_index)) = loaded {
                // Ensure subsetter supports this face (TrueType / glyf or CFF) by checking ttf_parser.
                if TtfFace::parse(&bytes, face_index).is_err() {
                    continue;
                }
                let cov = glyph_coverage_ratio(&bytes, face_index, sample_text);
                let tag: String = fam
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .take(16)
                    .collect();
                let lf = LoadedFont {
                    bytes,
                    face_index,
                    tag: if tag.is_empty() {
                        "PinFont".to_owned()
                    } else {
                        tag
                    },
                };
                if cov >= 0.99 {
                    return Some(lf);
                }
                if best.as_ref().is_none_or(|(bc, _)| cov > *bc) {
                    best = Some((cov, lf));
                }
            }
        }
    }

    if let Some((_, lf)) = best {
        return Some(lf);
    }

    // Final generic fallback
    let generic_id = db.query(&Query {
        families: &[Family::SansSerif, Family::Serif],
        weight,
        style,
        ..Query::default()
    })?;
    let mut loaded: Option<(Vec<u8>, u32)> = None;
    db.with_face_data(generic_id, |data, idx| {
        loaded = Some((data.to_vec(), idx));
    });
    loaded.map(|(bytes, face_index)| LoadedFont {
        bytes,
        face_index,
        tag: "PinSans".to_owned(),
    })
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED
    )
}

struct ShapedGlyph {
    old_gid: u16,
    x_advance: i32,
    x_offset: i32,
    cluster_text: String,
}

struct ShapedLine {
    glyphs: Vec<ShapedGlyph>,
    width_pt: f64,
}

fn shape_single_line(
    rb: &RbFace<'_>,
    upem: u16,
    font_size_pt: f64,
    line_text: &str,
    base_rtl: bool,
) -> ShapedLine {
    let default_level = if base_rtl {
        Some(unicode_bidi::Level::rtl())
    } else {
        Some(unicode_bidi::Level::ltr())
    };
    let bidi = BidiInfo::new(line_text, default_level);
    let mut glyphs: Vec<ShapedGlyph> = Vec::new();
    let mut total_adv_fu: i64 = 0;

    for para in &bidi.paragraphs {
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        for rr in runs {
            let run_text = &line_text[rr.clone()];
            if run_text.is_empty() {
                continue;
            }
            let is_run_rtl = levels[rr.start].is_rtl();
            let mut buf = UnicodeBuffer::new();
            buf.push_str(run_text);
            buf.set_direction(if is_run_rtl {
                Direction::RightToLeft
            } else {
                Direction::LeftToRight
            });
            let shaped = rustybuzz::shape(rb, &[], buf);
            let infos = shaped.glyph_infos();
            let positions = shaped.glyph_positions();

            let mut cluster_starts: Vec<usize> =
                infos.iter().map(|i| i.cluster as usize).collect();
            cluster_starts.sort_unstable();
            cluster_starts.dedup();

            let mut g_start = 0usize;
            while g_start < infos.len() {
                let cluster_id = infos[g_start].cluster;
                let mut g_end = g_start + 1;
                while g_end < infos.len() && infos[g_end].cluster == cluster_id {
                    g_end += 1;
                }
                let cs = cluster_id as usize;
                let ns = cluster_starts
                    .iter()
                    .copied()
                    .find(|&s| s > cs)
                    .unwrap_or(run_text.len());
                let cluster_str = run_text.get(cs..ns).unwrap_or("");
                let chars: Vec<char> = cluster_str.chars().collect();
                let n = g_end - g_start;

                let mut assigned: Vec<String> = vec![String::new(); n];
                if n == 1 {
                    assigned[0] = cluster_str.to_owned();
                } else if n == chars.len() {
                    if is_run_rtl {
                        for k in 0..n {
                            assigned[k] = chars[n - 1 - k].to_string();
                        }
                    } else {
                        for k in 0..n {
                            assigned[k] = chars[k].to_string();
                        }
                    }
                } else {
                    let bases: String = chars
                        .iter()
                        .copied()
                        .filter(|c| !is_combining_mark(*c))
                        .collect();
                    let marks: Vec<char> = chars
                        .iter()
                        .copied()
                        .filter(|c| is_combining_mark(*c))
                        .collect();
                    let base_idx = (0..n)
                        .find(|&k| positions[g_start + k].x_advance > 0)
                        .unwrap_or(if is_run_rtl { n - 1 } else { 0 });
                    if !bases.is_empty() {
                        assigned[base_idx] = bases;
                    }
                    let mark_indices: Vec<usize> = (0..n).filter(|&k| k != base_idx).collect();
                    if !marks.is_empty() {
                        if mark_indices.len() == marks.len() {
                            for (mi, &g_idx) in mark_indices.iter().enumerate() {
                                let ch = if is_run_rtl {
                                    marks[marks.len() - 1 - mi]
                                } else {
                                    marks[mi]
                                };
                                assigned[g_idx] = ch.to_string();
                            }
                        } else if let Some(&first_m) = mark_indices.first() {
                            assigned[first_m] = marks.into_iter().collect();
                        } else {
                            assigned[base_idx].extend(marks);
                        }
                    }
                }

                for (k, cluster_text) in assigned.into_iter().enumerate() {
                    let idx = g_start + k;
                    let info = infos[idx];
                    let pos = positions[idx];
                    let old_gid = u16::try_from(info.glyph_id).unwrap_or(0);
                    total_adv_fu += i64::from(pos.x_advance);
                    glyphs.push(ShapedGlyph {
                        old_gid,
                        x_advance: pos.x_advance,
                        x_offset: pos.x_offset,
                        cluster_text,
                    });
                }

                g_start = g_end;
            }
        }
    }

    let width_pt = (total_adv_fu as f64) * font_size_pt / f64::from(upem.max(1));
    ShapedLine { glyphs, width_pt }
}

fn wrap_and_shape_lines(
    rb: &RbFace<'_>,
    upem: u16,
    font_size_pt: f64,
    text: &str,
    max_width_pt: f64,
    base_rtl: bool,
) -> Vec<ShapedLine> {
    let mut lines: Vec<ShapedLine> = Vec::new();
    for raw_para in text.split('\n') {
        let trimmed = raw_para.trim_end_matches('\r');
        if trimmed.trim().is_empty() {
            lines.push(ShapedLine {
                glyphs: Vec::new(),
                width_pt: 0.0,
            });
            continue;
        }
        let whole = shape_single_line(rb, upem, font_size_pt, trimmed, base_rtl);
        if whole.width_pt <= max_width_pt + 2.0 {
            lines.push(whole);
            continue;
        }

        let words: Vec<&str> = trimmed.split_whitespace().collect();
        if words.len() <= 1 {
            lines.push(whole);
            continue;
        }

        let mut current = words[0].to_owned();
        for &word in words.iter().skip(1) {
            let candidate = format!("{current} {word}");
            let probe = shape_single_line(rb, upem, font_size_pt, &candidate, base_rtl);
            if probe.width_pt <= max_width_pt {
                current = candidate;
            } else {
                lines.push(shape_single_line(rb, upem, font_size_pt, &current, base_rtl));
                current = word.to_owned();
            }
        }
        lines.push(shape_single_line(rb, upem, font_size_pt, &current, base_rtl));
    }
    lines
}

struct EmbeddedType0Font {
    font_id: ObjectId,
    gid_map: BTreeMap<u16, u16>,
    nom_advs: BTreeMap<u16, i32>,
}

fn embed_subset_type0_font(
    doc: &mut Document,
    font: &LoadedFont,
    lines: &[ShapedLine],
    ttf: &TtfFace<'_>,
) -> Result<EmbeddedType0Font, String> {
    let mut gids: Vec<u16> = vec![0];
    for line in lines {
        for g in &line.glyphs {
            gids.push(g.old_gid);
        }
    }
    gids.sort_unstable();
    gids.dedup();

    let remapper = subsetter::GlyphRemapper::new_from_glyphs(&gids);
    let subset_bytes = subsetter::subset(&font.bytes, font.face_index, &remapper)
        .map_err(|e| format!("TrueType subsetter failed: {e:?}"))?;

    let mut gid_map: BTreeMap<u16, u16> = BTreeMap::new();
    for &og in &gids {
        if let Some(ng) = remapper.get(og) {
            gid_map.insert(og, ng);
        }
    }

    let upem = f64::from(ttf.units_per_em().max(1));
    let scale = 1000.0 / upem;

    let mut widths: BTreeMap<u16, i64> = BTreeMap::new();
    let mut nom_advs: BTreeMap<u16, i32> = BTreeMap::new();
    let mut to_uni: BTreeMap<u16, String> = BTreeMap::new();
    for line in lines {
        for g in &line.glyphs {
            let ng = *gid_map.get(&g.old_gid).unwrap_or(&0);
            let nom_adv = *nom_advs.entry(g.old_gid).or_insert_with(|| {
                ttf.glyph_hor_advance(ttf_parser::GlyphId(g.old_gid))
                    .map(i32::from)
                    .unwrap_or(g.x_advance)
            });
            widths
                .entry(ng)
                .or_insert_with(|| (f64::from(nom_adv) * scale).round() as i64);
            if !g.cluster_text.is_empty() {
                to_uni.entry(ng).or_insert_with(|| g.cluster_text.clone());
            }
        }
    }

    let mut w_arr: Vec<Object> = Vec::with_capacity(widths.len() * 2);
    for (&ng, &w) in &widths {
        w_arr.push(Object::Integer(i64::from(ng)));
        w_arr.push(Object::Array(vec![Object::Integer(w)]));
    }

    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /PinPane-Vec-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(u16, String)> = to_uni.into_iter().collect();
    for chunk in entries.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (ng, txt) in chunk {
            let hex: String = txt.encode_utf16().map(|u| format!("{u:04X}")).collect();
            if !hex.is_empty() {
                cmap.push_str(&format!("<{ng:04X}> <{hex}>\n"));
            }
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    let mut cmap_stream = Stream::new(Dictionary::new(), cmap.into_bytes());
    let _ = cmap_stream.compress();
    let cmap_id = doc.add_object(Object::Stream(cmap_stream));

    let mut ff2_dict = Dictionary::new();
    ff2_dict.set("Length1", Object::Integer(subset_bytes.len() as i64));
    let mut ff2_stream = Stream::new(ff2_dict, subset_bytes);
    let _ = ff2_stream.compress();
    let ff2_id = doc.add_object(Object::Stream(ff2_stream));

    let base_name = format!("PINPNE+{}", font.tag);
    let gbox = ttf.global_bounding_box();
    let mut fd = Dictionary::new();
    fd.set("Type", Object::Name(b"FontDescriptor".to_vec()));
    fd.set("FontName", Object::Name(base_name.as_bytes().to_vec()));
    fd.set("Flags", Object::Integer(4));
    fd.set(
        "FontBBox",
        Object::Array(vec![
            Object::Integer((f64::from(gbox.x_min) * scale).round() as i64),
            Object::Integer((f64::from(gbox.y_min) * scale).round() as i64),
            Object::Integer((f64::from(gbox.x_max) * scale).round() as i64),
            Object::Integer((f64::from(gbox.y_max) * scale).round() as i64),
        ]),
    );
    fd.set("ItalicAngle", Object::Real(ttf.italic_angle()));
    fd.set(
        "Ascent",
        Object::Integer((f64::from(ttf.ascender()) * scale).round() as i64),
    );
    fd.set(
        "Descent",
        Object::Integer((f64::from(ttf.descender()) * scale).round() as i64),
    );
    fd.set(
        "CapHeight",
        Object::Integer((f64::from(ttf.ascender()) * scale * 0.85).round() as i64),
    );
    fd.set("StemV", Object::Integer(80));
    fd.set("FontFile2", Object::Reference(ff2_id));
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
    cid_font.set("BaseFont", Object::Name(base_name.as_bytes().to_vec()));
    cid_font.set("CIDSystemInfo", Object::Dictionary(cid_sys));
    cid_font.set("FontDescriptor", Object::Reference(fd_id));
    cid_font.set("CIDToGIDMap", Object::Name(b"Identity".to_vec()));
    cid_font.set("DW", Object::Integer(500));
    cid_font.set("W", Object::Array(w_arr));
    let cid_id = doc.add_object(Object::Dictionary(cid_font));

    let mut type0 = Dictionary::new();
    type0.set("Type", Object::Name(b"Font".to_vec()));
    type0.set("Subtype", Object::Name(b"Type0".to_vec()));
    type0.set("BaseFont", Object::Name(base_name.as_bytes().to_vec()));
    type0.set("Encoding", Object::Name(b"Identity-H".to_vec()));
    type0.set(
        "DescendantFonts",
        Object::Array(vec![Object::Reference(cid_id)]),
    );
    type0.set("ToUnicode", Object::Reference(cmap_id));
    let type0_id = doc.add_object(Object::Dictionary(type0));
    Ok(EmbeddedType0Font {
        font_id: type0_id,
        gid_map,
        nom_advs,
    })
}

pub struct VectorTextSpec<'a> {
    pub text: &'a str,
    pub font_family: &'a str,
    pub orig_font_name: Option<&'a str>,
    pub font_size_pt: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub color_rgb: [f32; 3],
    pub fill_rgb: Option<[f32; 3]>,
    pub border_rgb: Option<[f32; 3]>,
    pub border_width_pt: f64,
    pub opacity: f32,
    pub align: &'a str,
    pub direction: &'a str,
    pub line_height: f64,
    /// Target PDF bounding box `[x0, y0, x1, y1]`.
    pub target_rect: [f64; 4],
    /// Page box `[bx0, by0, bx1, by1]` for safe clamping.
    pub page_box: [f64; 4],
    /// Optional exact baseline anchor `(origin_x, right_x, baseline_y)` when unmoved.
    pub exact_anchor: Option<(f64, f64, f64)>,
}

fn has_rtl_chars(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x0590..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
        )
    })
}

pub struct VectorRenderOutput {
    pub font_id: ObjectId,
    pub font_res_name: String,
    pub gs_id: Option<(String, ObjectId)>,
    pub ops: String,
    pub content_height_pt: f64,
}

/// Renders `spec` into 100% vector PDF operators + a subsetted Type0 `CIDFontType2` object.
pub fn build_vector_text_ops(
    doc: &mut Document,
    spec: &VectorTextSpec<'_>,
    font_seq: &mut usize,
    gs_seq: &mut usize,
) -> Result<VectorRenderOutput, String> {
    let trimmed = spec.text.trim();
    if trimmed.is_empty() {
        return Err("Empty vector text".to_owned());
    }

    let font = resolve_font_for_text(
        spec.font_family,
        spec.orig_font_name,
        spec.bold,
        spec.italic,
        trimmed,
    )
    .ok_or_else(|| "No system TrueType font available for vector PDF rendering".to_owned())?;

    let ttf = TtfFace::parse(&font.bytes, font.face_index)
        .map_err(|e| format!("Failed parsing resolved TTF: {e}"))?;
    let rb = RbFace::from_slice(&font.bytes, font.face_index)
        .ok_or_else(|| "Failed creating rustybuzz face".to_owned())?;

    let upem = ttf.units_per_em().max(1);
    let fs = spec.font_size_pt.clamp(5.0, 144.0);
    let lh_mult = spec.line_height.clamp(1.05, 2.2);
    let line_step = fs * lh_mult;
    let base_rtl = match spec.direction {
        "rtl" => true,
        "ltr" => false,
        _ => has_rtl_chars(trimmed),
    };

    let page_w = (spec.page_box[2] - spec.page_box[0]).max(72.0);
    let box_pad = if spec.exact_anchor.is_none() {
        if spec.fill_rgb.is_some() || spec.border_rgb.is_some() {
            3.5
        } else {
            1.5
        }
    } else {
        0.0
    };
    let max_wrap_w = if let Some((ox, rx, _)) = spec.exact_anchor {
        let orig_w = (rx - ox).max(24.0);
        let page_inner_w = (page_w - 36.0).max(72.0);
        if orig_w < page_inner_w * 0.52 {
            // Multi-column or narrow table cell: wrap strictly inside column boundary (+ small slack).
            let col_cap = orig_w + fs * 1.25;
            if base_rtl || spec.align == "right" {
                col_cap.min(rx - (spec.page_box[0] + 18.0)).max(orig_w)
            } else {
                col_cap.min((spec.page_box[2] - 18.0) - ox).max(orig_w)
            }
        } else if base_rtl || spec.align == "right" {
            (rx - (spec.page_box[0] + 18.0)).max(orig_w).max(48.0)
        } else {
            ((spec.page_box[2] - 18.0) - ox).max(orig_w).max(48.0)
        }
    } else {
        (spec.target_rect[2] - spec.target_rect[0] - box_pad * 2.0)
            .clamp(24.0, (page_w - 24.0).max(24.0))
    };

    let lines = wrap_and_shape_lines(&rb, upem, fs, trimmed, max_wrap_w, base_rtl);
    if lines.is_empty() {
        return Err("Shaper produced zero lines".to_owned());
    }

    let EmbeddedType0Font {
        font_id,
        gid_map,
        nom_advs,
    } = embed_subset_type0_font(doc, &font, &lines, &ttf)?;
    let font_res_name = format!("PinVecF{}", *font_seq);
    *font_seq += 1;

    let mut gs_id: Option<(String, ObjectId)> = None;
    let mut gs_prefix = String::new();
    if spec.opacity < 0.99 {
        let mut gs = Dictionary::new();
        gs.set("Type", Object::Name(b"ExtGState".to_vec()));
        gs.set("ca", Object::Real(spec.opacity.clamp(0.05, 1.0)));
        gs.set("CA", Object::Real(spec.opacity.clamp(0.05, 1.0)));
        let id = doc.add_object(Object::Dictionary(gs));
        let gs_name = format!("PinGS{}", *gs_seq);
        *gs_seq += 1;
        gs_prefix = format!("/{gs_name} gs ");
        gs_id = Some((gs_name, id));
    }

    let ascent_pt = (f64::from(ttf.ascender()) / f64::from(upem)) * fs;
    let needed_h = (lines.len() as f64) * line_step + box_pad * 2.0 + (fs * 0.25);
    let orig_box_h = (spec.target_rect[3] - spec.target_rect[1]).max(fs);
    let content_height_pt = if spec.exact_anchor.is_none() {
        orig_box_h.max(needed_h)
    } else {
        needed_h
    };

    let mut ops = format!("q {gs_prefix}");

    // Optional background fill and/or border rectangle
    if spec.fill_rgb.is_some() || spec.border_rgb.is_some() {
        let r = spec.target_rect;
        let rw = (r[2] - r[0]).max(4.0);
        let rh = if spec.exact_anchor.is_none() {
            content_height_pt
        } else {
            orig_box_h
        };
        let rect_y0 = r[3] - rh;
        let bw = spec.border_width_pt.clamp(0.5, 8.0);
        let inset = if spec.border_rgb.is_some() {
            (bw * 0.5).min(rw * 0.25).min(rh * 0.25)
        } else {
            0.0
        };
        let rx0 = r[0] + inset;
        let ry0 = rect_y0 + inset;
        let irw = (rw - 2.0 * inset).max(1.0);
        let irh = (rh - 2.0 * inset).max(1.0);
        match (spec.fill_rgb, spec.border_rgb) {
            (Some(bg), Some(bd)) => {
                ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg {:.4} {:.4} {:.4} RG {bw:.2} w {rx0:.2} {ry0:.2} {irw:.2} {irh:.2} re B ",
                    bg[0], bg[1], bg[2], bd[0], bd[1], bd[2]
                ));
            }
            (Some(bg), None) => {
                ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} rg {rx0:.2} {ry0:.2} {irw:.2} {irh:.2} re f ",
                    bg[0], bg[1], bg[2]
                ));
            }
            (None, Some(bd)) => {
                ops.push_str(&format!(
                    "{:.4} {:.4} {:.4} RG {bw:.2} w {rx0:.2} {ry0:.2} {irw:.2} {irh:.2} re S ",
                    bd[0], bd[1], bd[2]
                ));
            }
            (None, None) => {}
        }
    }

    let rgb = spec.color_rgb;
    let first_baseline_y = if let Some((_, _, by)) = spec.exact_anchor {
        by
    } else {
        spec.target_rect[3] - box_pad - ascent_pt.max(fs * 0.8)
    };

    for (li, line) in lines.iter().enumerate() {
        if line.glyphs.is_empty() {
            continue;
        }
        let baseline_y = first_baseline_y - (li as f64) * line_step;
        let start_x = if let Some((ox, rx, _)) = spec.exact_anchor {
            match spec.align {
                "right" => (rx - line.width_pt).max(spec.page_box[0] + 12.0),
                "center" => ((ox + rx) * 0.5 - line.width_pt * 0.5).max(spec.page_box[0] + 12.0),
                _ => ox.min((spec.page_box[2] - 12.0 - line.width_pt).max(spec.page_box[0] + 12.0)),
            }
        } else {
            let r = spec.target_rect;
            let inner_l = r[0] + box_pad;
            let inner_r = (r[2] - box_pad).max(inner_l + 4.0);
            let inner_w = inner_r - inner_l;
            match spec.align {
                "right" => (inner_r - line.width_pt).max(inner_l),
                "center" => inner_l + (inner_w - line.width_pt) * 0.5,
                _ => inner_l,
            }
        };

        let scale_1000 = 1000.0 / f64::from(upem.max(1));
        let needs_precise = line.glyphs.iter().any(|g| {
            let nom = *nom_advs.get(&g.old_gid).unwrap_or(&g.x_advance);
            g.x_offset != 0 || (g.x_advance - nom).abs() > 1
        });

        if !needs_precise {
            let mut hex = String::with_capacity(line.glyphs.len() * 4);
            for g in &line.glyphs {
                let ng = *gid_map.get(&g.old_gid).unwrap_or(&0);
                hex.push_str(&format!("{ng:04X}"));
            }
            ops.push_str(&format!(
                "BT /{font_res_name} {fs:.2} Tf {:.4} {:.4} {:.4} rg {start_x:.2} {baseline_y:.2} Td <{hex}> Tj ET ",
                rgb[0], rgb[1], rgb[2]
            ));
        } else {
            // Emit ONE single `[...] TJ` per line with horizontal x_offset & kerning adjustments
            // (no `Ts` or `/ActualText` splits) so PDFium preserves 100% logical RTL Ctrl+F.
            let mut tj_buf = String::with_capacity(line.glyphs.len() * 8);
            let mut hex_run = String::new();
            let flush_hex = |tj: &mut String, hr: &mut String| {
                if !hr.is_empty() {
                    tj.push('<');
                    tj.push_str(hr);
                    tj.push('>');
                    hr.clear();
                }
            };
            for g in &line.glyphs {
                let ng = *gid_map.get(&g.old_gid).unwrap_or(&0);
                let nom = *nom_advs.get(&g.old_gid).unwrap_or(&g.x_advance);
                let pre_1000 = -(f64::from(g.x_offset) * scale_1000);
                let post_1000 = f64::from(g.x_offset + nom - g.x_advance) * scale_1000;

                if pre_1000.abs() > 0.5 {
                    flush_hex(&mut tj_buf, &mut hex_run);
                    tj_buf.push_str(&format!(" {pre_1000:.1} "));
                }
                hex_run.push_str(&format!("{ng:04X}"));
                if post_1000.abs() > 0.5 {
                    flush_hex(&mut tj_buf, &mut hex_run);
                    tj_buf.push_str(&format!(" {post_1000:.1} "));
                }
            }
            flush_hex(&mut tj_buf, &mut hex_run);
            ops.push_str(&format!(
                "BT /{font_res_name} {fs:.2} Tf {:.4} {:.4} {:.4} rg {start_x:.2} {baseline_y:.2} Td [{tj_buf}] TJ ET ",
                rgb[0], rgb[1], rgb[2]
            ));
        }

        let lw = (fs * 0.065).clamp(0.6, 3.5);
        if spec.underline {
            let uy = baseline_y - fs * 0.12;
            ops.push_str(&format!(
                "{:.4} {:.4} {:.4} RG {lw:.2} w {start_x:.2} {uy:.2} m {:.2} {uy:.2} l S ",
                rgb[0],
                rgb[1],
                rgb[2],
                start_x + line.width_pt
            ));
        }
        if spec.strikethrough {
            let sy = baseline_y + fs * 0.28;
            ops.push_str(&format!(
                "{:.4} {:.4} {:.4} RG {lw:.2} w {start_x:.2} {sy:.2} m {:.2} {sy:.2} l S ",
                rgb[0],
                rgb[1],
                rgb[2],
                start_x + line.width_pt
            ));
        }
    }

    ops.push_str("Q\n");
    Ok(VectorRenderOutput {
        font_id,
        font_res_name,
        gs_id,
        ops,
        content_height_pt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn surgical_strip_preserves_adjacent_span_at_right_edge() -> Result<(), String> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let stream_bytes = b"BT /F1 12 Tf 1 0 0 1 100 500 Tm (TargetSpan) Tj ET\nBT /F1 12 Tf 1 0 0 1 200 500 Tm (AdjacentSibling) Tj ET\n".to_vec();
        let content_id = doc.add_object(Stream::new(Dictionary::new(), stream_bytes));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Contents" => content_id,
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Count" => 1,
                "Kids" => vec![page_id.into()],
            }),
        );
        let region = TargetStripRegion {
            pdf_rect: [100.0, 496.0, 200.0, 512.0],
            baseline_y_pt: Some(500.0),
            font_size_pt: Some(12.0),
        };
        let hits = surgical_strip_page_text(&mut doc, page_id, &[region])?;
        assert_eq!(hits, vec![1], "only TargetSpan should be stripped");
        let after = String::from_utf8_lossy(&doc.get_page_content(page_id)).into_owned();
        assert!(!after.contains("TargetSpan"), "TargetSpan must be removed");
        assert!(
            after.contains("AdjacentSibling"),
            "AdjacentSibling starting right at r[2]=200 must stay 100% intact"
        );
        Ok(())
    }

    #[test]
    fn shape_arabic_word_with_shadda_maps_both_mark_and_base_letter() -> Result<(), String> {
        let Some(font) = resolve_font_for_text("Segoe UI", None, false, false, "المحدّث") else {
            return Ok(());
        };
        let ttf = TtfFace::parse(&font.bytes, font.face_index).map_err(|e| e.to_string())?;
        let rb = RbFace::from_slice(&font.bytes, font.face_index)
            .ok_or_else(|| "rb face failed".to_owned())?;
        let shaped = shape_single_line(&rb, ttf.units_per_em(), 14.0, "المحدّث", true);
        let combined: String = shaped.glyphs.iter().map(|g| g.cluster_text.as_str()).collect();
        assert!(
            combined.contains('\u{062F}'),
            "base letter د (U+062F) must have a ToUnicode mapping"
        );
        assert!(
            combined.contains('\u{0651}'),
            "combining mark shadda ّ (U+0651) must have a ToUnicode mapping"
        );
        Ok(())
    }
}
