use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes, SetWindowLongW,
    SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use windows::core::BOOL;

use crate::{MonitorBounds, OverlayError, OverlayState, WindowRect};

const MONITORINFOF_PRIMARY_FLAG: u32 = 1;

/// Apply `WS_EX_TOPMOST`, dynamic `WS_EX_NOACTIVATE`, `WS_EX_TRANSPARENT`, and layered alpha.
pub fn apply_styles(raw_hwnd: isize, state: &OverlayState) -> Result<(), OverlayError> {
    if raw_hwnd == 0 {
        return Err(OverlayError::InvalidWindowHandle);
    }

    let hwnd = HWND(raw_hwnd as *mut c_void);

    // SAFETY: `hwnd` is validated non-null and originates from Tauri's live main window.
    unsafe {
        let current_ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let mut next_ex = current_ex as u32;

        if state.always_on_top {
            next_ex |= WS_EX_TOPMOST.0;
        } else {
            next_ex &= !WS_EX_TOPMOST.0;
        }

        if state.effective_no_activate() {
            next_ex |= WS_EX_NOACTIVATE.0;
        } else {
            next_ex &= !WS_EX_NOACTIVATE.0;
        }

        if state.ghost_mode {
            next_ex |= WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
        } else {
            next_ex &= !WS_EX_TRANSPARENT.0;
            next_ex |= WS_EX_LAYERED.0;
        }

        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, next_ex as i32);

        let alpha = (state.clamped_opacity() * 255.0).round() as u8;
        SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA).map_err(|err| {
            OverlayError::PlatformFailure {
                detail: format!("SetLayeredWindowAttributes failed: {err}"),
            }
        })?;
        tracing::debug!(
            always_on_top = state.always_on_top,
            no_activate = state.effective_no_activate(),
            ghost_mode = state.ghost_mode,
            alpha,
            "Applied Windows overlay styles"
        );

        let z_order = if state.always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };

        SetWindowPos(
            hwnd,
            Some(z_order),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .map_err(|err| OverlayError::PlatformFailure {
            detail: format!("SetWindowPos failed: {err}"),
        })?;
    }

    Ok(())
}

/// Enumerate active monitors, work areas, and per-monitor DPI scales on Windows.
#[must_use]
pub fn enumerate_monitors() -> Vec<MonitorBounds> {
    let mut monitors: Vec<MonitorBounds> = Vec::new();
    let ptr = (&raw mut monitors) as isize;

    // SAFETY: `ptr` points to a valid local Vec for the synchronous duration of EnumDisplayMonitors.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(monitor_enum_proc), LPARAM(ptr));
    }

    monitors
}

unsafe extern "system" fn monitor_enum_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let vec_ptr = lparam.0 as *mut Vec<MonitorBounds>;
    if vec_ptr.is_null() {
        return BOOL(0);
    }

    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    // SAFETY: `hmonitor` is supplied by EnumDisplayMonitors and `vec_ptr` outlives this call.
    unsafe {
        if GetMonitorInfoW(hmonitor, &mut info).as_bool() {
            let mut dpi_x: u32 = 96;
            let mut dpi_y: u32 = 96;
            let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

            let rc = info.rcWork;
            let list = &mut *vec_ptr;
            let idx = list.len() + 1;
            list.push(MonitorBounds {
                name: format!("Display-{idx}"),
                work_area: WindowRect {
                    x: rc.left,
                    y: rc.top,
                    width: rc.right - rc.left,
                    height: rc.bottom - rc.top,
                },
                is_primary: (info.dwFlags & MONITORINFOF_PRIMARY_FLAG) != 0,
                scale_factor: f64::from(dpi_x) / 96.0,
            });
        }
    }

    BOOL(1)
}
