//! The quick wheel: a round window beside the pointer that previews dragged files and converts
//! them. Rust owns the whole state; the page in `quick.html` only draws the last `View` it got.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use convert::{Addon, Engines, Kind, Target, is_extra, kind_of, needs_addon};
use doc_core::{DocError, DocResult, DocumentFormat};
use overlay_os::MonitorBounds;
use overlay_os::drag::{DragEvent, DropEvent};
use overlay_os::drag_windows::{
    DragWatcher, DropSurface, cursor_position, hide_window, show_round_topmost,
};
use pack_sdk::{OFFICE_PACK_ID, PDF_EDITOR_PACK_ID};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

use crate::settings::PinPaneSettings;
use crate::state::AppState;
use crate::{explorer, main_window, print, thumbnails};

pub const LABEL: &str = "quick";

/// Window size in logical pixels; `Wheel.svelte` draws in a box of the same size.
const DIAMETER: f64 = 340.0;
/// Radius of the preview circle as a share of the window's; matches `Wheel.svelte`.
const CENTER_SHARE: f64 = 94.0 / 170.0;
/// Explorer starts PinPane once per selected file; launches this close together are one request.
const SAME_REQUEST: Duration = Duration::from_millis(1500);
/// Lets the start of the app itself finish first.
const WARM_UP_AFTER: Duration = Duration::from_secs(2);
const IDLE_BEFORE_UNLOAD: Duration = Duration::from_secs(60);
/// Someone who converts one file often converts another, and building the page again is what makes
/// the wheel late.
const IDLE_AFTER_USE: Duration = Duration::from_secs(10 * 60);
const RESULT_WITHOUT_FOCUS: Duration = Duration::from_secs(8);
const PREVIEW_WIDTH_PX: u32 = 360;
const MAX_PREVIEW_IMAGE_BYTES: u64 = 60 * 1024 * 1024;
const MAX_PREVIEW_SHEET_BYTES: u64 = 5 * 1024 * 1024;
const PREVIEW_TEXT_BYTES: u64 = 64 * 1024;
const PREVIEW_ROWS: usize = 12;
const PREVIEW_COLUMNS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum Phase {
    Choose,
    /// The files were dropped on the bin; waits for a yes.
    Confirm,
    Busy { percent: usize },
    /// `nameless`: letters a PDF draws without saying which they are.
    Done { name: String, nameless: usize },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "text")]
enum Preview {
    None,
    /// The page loads it from `pinpane://…/quick/<session id>`.
    Image,
    Text(String),
    /// Needs the Office pack to run first, so it waits for a click.
    Office,
    Locked,
    /// Lives only in the cloud; reading it would start a download.
    Cloud,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Segment {
    target: Target,
    /// The add-on this format still waits for.
    needs_pack: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    id: u64,
    name: String,
    badge: String,
    count: usize,
    segments: Vec<Segment>,
    hover: Option<Zone>,
    phase: Phase,
    preview: Preview,
    /// The format being made, from the moment it is chosen.
    chosen: Option<Target>,
    language: String,
    dark: bool,
}

struct Session {
    view: View,
    paths: Vec<PathBuf>,
    outputs: Vec<PathBuf>,
    preview_png: Vec<u8>,
    cancel: Arc<AtomicBool>,
    opened: Instant,
    /// Follows a drag that has not been dropped yet.
    dragging: bool,
}

pub struct QuickState {
    watcher: DragWatcher,
    paused: AtomicBool,
    session: Mutex<Option<Session>>,
    seq: AtomicU64,
    /// The wheel's page has asked for its first view, so it can draw.
    page_ready: AtomicBool,
    /// The wheel has been open since its page was built.
    used: AtomicBool,
}

thread_local! {
    /// Lives on the UI thread, which owns its window.
    static SURFACE: RefCell<Option<DropSurface>> = const { RefCell::new(None) };
}

/// Half the angle of the two fixed places on the ring: cancel at the top, the bin at the bottom.
/// `FIXED` in `Wheel.svelte` is the same.
const FIXED: f64 = std::f64::consts::PI / 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Zone {
    Center,
    Cancel,
    Trash,
    Segment(usize),
}

/// The formats run clockwise from the top: the first half down the right side, the rest up the
/// left, in Arabic as well.
fn zone_at(x: f64, y: f64, segments: usize) -> Zone {
    use std::f64::consts::{PI, TAU};
    if !(CENTER_SHARE..=1.0).contains(&x.hypot(y)) {
        return Zone::Center;
    }
    let angle = x.atan2(-y).rem_euclid(TAU);
    if !(FIXED..TAU - FIXED).contains(&angle) {
        return Zone::Cancel;
    }
    if (angle - PI).abs() < FIXED {
        return Zone::Trash;
    }
    let right = segments.div_ceil(2);
    let (first, count, start) =
        if angle < PI { (0, right, FIXED) } else { (right, segments - right, PI + FIXED) };
    if count == 0 {
        return Zone::Center;
    }
    let step = ((angle - start) / (PI - 2.0 * FIXED) * count as f64) as usize;
    Zone::Segment(first + step.min(count - 1))
}

/// Keep the whole wheel on the monitor under the pointer, at that monitor's scale.
fn place(at: (i32, i32), monitors: &[MonitorBounds]) -> ((i32, i32), i32) {
    let inside = |m: &&MonitorBounds| {
        let a = m.work_area;
        (a.x..a.x + a.width).contains(&at.0) && (a.y..a.y + a.height).contains(&at.1)
    };
    let Some(m) = monitors.iter().find(inside).or_else(|| monitors.first()) else {
        return (at, DIAMETER as i32);
    };
    let diameter = (DIAMETER * m.scale_factor).round() as i32;
    let half = diameter / 2;
    let fit = |v: i32, start: i32, len: i32| v.min(start + len - half).max(start + half);
    let a = m.work_area;
    ((fit(at.0, a.x, a.width), fit(at.1, a.y, a.height)), diameter)
}

impl QuickState {
    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
}

pub fn setup(app: &AppHandle) -> std::io::Result<()> {
    let handle = app.clone();
    let watcher = DragWatcher::start(move |event| match event {
        DragEvent::Started => prepare(&handle),
        DragEvent::Triggered { x, y } => {
            let app = handle.clone();
            let _ = handle.run_on_main_thread(move || open_surface(&app, (x, y)));
        }
        // Our surface stays until the button is up, so that letting go still does nothing.
        DragEvent::Cancelled => {
            end_session(&handle);
            later(&handle, |app| {
                SURFACE.with(|slot| slot.borrow().as_ref().map(|s| s.set_loading(false)));
                hide_wheel(app);
            });
        }
        DragEvent::Ended => {
            // The drop itself arrives through OLE at about the same moment; let it go first.
            std::thread::sleep(Duration::from_millis(300));
            if handle.state::<QuickState>().lock().as_ref().is_none_or(|s| s.dragging) {
                close(&handle);
            }
        }
    })?;
    app.manage(QuickState {
        watcher,
        paused: AtomicBool::new(false),
        session: Mutex::new(None),
        seq: AtomicU64::new(1),
        page_ready: AtomicBool::new(false),
        used: AtomicBool::new(false),
    });
    if let Ok(settings) = app.state::<AppState>().read_settings() {
        apply_settings(app, &settings);
        if settings.wheel_enabled {
            warm_up(app);
        }
    }
    Ok(())
}

pub fn apply_settings(app: &AppHandle, settings: &PinPaneSettings) {
    // Settings can change while the app is still starting.
    let Some(quick) = app.try_state::<QuickState>() else {
        return;
    };
    let active = settings.wheel_enabled && !quick.is_paused();
    quick.watcher.set_trigger(active.then_some(settings.wheel_trigger));
    explorer::sync(app, settings);
    thumbnails::sync(app, settings);
}

pub fn toggle_pause(app: &AppHandle) {
    app.state::<QuickState>().paused.fetch_xor(true, Ordering::SeqCst);
    if let Ok(settings) = app.state::<AppState>().read_settings() {
        apply_settings(app, &settings);
    }
}

/// Queue work for the UI thread. Going through another thread guarantees it runs after the
/// current OLE callback, which must not destroy its own window.
fn later(app: &AppHandle, work: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || work(&handle));
    });
}

fn drop_surface() {
    SURFACE.with(|slot| drop(slot.take()));
}

fn open_surface(app: &AppHandle, at: (i32, i32)) {
    if app.state::<QuickState>().lock().as_ref().is_some_and(|s| matches!(s.view.phase, Phase::Busy { .. })) {
        return;
    }
    let (center, diameter) = place(at, &overlay_os::connected_monitors());
    let dark = app.state::<AppState>().read_settings().unwrap_or_default().is_dark();
    let handle = app.clone();
    drop_surface();
    let on_event = move |ev| on_drop_event(&handle, ev, center, diameter);
    match DropSurface::show(center, diameter, dark, on_event) {
        Ok(surface) => SURFACE.with(|slot| *slot.borrow_mut() = Some(surface)),
        Err(err) => tracing::warn!(error = %err, "quick wheel could not open"),
    }
}

fn on_drop_event(app: &AppHandle, event: DropEvent, center: (i32, i32), diameter: i32) {
    let quick = app.state::<QuickState>();
    match event {
        DropEvent::Enter(paths) => {
            if begin(app, paths, true) {
                if !quick.page_ready.load(Ordering::SeqCst) {
                    SURFACE.with(|slot| slot.borrow().as_ref().map(|s| s.set_loading(true)));
                }
                show_window(app, center, diameter, false);
            } else {
                close(app);
            }
        }
        DropEvent::Over(x, y) => {
            let mut session = quick.lock();
            if let Some(s) = session.as_mut() {
                let hover = match zone_at(x, y, s.view.segments.len()) {
                    Zone::Center => None,
                    zone => Some(zone),
                };
                if s.view.hover != hover {
                    s.view.hover = hover;
                    emit(app, &s.view);
                }
            }
        }
        DropEvent::Leave => close(app),
        DropEvent::Drop(x, y) => {
            later(app, |app| {
                drop_surface();
                // Without focus a click elsewhere would never close the wheel.
                focus(app);
            });
            // Nobody can choose a format on a wheel that is still loading.
            let visible = app
                .get_webview_window(LABEL)
                .is_some_and(|w| w.is_visible().unwrap_or(false))
                && SURFACE.with(|slot| slot.borrow().as_ref().is_some_and(|s| !s.is_loading()));
            let zone = {
                let mut session = quick.lock();
                let Some(s) = session.as_mut() else {
                    return;
                };
                s.dragging = false;
                s.view.hover = None;
                emit(app, &s.view);
                zone_at(x, y, s.view.segments.len())
            };
            match zone {
                Zone::Cancel => close(app),
                Zone::Trash if visible => ask_to_trash(app),
                Zone::Segment(index) if visible => {
                    let segment = app
                        .state::<QuickState>()
                        .lock()
                        .as_ref()
                        .and_then(|s| s.view.segments.get(index).cloned());
                    if let Some(segment) = segment {
                        start(app, &segment);
                    }
                }
                // Dropped on the preview: stay open and let the user click.
                _ => {}
            }
        }
    }
}

fn focus(app: &AppHandle) {
    if app.state::<QuickState>().lock().is_none() {
        return;
    }
    if let Some(win) = app.get_webview_window(LABEL) {
        // The wheel is shown behind Tauri's back, and Tauri never focuses a window it thinks hidden.
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Entry for the right-click menu.
pub fn open_at_pointer(app: &AppHandle, paths: Vec<String>) {
    let paths = paths.into_iter().map(PathBuf::from).collect();
    if !begin(app, paths, false) {
        return;
    }
    let at = cursor_position().unwrap_or_default();
    let (center, diameter) = place(at, &overlay_os::connected_monitors());
    show_window(app, center, diameter, true);
}

/// Start a session for these files. False when there is nothing useful to show.
fn begin(app: &AppHandle, mut paths: Vec<PathBuf>, dragging: bool) -> bool {
    let state = app.state::<AppState>();
    let settings = state.read_settings().unwrap_or_default();
    let extra = settings.wheel_extra_formats;
    paths.retain(|p| p.is_file() && kind_of(p).is_some() && (extra || !is_extra(p)));
    let quick = app.state::<QuickState>();
    let mut session = quick.lock();
    if let Some(open) = session.as_ref() {
        if matches!(open.view.phase, Phase::Busy { .. }) {
            return false;
        }
        if !dragging && !open.dragging && open.opened.elapsed() < SAME_REQUEST {
            let mut all = open.paths.clone();
            all.extend(paths.into_iter().filter(|p| !open.paths.contains(p)));
            paths = all;
        }
    }
    let Some(first) = paths.first().cloned() else {
        return false;
    };
    let missing = |addon: Addon| match addon {
        Addon::Office => !state.packs.office_ready(),
        Addon::Pdf => !state.packs.pdf_to_word_ready(),
    };
    let segments = convert::common_targets(&paths, extra)
        .into_iter()
        .map(|target| Segment {
            target,
            needs_pack: paths
                .iter()
                .find_map(|p| needs_addon(p, target))
                .filter(|addon| missing(*addon))
                .map(pack_id),
        })
        .collect();
    let id = quick.seq.fetch_add(1, Ordering::SeqCst);
    let view = View {
        id,
        name: file_name(&first),
        badge: first.extension().unwrap_or_default().to_string_lossy().to_uppercase(),
        count: paths.len(),
        segments,
        hover: None,
        phase: Phase::Choose,
        preview: Preview::None,
        chosen: None,
        dark: settings.is_dark(),
        language: settings.language,
    };
    emit(app, &view);
    quick.used.store(true, Ordering::SeqCst);
    *session = Some(Session {
        view,
        paths,
        outputs: Vec::new(),
        preview_png: Vec::new(),
        cancel: Arc::default(),
        opened: Instant::now(),
        dragging,
    });
    drop(session);
    let handle = app.clone();
    std::thread::spawn(move || {
        let (preview, png) = build_preview(&handle, &first, false);
        set_preview(&handle, id, preview, png);
    });
    true
}

const fn pack_id(addon: Addon) -> &'static str {
    match addon {
        Addon::Office => OFFICE_PACK_ID,
        Addon::Pdf => PDF_EDITOR_PACK_ID,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn emit(app: &AppHandle, view: &View) {
    let _ = app.emit_to(LABEL, "quick://view", view);
}

/// Change the session `id` and redraw it. Does nothing once that session is over.
fn update(app: &AppHandle, id: u64, change: impl FnOnce(&mut Session)) {
    let quick = app.state::<QuickState>();
    let mut session = quick.lock();
    if let Some(s) = session.as_mut().filter(|s| s.view.id == id) {
        change(s);
        emit(app, &s.view);
    }
}

fn set_preview(app: &AppHandle, id: u64, preview: Preview, png: Vec<u8>) {
    update(app, id, |s| {
        s.preview_png = png;
        s.view.preview = preview;
    });
}

/// Building the page can take a few hundred milliseconds, so it never blocks the drag.
fn show_window(app: &AppHandle, center: (i32, i32), diameter: i32, take_focus: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(err) = ensure_window(&app) {
            tracing::error!(error = %err, "quick wheel window could not be created");
            return;
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            // The drag may be over by now, or the files already dropped on the loading disc.
            let Some(dropped) = handle.state::<QuickState>().lock().as_ref().map(|s| !s.dragging)
            else {
                return;
            };
            let Some(win) = handle.get_webview_window(LABEL) else {
                return;
            };
            let Ok(hwnd) = win.hwnd().map(|h| h.0 as isize) else {
                return;
            };
            let shown = SURFACE.with(|slot| match slot.borrow().as_ref() {
                Some(surface) => surface.show_beneath(hwnd, center, diameter),
                None => show_round_topmost(hwnd, center, diameter),
            });
            if let Err(err) = shown {
                tracing::warn!(error = %err, "quick wheel could not be shown");
            }
            if take_focus || dropped {
                focus(&handle);
            }
        });
    });
}

fn ensure_window(app: &AppHandle) -> tauri::Result<()> {
    // Several launches can arrive at once, and Tauri does not stop them all building a window.
    static BUILDING: Mutex<()> = Mutex::new(());
    let _guard = BUILDING.lock().unwrap_or_else(PoisonError::into_inner);
    if app.get_webview_window(LABEL).is_some() {
        return Ok(());
    }
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("quick.html".into()))
        .title("PinPane")
        .inner_size(DIAMETER, DIAMETER)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focused(false)
        .visible(false)
        .build()
        .map(|_| ())
}

fn end_session(app: &AppHandle) {
    if let Some(session) = app.state::<QuickState>().lock().take() {
        session.cancel.store(true, Ordering::SeqCst);
    }
}

fn close(app: &AppHandle) {
    end_session(app);
    later(app, |app| {
        if app.state::<QuickState>().lock().is_some() {
            return;
        }
        drop_surface();
        hide_wheel(app);
    });
    unload_when_idle(app);
}

fn hide_wheel(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
        if let Ok(hwnd) = win.hwnd() {
            hide_window(hwnd.0 as isize);
        }
    }
}

/// The first page after the computer starts reads WebView2 from the disk, which takes over a
/// second. Build it once, unseen, before the first drag needs it.
fn warm_up(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(WARM_UP_AFTER);
        prepare(&app);
    });
}

/// Build the wheel unseen, so that it is ready when the trigger key follows.
fn prepare(app: &AppHandle) {
    // Keeps the timer of an earlier drag from removing it under this one.
    app.state::<QuickState>().seq.fetch_add(1, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(err) = ensure_window(&app) {
            tracing::warn!(error = %err, "The quick wheel could not be prepared");
        }
        unload_when_idle(&app);
    });
}

/// The page is quick to rebuild and costs about a hundred megabytes while it waits.
fn unload_when_idle(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let quick = app.state::<QuickState>();
        let last = quick.seq.load(Ordering::SeqCst);
        let used = quick.used.load(Ordering::SeqCst);
        std::thread::sleep(if used { IDLE_AFTER_USE } else { IDLE_BEFORE_UNLOAD });
        if quick.seq.load(Ordering::SeqCst) == last
            && quick.lock().is_none()
            && let Some(win) = app.get_webview_window(LABEL)
        {
            quick.page_ready.store(false, Ordering::SeqCst);
            quick.used.store(false, Ordering::SeqCst);
            let _ = win.destroy();
            // Started by the right-click menu alone: nothing is left to wait for.
            let stay =
                app.state::<AppState>().read_settings().is_ok_and(|s| s.stays_in_background());
            if !stay && !crate::started_to_wait() && app.get_webview_window("main").is_none() {
                app.exit(0);
            }
        }
    });
}

/// Clicking elsewhere closes the wheel, except while it works.
pub fn on_blur(app: &AppHandle) {
    let idle = app
        .state::<QuickState>()
        .lock()
        .as_ref()
        .is_some_and(|s| !s.dragging && !matches!(s.view.phase, Phase::Busy { .. }));
    if idle {
        close(app);
    }
}

fn start(app: &AppHandle, segment: &Segment) {
    if let Some(pack) = segment.needs_pack {
        close(app);
        main_window::open_settings(app, &format!("packs/{pack}"));
        return;
    }
    let target = segment.target;
    let (id, paths, cancel) = {
        let quick = app.state::<QuickState>();
        let mut session = quick.lock();
        let Some(s) = session.as_mut().filter(|s| s.view.phase == Phase::Choose) else {
            return;
        };
        s.view.phase = Phase::Busy { percent: 0 };
        s.view.chosen = Some(target);
        s.view.hover = None;
        emit(app, &s.view);
        (s.view.id, s.paths.clone(), Arc::clone(&s.cancel))
    };
    let app = app.clone();
    std::thread::spawn(move || {
        // Third-party parsers may panic on broken files; the wheel must not stay busy forever.
        let work = std::panic::AssertUnwindSafe(|| run(&app, id, &paths, target, &cancel));
        let result = std::panic::catch_unwind(work)
            .unwrap_or_else(|_| Err(DocError::CorruptedDocument { detail: "parser failed".to_owned() }));
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        update(&app, id, |s| match result {
            Ok((outputs, nameless)) => {
                let name = match outputs.as_slice() {
                    [only] => file_name(only),
                    many => many.len().to_string(),
                };
                s.outputs = outputs;
                s.view.phase = Phase::Done { name, nameless };
            }
            Err(err) => {
                tracing::warn!(error = %err, "quick conversion failed");
                s.view.phase = Phase::Failed { reason: err.to_string() };
            }
        });
        close_unless_used(&app, id);
    });
}

/// The user moved on to another window while the wheel worked, so no click will close it.
fn close_unless_used(app: &AppHandle, id: u64) {
    std::thread::sleep(RESULT_WITHOUT_FOCUS);
    let focused =
        app.get_webview_window(LABEL).is_some_and(|w| w.is_focused().unwrap_or(false));
    let same = app.state::<QuickState>().lock().as_ref().is_some_and(|s| s.view.id == id);
    if same && !focused {
        close(app);
    }
}

fn run(
    app: &AppHandle,
    id: u64,
    paths: &[PathBuf],
    target: Target,
    cancel: &AtomicBool,
) -> DocResult<(Vec<PathBuf>, usize)> {
    let state = app.state::<AppState>();
    let cfg = state.office_convert_config();
    let failed = |detail: String| DocError::EngineFailure { detail };
    let nameless = std::cell::Cell::new(0_usize);
    let engines = Engines {
        pdf: &state.pdf_actor,
        office_pdf: &|path| state.packs.office_pdf(path, &cfg, app).map_err(failed),
        office_text: &|path| state.packs.extract_office_text(path, Some(app)).map_err(failed),
        pdf_word: &|path, out| {
            let missing = state.packs.pdf_to_word(path, out, Some(app)).map_err(failed)?;
            nameless.set(nameless.get().saturating_add(missing));
            Ok(())
        },
        html_pdf: &|html, paper| print::html_to_pdf(app, html, paper),
    };
    let mut chosen_dir: Option<PathBuf> = None;
    let mut shown = 0;
    let mut outputs = Vec::with_capacity(paths.len());
    for (index, path) in paths.iter().enumerate() {
        let beside = path.parent().unwrap_or(Path::new("."));
        if chosen_dir.is_none() && !is_writable(beside) {
            let picked = app.dialog().file().blocking_pick_folder().and_then(|f| f.into_path().ok());
            let Some(dir) = picked else {
                cancel.store(true, Ordering::SeqCst);
                close(app);
                return Err(DocError::RenderCancelled);
            };
            chosen_dir = Some(dir);
        }
        let out_dir = chosen_dir.as_deref().unwrap_or(beside);
        outputs.push(convert::convert(path, target, out_dir, &engines, &mut |done, total| {
            let percent = (index * 100 + done * 100 / total.max(1)) / paths.len();
            if percent > shown {
                shown = percent;
                update(app, id, |s| s.view.phase = Phase::Busy { percent });
            }
            !cancel.load(Ordering::SeqCst)
        })?);
    }
    Ok((outputs, nameless.get()))
}

/// Asked before the work starts, not after minutes of converting.
fn is_writable(dir: &Path) -> bool {
    let probe = doc_core::temp_path_unique_for(&dir.join("probe"));
    let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
    ok && std::fs::remove_file(&probe).is_ok()
}

/// Files kept online only (OneDrive and others) must not be downloaded for a mere preview.
fn is_online_only(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    std::fs::metadata(path)
        .is_ok_and(|m| m.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0)
}

fn build_preview(app: &AppHandle, path: &Path, run_office: bool) -> (Preview, Vec<u8>) {
    if is_online_only(path) {
        return (Preview::Cloud, Vec::new());
    }
    let state = app.state::<AppState>();
    let size = std::fs::metadata(path).map_or(u64::MAX, |m| m.len());
    let text = |body: DocResult<String>| match body {
        Ok(body) if !body.trim().is_empty() => Preview::Text(body),
        _ => Preview::None,
    };
    let picture = |src: &Path| match convert::thumbnail(&state.pdf_actor, src, PREVIEW_WIDTH_PX) {
        Ok(png) => (Preview::Image, png),
        Err(err) if err.to_string().contains("PDF_PASSWORD_REQUIRED") => (Preview::Locked, Vec::new()),
        Err(_) => (Preview::None, Vec::new()),
    };
    match kind_of(path) {
        Some(Kind::Pdf | Kind::Audio | Kind::Video) => picture(path),
        Some(Kind::Image | Kind::Svg | Kind::Photo) if size <= MAX_PREVIEW_IMAGE_BYTES => {
            picture(path)
        }
        Some(Kind::Document) => {
            let cfg = state.office_convert_config();
            let pdf = if run_office {
                state.packs.office_pdf(path, &cfg, app).ok()
            } else {
                state.packs.cached_office_pdf(path, &cfg)
            };
            match pdf {
                Some(pdf) => picture(&pdf),
                None if !run_office && state.packs.office_ready() => (Preview::Office, Vec::new()),
                None => (Preview::None, Vec::new()),
            }
        }
        Some(Kind::Workbook | Kind::OldWorkbook | Kind::Table) if size <= MAX_PREVIEW_SHEET_BYTES => {
            let rows = engine_sheet::read_sheet_window(path, None, 0, PREVIEW_ROWS).map(|w| w.rows);
            let lines = rows.map(|rows| rows.iter().map(|r| r.join("  ")).collect::<Vec<_>>());
            (text(lines.map(|l| l.join("\n"))), Vec::new())
        }
        Some(Kind::Markdown | Kind::Text | Kind::Data) => (text(first_lines(path)), Vec::new()),
        _ => (Preview::None, Vec::new()),
    }
}

fn first_lines(path: &Path) -> DocResult<String> {
    use std::io::Read;
    let mut raw = Vec::new();
    std::fs::File::open(path)?.take(PREVIEW_TEXT_BYTES).read_to_end(&mut raw)?;
    // Cut at a line end: half a character at the end would make UTF-8 look like Windows-1256.
    if raw.len() as u64 == PREVIEW_TEXT_BYTES
        && let Some(end) = raw.iter().rposition(|b| *b == b'\n')
    {
        raw.truncate(end);
    }
    let text = engine_sheet::decode_csv_bytes(&raw);
    // Machine-made JSON is often one endless line.
    let short = |line: &str| line.chars().take(PREVIEW_COLUMNS).collect::<String>();
    Ok(text.lines().take(PREVIEW_ROWS).map(short).collect::<Vec<_>>().join("\n"))
}

pub fn preview_png(app: &AppHandle, id: u64) -> Option<Vec<u8>> {
    let quick = app.state::<QuickState>();
    let session = quick.lock();
    session.as_ref().filter(|s| s.view.id == id).map(|s| s.preview_png.clone())
}

/// The page asks for this once, when it is ready to draw.
#[tauri::command]
pub fn quick_view(app: AppHandle) -> Option<View> {
    app.state::<QuickState>().page_ready.store(true, Ordering::SeqCst);
    let _ = app.run_on_main_thread(|| {
        SURFACE.with(|slot| slot.borrow().as_ref().map(|s| s.set_loading(false)));
    });
    app.state::<QuickState>().lock().as_ref().map(|s| s.view.clone())
}

#[tauri::command]
pub fn quick_convert(app: AppHandle, target: Target) {
    let segment = app
        .state::<QuickState>()
        .lock()
        .as_ref()
        .and_then(|s| s.view.segments.iter().find(|g| g.target == target).cloned());
    if let Some(segment) = segment {
        start(&app, &segment);
    }
}

/// Also cancels: closing a busy wheel stops its work.
#[tauri::command]
pub async fn quick_close(app: AppHandle) {
    let running = app.state::<QuickState>().lock().as_ref().and_then(|s| {
        let target = s.view.chosen.filter(|_| matches!(s.view.phase, Phase::Busy { .. }))?;
        s.paths.iter().find_map(|p| needs_addon(p, target))
    });
    close(&app);
    if let Some(addon) = running {
        // The pack cannot be interrupted politely in the middle of a file.
        let _ = app.state::<AppState>().packs.stop_pack_runtime(pack_id(addon), Some(&app));
    }
}

fn ask_to_trash(app: &AppHandle) {
    let quick = app.state::<QuickState>();
    let mut session = quick.lock();
    if let Some(s) = session.as_mut().filter(|s| s.view.phase == Phase::Choose) {
        s.view.phase = Phase::Confirm;
        emit(app, &s.view);
    }
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrashStep {
    Ask,
    Keep,
    Move,
}

/// Put the dragged files in the Recycle Bin, but only after `Ask` was answered with `Move`.
#[tauri::command]
pub fn quick_trash(app: AppHandle, step: TrashStep) {
    if matches!(step, TrashStep::Ask) {
        ask_to_trash(&app);
        return;
    }
    let paths = {
        let quick = app.state::<QuickState>();
        let mut session = quick.lock();
        let Some(s) = session.as_mut().filter(|s| s.view.phase == Phase::Confirm) else {
            return;
        };
        if matches!(step, TrashStep::Keep) {
            s.view.phase = Phase::Choose;
            emit(&app, &s.view);
            return;
        }
        s.paths.clone()
    };
    // Windows may have a question of its own, which must not end up behind the wheel.
    close(&app);
    std::thread::spawn(move || {
        if let Err(err) = overlay_os::drag_windows::move_to_recycle_bin(&paths) {
            tracing::warn!(error = %err, "files could not be moved to the Recycle Bin");
        }
    });
}

/// Run the Office pack for a preview, only when asked.
#[tauri::command]
pub fn quick_office_preview(app: AppHandle) {
    let first = app
        .state::<QuickState>()
        .lock()
        .as_ref()
        .and_then(|s| s.paths.first().map(|p| (s.view.id, p.clone())));
    if let Some((id, path)) = first {
        std::thread::spawn(move || {
            let (preview, png) = build_preview(&app, &path, true);
            set_preview(&app, id, preview, png);
        });
    }
}

/// Open the result, or show it in its folder. Types PinPane cannot show go to their own program.
#[tauri::command]
pub fn quick_result(app: AppHandle, reveal: bool) -> Result<(), String> {
    let outputs =
        app.state::<QuickState>().lock().as_ref().map(|s| s.outputs.clone()).unwrap_or_default();
    let Some(first) = outputs.first() else {
        return Ok(());
    };
    if reveal || outputs.iter().any(|p| DocumentFormat::from_path(p).is_none()) {
        show_in_explorer(first, reveal).map_err(|e| e.to_string())?;
    } else {
        let paths = outputs.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        main_window::open_files(&app, paths);
    }
    close(&app);
    Ok(())
}

fn show_in_explorer(path: &Path, select: bool) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // A Windows path cannot contain a quote, so this cannot break out of the argument.
    let flag = if select { "/select," } else { "" };
    let arg = format!("{flag}\"{}\"", path.display());
    std::process::Command::new("explorer.exe").raw_arg(arg).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use overlay_os::WindowRect;

    use super::*;

    #[test]
    fn pointer_position_picks_the_segment_under_it() {
        assert_eq!(zone_at(0.0, 0.0, 3), Zone::Center);
        assert_eq!(zone_at(0.0, -0.5, 3), Zone::Center);
        // Always in the same place, however many formats there are.
        for n in 0..9 {
            assert_eq!(zone_at(0.0, -0.8, n), Zone::Cancel);
            assert_eq!(zone_at(-0.2, -0.8, n), Zone::Cancel);
            assert_eq!(zone_at(0.0, 0.8, n), Zone::Trash);
            assert_eq!(zone_at(0.2, 0.8, n), Zone::Trash);
        }
        // Three formats: two on the right from the top, one on the left.
        assert_eq!(zone_at(0.6, -0.5, 3), Zone::Segment(0));
        assert_eq!(zone_at(0.6, 0.5, 3), Zone::Segment(1));
        assert_eq!(zone_at(-0.8, 0.0, 3), Zone::Segment(2));
        // Four: the left side runs upwards.
        assert_eq!(zone_at(-0.6, 0.5, 4), Zone::Segment(2));
        assert_eq!(zone_at(-0.6, -0.5, 4), Zone::Segment(3));
        assert_eq!(zone_at(0.8, 0.0, 1), Zone::Segment(0));
        assert_eq!(zone_at(-0.8, 0.0, 1), Zone::Center);
        assert_eq!(zone_at(0.8, 0.0, 0), Zone::Center);
        // The corners around the wheel choose nothing.
        assert_eq!(zone_at(0.0, -1.2, 3), Zone::Center);
    }

    #[test]
    fn wheel_stays_on_its_monitor_and_uses_its_scale() {
        let monitor = |x, scale_factor| MonitorBounds {
            name: String::new(),
            work_area: WindowRect { x, y: 0, width: 1920, height: 1040 },
            is_primary: x == 0,
            scale_factor,
        };
        let both = [monitor(0, 1.0), monitor(-1920, 1.5)];
        assert_eq!(place((900, 500), &both), ((900, 500), 340));
        assert_eq!(place((5, 1035), &both), ((170, 870), 340));
        assert_eq!(place((-1915, 500), &both), ((-1665, 500), 510));
        assert_eq!(place((10, 10), &[]), ((10, 10), 340));
    }

    #[test]
    fn the_page_has_a_label_for_every_format() -> Result<(), serde_json::Error> {
        let page = include_str!("../../src-ui/src/quick/Wheel.svelte");
        for target in Target::ALL {
            let name = serde_json::to_string(&target)?;
            assert!(page.contains(&format!("\n    {}: '", name.trim_matches('"'))), "{name}");
        }
        Ok(())
    }

    /// The plain disc stands in for the wheel until its page is ready.
    #[test]
    fn the_loading_disc_has_the_colours_of_the_wheel() {
        let page = include_str!("../../src-ui/src/quick/Wheel.svelte");
        for color in overlay_os::drag_windows::SURFACE_COLORS {
            assert!(page.contains(&format!("--surface: #{color:06x};")), "{color:06x}");
        }
    }

    #[test]
    fn long_text_is_cut_without_breaking_arabic() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::temp_dir().join(format!("pinpane_quick_{}.txt", std::process::id()));
        std::fs::write(&path, "سطر عربي\n".repeat(20_000))?;
        let text = first_lines(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(text.lines().count(), PREVIEW_ROWS);
        assert!(text.lines().all(|l| l == "سطر عربي"));
        std::fs::write(&path, "س".repeat(20_000))?;
        let line = first_lines(&path)?;
        std::fs::remove_file(&path)?;
        assert_eq!(line.chars().count(), PREVIEW_COLUMNS);
        Ok(())
    }
}
