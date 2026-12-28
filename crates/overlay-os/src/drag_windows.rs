//! Windows side of the quick wheel: notices a file drag plus the trigger key, and catches the drop
//! on a small round window of its own. A WebView cannot do that part: when it is created during a
//! drag, Windows never delivers the drop to it.

use std::cell::Cell;
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering};
use std::thread::{self, Thread};
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{CreateEllipticRgn, CreateSolidBrush, HBRUSH, SetWindowRgn};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IDataObject};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, OleInitialize,
    OleUninitialize,
    RegisterDragDrop, RevokeDragDrop,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IShellItem, IShellItemArray, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GUITHREADINFO, GetAncestor,
    GetClassNameW, GetCursorPos, GetGUIThreadInfo, GetSystemMetrics, GetWindowThreadProcessId, HWND_TOPMOST, LWA_ALPHA, RegisterClassW, SM_SWAPBUTTON,
    SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow,
    WNDCLASSW, WindowFromPoint, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Ref, implement, w};

use crate::OverlayError;
use crate::drag::{DragEvent, DragTracker, DropEvent};

const IDLE_POLL: Duration = Duration::from_millis(50);
const DRAG_POLL: Duration = Duration::from_millis(25);
/// Looks invisible but still catches the pointer; alpha 0 would not.
const INVISIBLE: u8 = 1;
/// The wheel's surface as RGB, light then dark: `--surface` in `Wheel.svelte`.
pub const SURFACE_COLORS: [u32; 2] = [0x00FF_FFFF, 0x0023_2327];
/// OLE's hidden window owns the mouse capture for as long as any drag-and-drop runs.
const OLE_DRAG_CLASS: &str = "CLIPBRDWNDCLASS";
/// The surface reaches this far beyond the wheel's radius and refuses drops there. Without it a
/// near miss lands on the folder behind, where Alt makes a shortcut and Ctrl a copy.
const CATCH: f64 = 1.4;

fn os_error(what: &str, err: &windows::core::Error) -> OverlayError {
    OverlayError::PlatformFailure { detail: format!("{what} failed: {err}") }
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Watches for drags on its own thread. It reads two key states and installs no global hook, so
/// it never sees what the user types. Sleeps completely while no trigger is set.
pub struct DragWatcher {
    trigger: Arc<AtomicU16>,
    thread: Thread,
}

impl DragWatcher {
    pub fn start(on_event: impl Fn(DragEvent) + Send + 'static) -> std::io::Result<Self> {
        let trigger = Arc::new(AtomicU16::new(0));
        let shared = Arc::clone(&trigger);
        let handle = thread::Builder::new()
            .name("pinpane-drag-watch".to_owned())
            .spawn(move || watch(&shared, &on_event))?;
        Ok(Self { trigger, thread: handle.thread().clone() })
    }

    /// `None` puts the watcher to sleep.
    pub fn set_trigger(&self, vk: Option<u16>) {
        self.trigger.store(vk.unwrap_or(0), Ordering::Release);
        self.thread.unpark();
    }
}

fn watch(trigger: &AtomicU16, on_event: &dyn Fn(DragEvent)) {
    let mut tracker = DragTracker::default();
    // Thread of the window the button went down on. Explorer lets the user drag out of a window
    // that is not the active one, so asking only the foreground thread would miss those drags.
    let mut pressed: Option<u32> = None;
    loop {
        let vk = trigger.load(Ordering::Acquire);
        if vk == 0 {
            thread::park();
            continue;
        }
        let mut at = POINT::default();
        // SAFETY: `at` is a valid out pointer for the call.
        let known = unsafe { GetCursorPos(&mut at) }.is_ok();
        pressed = main_button_down().then(|| pressed.unwrap_or_else(|| thread_at(at)));
        let dragging = pressed.is_some_and(|t| ole_drag_running(t) || ole_drag_running(FOREGROUND));
        if let Some(event) = tracker.sample(dragging && known, key_down(vk), escape_pressed(dragging), (at.x, at.y)) {
            on_event(event);
        }
        thread::sleep(if dragging { DRAG_POLL } else { IDLE_POLL });
    }
}

fn key_down(vk: u16) -> bool {
    // SAFETY: takes a plain key code; no memory is involved.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

/// Also true for a tap between two samples, which the lowest bit remembers.
fn escape_pressed(dragging: bool) -> bool {
    // SAFETY: takes a plain key code; no memory is involved.
    dragging && unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } != 0
}

/// Key states are physical, so left-handed users drag with the "right" button.
fn main_button_down() -> bool {
    // SAFETY: reads one system metric.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    key_down(if swapped { VK_RBUTTON.0 } else { VK_LBUTTON.0 })
}

/// `GetGUIThreadInfo` takes 0 as "the foreground thread".
const FOREGROUND: u32 = 0;

fn thread_at(at: POINT) -> u32 {
    // SAFETY: a missing window only yields 0, which means the foreground thread.
    unsafe { GetWindowThreadProcessId(GetAncestor(WindowFromPoint(at), GA_ROOT), None) }
}

fn ole_drag_running(thread: u32) -> bool {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    let mut class = [0u16; 32];
    // SAFETY: `info` carries its size and `class` its length; both outlive the calls.
    let len = unsafe {
        if GetGUIThreadInfo(thread, &mut info).is_err() || info.hwndCapture.is_invalid() {
            return false;
        }
        GetClassNameW(info.hwndCapture, &mut class)
    };
    String::from_utf16_lossy(&class[..usize::try_from(len).unwrap_or(0)]) == OLE_DRAG_CLASS
}

/// An almost invisible round window that receives the dragged files. Lives on the UI thread;
/// dropping it removes it. Never drop it from inside its own handler.
pub struct DropSurface {
    hwnd: HWND,
    loading: Cell<bool>,
    diameter: i32,
}

impl DropSurface {
    pub fn show(
        center: (i32, i32),
        diameter: i32,
        dark: bool,
        handler: impl Fn(DropEvent) + 'static,
    ) -> Result<Self, OverlayError> {
        // The background belongs to the window class, so each colour has its own.
        let class = if dark { w!("PinPaneDropSurface") } else { w!("PinPaneDropSurfaceLight") };
        // SAFETY: plain window creation on the calling (UI) thread. `surface` owns the handle from
        // the moment it exists, so every early return destroys it.
        unsafe {
            // Waiting in the background no window exists yet, so nothing else has started OLE on
            // this thread. Repeating it is harmless.
            OleInitialize(None).map_err(|e| os_error("OleInitialize", &e))?;
            let instance: HINSTANCE =
                GetModuleHandleW(None).map_err(|e| os_error("GetModuleHandleW", &e))?.into();
            // Registering again returns 0 and changes nothing, so the brush is made once at most.
            static BRUSHES: [std::sync::OnceLock<isize>; 2] = [const { std::sync::OnceLock::new() }; 2];
            let theme = usize::from(dark);
            let brush = *BRUSHES[theme].get_or_init(|| {
                // Windows wants blue first.
                let bgr = SURFACE_COLORS[theme].swap_bytes() >> 8;
                CreateSolidBrush(COLORREF(bgr)).0 as isize
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(surface_proc),
                hInstance: instance,
                hbrBackground: HBRUSH(brush as *mut c_void),
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|e| os_error("CreateWindowExW", &e))?;
            let surface = Self { hwnd, loading: Cell::new(false), diameter };
            surface.set_alpha(INVISIBLE)?;
            let target: IDropTarget = SurfaceTarget {
                center,
                radius: f64::from(diameter) / 2.0,
                handler: Box::new(handler),
            }
            .into();
            RegisterDragDrop(hwnd, &target).map_err(|e| os_error("RegisterDragDrop", &e))?;
            show_round(hwnd, center, caught(diameter), HWND_TOPMOST)?;
            Ok(surface)
        }
    }

    /// Become a plain disc, so the user sees at once that the wheel is on its way.
    pub fn set_loading(&self, loading: bool) -> Result<(), OverlayError> {
        self.loading.set(loading);
        // The disc is as large as the wheel, so it catches no near misses while it shows.
        let size = caught(self.diameter);
        set_circle(self.hwnd, size, if loading { self.diameter } else { size });
        self.set_alpha(if loading { 235 } else { INVISIBLE })
    }

    #[must_use]
    pub fn is_loading(&self) -> bool {
        self.loading.get()
    }

    fn set_alpha(&self, alpha: u8) -> Result<(), OverlayError> {
        // SAFETY: `hwnd` is the layered window this value owns.
        unsafe { SetLayeredWindowAttributes(self.hwnd, COLORREF(0), alpha, LWA_ALPHA) }
            .map_err(|e| os_error("SetLayeredWindowAttributes", &e))
    }

    /// Show another window as a circle directly beneath this one, without taking focus.
    pub fn show_beneath(
        &self,
        raw_hwnd: isize,
        center: (i32, i32),
        diameter: i32,
    ) -> Result<(), OverlayError> {
        show_round(HWND(raw_hwnd as *mut c_void), center, diameter, self.hwnd)
    }
}

impl Drop for DropSurface {
    fn drop(&mut self) {
        // SAFETY: `hwnd` was created by `show` on this same thread and is still alive.
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn surface_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: forwards the untouched message arguments.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Show a window as a topmost circle without taking focus.
pub fn show_round_topmost(
    raw_hwnd: isize,
    center: (i32, i32),
    diameter: i32,
) -> Result<(), OverlayError> {
    show_round(HWND(raw_hwnd as *mut c_void), center, diameter, HWND_TOPMOST)
}

fn caught(diameter: i32) -> i32 {
    (f64::from(diameter) * CATCH).round() as i32
}

/// What a drop does at a position relative to the wheel. Always "copy" on the wheel: answering
/// "move" would let Explorer delete the original.
fn effect_at((x, y): (f64, f64)) -> DROPEFFECT {
    if x.hypot(y) > 1.0 { DROPEFFECT_NONE } else { DROPEFFECT_COPY }
}

/// Cut a square window of `size` down to a circle in its middle.
fn set_circle(hwnd: HWND, size: i32, circle: i32) {
    let from = (size - circle) / 2;
    // SAFETY: the system owns the region after SetWindowRgn; a dead `hwnd` changes nothing.
    unsafe {
        SetWindowRgn(hwnd, Some(CreateEllipticRgn(from, from, from + circle, from + circle)), true);
    }
}

fn show_round(
    hwnd: HWND,
    center: (i32, i32),
    diameter: i32,
    after: HWND,
) -> Result<(), OverlayError> {
    let (x, y) = (center.0 - diameter / 2, center.1 - diameter / 2);
    set_circle(hwnd, diameter, diameter);
    // SAFETY: a dead `hwnd` only returns an error.
    unsafe {
        SetWindowPos(hwnd, Some(after), x, y, diameter, diameter, SWP_NOACTIVATE | SWP_SHOWWINDOW)
            .map_err(|e| os_error("SetWindowPos", &e))
    }
}

pub fn hide_window(raw_hwnd: isize) {
    // SAFETY: hiding a window that is already gone does nothing.
    let _ = unsafe { ShowWindow(HWND(raw_hwnd as *mut c_void), SW_HIDE) };
}

#[must_use]
pub fn system_language_is_arabic() -> bool {
    const PRIMARY_LANGUAGE: u16 = 0x3FF;
    const ARABIC: u16 = 0x01;
    // SAFETY: takes no arguments and only reads a user preference.
    unsafe { GetUserDefaultUILanguage() & PRIMARY_LANGUAGE == ARABIC }
}

/// Move files to the Recycle Bin, so that Ctrl+Z in Explorer brings them back. On a drive without
/// one Windows itself asks before it deletes anything for good.
pub fn move_to_recycle_bin(paths: &[PathBuf]) -> Result<(), OverlayError> {
    let failed = |e: windows::core::Error| os_error("Moving to the Recycle Bin", &e);
    // SAFETY: COM is started on this thread for the length of the call, and every interface is
    // released before `OleUninitialize`.
    unsafe {
        OleInitialize(None).map_err(failed)?;
        let done = (|| {
            let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            work.SetOperationFlags(
                FOF_ALLOWUNDO | FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING,
            )?;
            for path in paths {
                let path = wide(path);
                let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
                work.DeleteItem(&item, None)?;
            }
            work.PerformOperations()
        })();
        OleUninitialize();
        done.map_err(failed)
    }
}

/// The mode Windows gives to apps, which is also what a page sees as `prefers-color-scheme`.
#[must_use]
pub fn system_prefers_dark() -> bool {
    let mut light = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: `light` and `size` are valid out pointers of the matching size for the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&raw mut size),
        )
    };
    read.is_ok() && light == 0
}

#[must_use]
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut at = POINT::default();
    // SAFETY: `at` is a valid out pointer for the call.
    unsafe { GetCursorPos(&mut at) }.ok().map(|()| (at.x, at.y))
}

#[implement(IDropTarget)]
struct SurfaceTarget {
    center: (i32, i32),
    radius: f64,
    handler: Box<dyn Fn(DropEvent)>,
}

impl SurfaceTarget {
    fn relative(&self, pt: &POINTL) -> (f64, f64) {
        (
            f64::from(pt.x - self.center.0) / self.radius,
            f64::from(pt.y - self.center.1) / self.radius,
        )
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for SurfaceTarget_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let paths = data.as_ref().map(dragged_paths).unwrap_or_default();
        // Text or a browser tab: refuse it, and let the app close the wheel.
        set_effect(effect, if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY });
        (self.handler)(DropEvent::Enter(paths));
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let (x, y) = self.relative(pt);
        (self.handler)(DropEvent::Over(x, y));
        set_effect(effect, effect_at((x, y)));
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        (self.handler)(DropEvent::Leave);
        Ok(())
    }

    fn Drop(
        &self,
        _data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let (x, y) = self.relative(pt);
        (self.handler)(DropEvent::Drop(x, y));
        set_effect(effect, DROPEFFECT_COPY);
        Ok(())
    }
}

fn set_effect(slot: *mut DROPEFFECT, value: DROPEFFECT) {
    if !slot.is_null() {
        // SAFETY: OLE passes a valid pointer for the duration of the call; null is ruled out.
        unsafe { *slot = value };
    }
}

/// Reads through shell items because CF_HDROP fails for paths of 260 characters and more.
fn dragged_paths(data: &IDataObject) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // SAFETY: `data` is a live COM object, and each returned string is freed exactly once.
    unsafe {
        let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else {
            return paths;
        };
        for index in 0..items.GetCount().unwrap_or(0) {
            // Items without a real path (a phone, a control panel page) are skipped.
            if let Ok(name) = items.GetItemAt(index).and_then(|i| i.GetDisplayName(SIGDN_FILESYSPATH)) {
                paths.push(std::ffi::OsString::from_wide(name.as_wide()).into());
                CoTaskMemFree(Some(name.0.cast()));
            }
        }
    }
    paths
}

/// Write a text value under the current user's registry hive, creating the key when missing.
pub fn write_user_registry(key: &str, name: &str, value: &str) -> Result<(), OverlayError> {
    let (key, name, value) = (wide(key), wide(name), wide(value));
    let bytes = u32::try_from(value.len() * 2).unwrap_or(0);
    // SAFETY: all three buffers are NUL-terminated and outlive the call; `bytes` is their size.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            bytes,
        )
    }
    .ok()
    .map_err(|e| os_error("RegSetKeyValueW", &e))
}

/// Remove one key and everything below it. A missing key is fine.
pub fn delete_user_registry_key(key: &str) {
    let key = wide(key);
    // SAFETY: `key` is NUL-terminated and outlives the call.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) };
}

/// Remove one value. A missing value is fine.
pub fn delete_user_registry_value(key: &str, name: &str) {
    let (key, name) = (wide(key), wide(name));
    // SAFETY: both buffers are NUL-terminated and outlive the call.
    let _ = unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR(name.as_ptr()))
    };
}

/// Read a text value from the current user's hive and from the machine's, in that order.
#[must_use]
pub fn read_registry(key: &str, name: &str) -> [Option<String>; 2] {
    let (key, name) = (wide(key), wide(name));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].map(|hive| {
        let mut text = [0u16; 1024];
        let mut size = u32::try_from(size_of_val(&text)).unwrap_or(0);
        // SAFETY: the names are NUL-terminated, and `size` is the size of `text` in bytes.
        let read = unsafe {
            RegGetValueW(
                hive,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        let end = text.iter().position(|&unit| unit == 0)?;
        read.is_ok().then(|| String::from_utf16_lossy(text.get(..end).unwrap_or_default()))
    })
}

/// Tell Explorer that file types changed, so it asks again for icons and pictures.
pub fn file_types_changed() {
    // SAFETY: this event takes no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Explorer makes a shortcut from a drop with Alt that misses the wheel by a little.
    #[test]
    fn a_near_miss_is_refused_and_the_wheel_accepts() {
        assert_eq!(effect_at((0.0, 0.0)), DROPEFFECT_COPY);
        assert_eq!(effect_at((0.6, -0.7)), DROPEFFECT_COPY);
        assert_eq!(effect_at((0.92, 0.92)), DROPEFFECT_NONE);
        // The corners of the square around the wheel are covered.
        assert!(caught(1000) > 1300, "{}", caught(1000));
    }

    /// In the background no other window exists yet, so nothing else has started OLE.
    #[test]
    fn drop_surface_opens_on_a_thread_without_any_window() {
        let opened = thread::spawn(|| DropSurface::show((0, 0), 10, true, |_| {}).map(drop)).join();
        assert!(matches!(opened, Ok(Ok(()))), "{opened:?}");
    }
}
