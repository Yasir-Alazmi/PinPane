#![forbid(unsafe_code)]

use std::io::{self, BufRead, BufWriter, Write};
use std::process::ExitCode;

use engine_office::OfficeEngine;
use pack_sdk::{
    OFFICE_PACK_ID, OfficeConvertResult, OfficeExtractTextResult, PROTOCOL_VERSION, PackHandshake,
    PackMethod, PackRequest, PackResponse,
};

fn build_handshake() -> PackHandshake {
    PackHandshake {
        pack_id: OFFICE_PACK_ID.to_owned(),
        pack_version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: PROTOCOL_VERSION,
        capabilities: vec![
            "inspect".to_owned(),
            "convertToPdf".to_owned(),
            "extractText".to_owned(),
        ],
        supported_extensions: vec![
            "docx".to_owned(),
            "pptx".to_owned(),
            "doc".to_owned(),
            "ppt".to_owned(),
        ],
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
        PackMethod::OfficeInspect { doc_id, path } => {
            let engine = OfficeEngine::new(std::env::temp_dir().join("pinpane-office-noop"));
            match engine.inspect(&doc_id, &path) {
                Ok(meta) => match serde_json::to_value(meta) {
                    Ok(val) => (PackResponse::success(req.id, val), false),
                    Err(err) => (
                        PackResponse::err(req.id, "serialization_error", err.to_string()),
                        false,
                    ),
                },
                Err(err) => (PackResponse::err(req.id, "inspect_failed", err.to_string()), false),
            }
        }
        PackMethod::OfficeConvertToPdf {
            path,
            cache_dir,
            config,
        } => {
            let engine = OfficeEngine::new(cache_dir);
            match engine.convert_to_cached_pdf_with_options(&path, &config) {
                Ok(pdf_path) => match serde_json::to_value(OfficeConvertResult { pdf_path }) {
                    Ok(val) => (PackResponse::success(req.id, val), false),
                    Err(err) => (
                        PackResponse::err(req.id, "serialization_error", err.to_string()),
                        false,
                    ),
                },
                Err(err) => (PackResponse::err(req.id, "convert_failed", err.to_string()), false),
            }
        }
        PackMethod::OfficeExtractText { path } => {
            let engine = OfficeEngine::new(std::env::temp_dir().join("pinpane-office-noop"));
            match engine.extract_text_fallback(&path) {
                Ok(text) => match serde_json::to_value(OfficeExtractTextResult { text }) {
                    Ok(val) => (PackResponse::success(req.id, val), false),
                    Err(err) => (
                        PackResponse::err(req.id, "serialization_error", err.to_string()),
                        false,
                    ),
                },
                Err(err) => (
                    PackResponse::err(req.id, "extract_text_failed", err.to_string()),
                    false,
                ),
            }
        }
        PackMethod::Shutdown => (
            PackResponse::success(req.id, serde_json::json!({ "shuttingDown": true })),
            true,
        ),
        // Open-ended, so that a new message for another add-on does not change this one.
        _ => (
            PackResponse::err(req.id, "unsupported", "This add-on does not do that"),
            false,
        ),
    }
}

fn run() -> ExitCode {
    if std::env::args_os().skip(1).any(|arg| arg == "--healthcheck") {
        let stdout = io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        if let Err(err) = write_json_line(&mut out, &build_handshake()) {
            eprintln!("pinpane-pack-office healthcheck write failed: {err}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut writer = BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(err) => {
                eprintln!("pinpane-pack-office stdin read failed: {err}");
                break;
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req: PackRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(err) => {
                let err_resp = PackResponse::err(0, "invalid_request", format!("Bad JSON-RPC line: {err}"));
                if let Err(write_err) = write_json_line(&mut writer, &err_resp) {
                    eprintln!("pinpane-pack-office stdout write failed: {write_err}");
                    break;
                }
                continue;
            }
        };

        let (resp, should_exit) = handle_request(req);
        if let Err(err) = write_json_line(&mut writer, &resp) {
            eprintln!("pinpane-pack-office stdout write failed: {err}");
            break;
        }
        if should_exit {
            break;
        }
    }

    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    run()
}
