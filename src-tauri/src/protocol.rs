use std::fs;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use doc_core::DocumentFormat;
use tauri::Manager;
#[cfg(windows)]
use tauri::http::HeaderValue;
use tauri::http::{Request, Response, StatusCode};

use crate::state::AppState;

type ProtocolTask = Box<dyn FnOnce() + Send>;

/// What waits to be answered. The newest comes first: after a fast scroll it is the page
/// being looked at, and the ones before it are already gone from the screen.
#[derive(Default)]
struct Waiting {
    tasks: Mutex<Vec<ProtocolTask>>,
    added: Condvar,
}

impl Waiting {
    fn add(&self, task: ProtocolTask) {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner).push(task);
        self.added.notify_one();
    }

    fn next(&self) -> ProtocolTask {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(task) = tasks.pop() {
                return task;
            }
            tasks = self.added.wait(tasks).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Answers on four threads, or on the caller's when Windows gives none.
fn execute(task: ProtocolTask) {
    static WAITING: OnceLock<Option<Arc<Waiting>>> = OnceLock::new();
    let waiting = WAITING.get_or_init(|| {
        let waiting = Arc::new(Waiting::default());
        let started = (0..4).filter(|idx| {
            let waiting = Arc::clone(&waiting);
            std::thread::Builder::new()
                .name(format!("pinpane-proto-{idx}"))
                .spawn(move || loop {
                    waiting.next()();
                })
                .is_ok()
        });
        (started.count() > 0).then_some(waiting)
    });
    match waiting {
        Some(waiting) => waiting.add(task),
        None => task(),
    }
}

/// Serve rendered PDF/Office frames and local images over `pinpane://` / `http://pinpane.localhost`
/// asynchronously via a reusable 4-worker pool without OS thread churn or Base64 overhead.
pub fn handle_protocol_request(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let app_handle = ctx.app_handle().clone();
    let uri = request.uri().clone();

    execute(Box::new(move || {
        let response = build_frame_response(&app_handle, &uri);
        responder.respond(response);
    }));
}

fn build_frame_response(app: &tauri::AppHandle, uri: &tauri::http::Uri) -> Response<Vec<u8>> {
    #[cfg(windows)]
    if let Some(id) = uri.path().strip_prefix("/quick/") {
        return match id.parse().ok().and_then(|id| crate::quick::preview_png(app, id)) {
            Some(png) => ok_binary_response("image/png", png),
            None => error_response(StatusCode::NOT_FOUND, "no such preview"),
        };
    }
    if let Some(id) = uri.path().strip_prefix("/peek/") {
        return match crate::library::peek_png(id) {
            Some(png) => ok_binary_response("image/png", png.to_vec()),
            None => error_response(StatusCode::NOT_FOUND, "no such preview"),
        };
    }
    #[cfg(windows)]
    if uri.path() == "/print" {
        let mut page = ok_binary_response("text/html; charset=utf-8", crate::print::current_page());
        // Pictures on the internet stay out: printing must not contact anyone.
        page.headers_mut().insert(
            "Content-Security-Policy",
            HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src data:"),
        );
        return page;
    }

    let Some((doc_id, page_index, width_px, rotation_deg, hide_annots)) =
        parse_frame_route(uri)
    else {
        return error_response(StatusCode::BAD_REQUEST, "invalid frame URI");
    };

    let state = app.state::<AppState>();
    let entry = match state.get_entry(&doc_id) {
        Ok(e) => e,
        Err(err) => return error_response(StatusCode::NOT_FOUND, &err.to_string()),
    };

    if entry.meta.format == DocumentFormat::Image {
        return match read_image(&entry.original_path, MAX_IMAGE_BYTES) {
            Ok(bytes) => ok_binary_response(guess_image_mime(&entry.original_path), bytes),
            Err((status, detail)) => error_response(status, &detail),
        };
    }

    if entry.render_pdf_path.is_none() {
        return error_response(StatusCode::BAD_REQUEST, "document has no rasterized frames");
    }

    match state.pdf_actor.render_page_with_options(
        doc_id,
        page_index,
        width_px,
        rotation_deg,
        !hide_annots,
    ) {
        Ok(frame) => ok_binary_response(&frame.mime, frame.data.to_vec()),
        Err(err) => error_response(StatusCode::INTERNAL_SERVER_ERROR, &err.to_string()),
    }
}

/// A picture is held whole on its way to the page. `imageLoadError` in the interface names this size.
const MAX_IMAGE_BYTES: u64 = 64 << 20;

fn read_image(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, (StatusCode, String)> {
    let failed = |err: std::io::Error| (StatusCode::INTERNAL_SERVER_ERROR, err.to_string());
    if fs::metadata(path).map_err(failed)?.len() > limit {
        return Err((StatusCode::PAYLOAD_TOO_LARGE, "picture is too large".to_owned()));
    }
    fs::read(path).map_err(failed)
}

fn parse_frame_route(uri: &tauri::http::Uri) -> Option<(String, usize, u32, u16, bool)> {
    let raw_segments: Vec<&str> = uri
        .path()
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    let segments = match uri.host() {
        Some("frame") => raw_segments.as_slice(),
        _ => match raw_segments.first().copied() {
            Some("frame") => &raw_segments[1..],
            _ => return None,
        },
    };

    if segments.len() < 3 {
        return None;
    }

    let doc_id = segments[0].to_owned();
    let page_index = segments[1].parse::<usize>().ok()?;
    let width_px = segments[2].parse::<u32>().ok()?;
    let mut rotation_deg = 0u16;
    let mut hide_annots = false;

    if let Some(q) = uri.query() {
        for pair in q.split('&') {
            // `gen` only makes a new address after a change.
            if let Some(val) = pair.strip_prefix("rot=")
                && let Ok(parsed) = val.parse::<u16>()
            {
                rotation_deg = parsed;
            } else if let Some(val) = pair.strip_prefix("hideAnnots=") {
                hide_annots = val == "1" || val.eq_ignore_ascii_case("true");
            }
        }
    }

    Some((doc_id, page_index, width_px, rotation_deg, hide_annots))
}

fn guess_image_mime(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        _ => "image/png",
    }
}

fn ok_binary_response(mime: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::OK)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("Access-Control-Allow-Origin", "*")
        .body(body)
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn error_response(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header("Content-Type", "text/plain; charset=utf-8")
        .header("Access-Control-Allow-Origin", "*")
        .body(msg.as_bytes().to_vec())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_picture_is_drawn_first() {
        let queue = Waiting::default();
        let drawn = Arc::new(Mutex::new(Vec::new()));
        for page in 1..=3 {
            let drawn = Arc::clone(&drawn);
            queue.add(Box::new(move || drawn.lock().unwrap_or_else(PoisonError::into_inner).push(page)));
        }
        for _ in 0..3 {
            queue.next()();
        }
        assert_eq!(*drawn.lock().unwrap_or_else(PoisonError::into_inner), [3, 2, 1]);
    }

    #[test]
    fn pictures_over_the_limit_are_refused() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane-image-limit-{}", std::process::id()));
        fs::write(&path, [0u8; 10])?;
        let (fits, over) = (read_image(&path, 10), read_image(&path, 9));
        fs::remove_file(&path)?;
        assert_eq!(fits.map(|bytes| bytes.len()), Ok(10));
        assert_eq!(over.map_err(|(status, _)| status), Err(StatusCode::PAYLOAD_TOO_LARGE));
        Ok(())
    }

    #[test]
    fn parses_both_windows_localhost_and_custom_scheme_routes()
    -> Result<(), Box<dyn std::error::Error>> {
        let win_uri: tauri::http::Uri =
            "http://pinpane.localhost/frame/doc-1/4/1200?gen=9&rot=90".parse()?;
        assert_eq!(
            parse_frame_route(&win_uri),
            Some(("doc-1".to_owned(), 4, 1200, 90, false))
        );

        let unix_uri: tauri::http::Uri =
            "pinpane://localhost/frame/doc-2/0/800?gen=3&rot=180&hideAnnots=1".parse()?;
        assert_eq!(
            parse_frame_route(&unix_uri),
            Some(("doc-2".to_owned(), 0, 800, 180, true))
        );

        let direct_uri: tauri::http::Uri = "pinpane://frame/doc-3/2/960".parse()?;
        assert_eq!(
            parse_frame_route(&direct_uri),
            Some(("doc-3".to_owned(), 2, 960, 0, false))
        );
        Ok(())
    }
}
