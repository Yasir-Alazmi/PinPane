#[cfg(target_os = "windows")]
pub mod drag;
#[cfg(target_os = "windows")]
pub mod drag_windows;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod memory;
#[cfg(target_os = "windows")]
pub mod windows;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Virtual-key codes that can open the wheel. Windows itself ends a drag on the left, right and
/// middle mouse buttons and on Esc, so those can never work.
#[must_use]
pub const fn is_usable_trigger(vk: u16) -> bool {
    !matches!(vk, 0..=4 | 7 | 0x1B | 0xFF..)
}

/// Errors raised by OS window overlay operations.
#[derive(Debug, Error)]
pub enum OverlayError {
    #[error("invalid native window handle")]
    InvalidWindowHandle,

    #[error("OS windowing call failed: {detail}")]
    PlatformFailure { detail: String },
}

/// Named responsive window sizing presets across floating and full-screen modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowPreset {
    Compact,
    SideRight,
    SideLeft,
    #[default]
    Standard,
    Maximized,
    Fullscreen,
}

/// Cross-platform floating window behavior state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverlayState {
    pub always_on_top: bool,
    pub no_activate: bool,
    pub search_focus_override: bool,
    pub edit_focus_override: bool,
    pub settings_focus_override: bool,
    pub ghost_mode: bool,
    pub opacity: f32,
    pub pinned_app: Option<String>,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self {
            always_on_top: true,
            no_activate: false,
            search_focus_override: false,
            edit_focus_override: false,
            settings_focus_override: false,
            ghost_mode: false,
            opacity: 1.0,
            pinned_app: None,
        }
    }
}

impl OverlayState {
    /// Returns true when the window should avoid stealing keyboard focus from underlying apps.
    /// Temporarily yields during search (`Ctrl+F`), settings, or active Edit Mode so inputs accept typing.
    #[must_use]
    pub const fn effective_no_activate(&self) -> bool {
        self.no_activate
            && !self.search_focus_override
            && !self.edit_focus_override
            && !self.settings_focus_override
            && !self.ghost_mode
    }

    /// Returns opacity clamped safely to the readable 20%–100% range.
    #[must_use]
    pub fn clamped_opacity(&self) -> f32 {
        self.opacity.clamp(0.20, 1.0)
    }
}

/// Window rectangle in physical or logical desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Connected monitor work area and DPI scale factor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorBounds {
    pub name: String,
    pub work_area: WindowRect,
    pub is_primary: bool,
    pub scale_factor: f64,
}

/// Compute target physical rectangle for a window preset inside the given monitor `work_area`.
/// Returns `None` for `Maximized` and `Fullscreen` which are handled via native window state APIs.
#[must_use]
pub fn compute_preset_rect(preset: WindowPreset, work_area: WindowRect) -> Option<WindowRect> {
    let min_w = 360;
    let min_h = 280;
    let max_w = work_area.width.max(min_w);
    let max_h = work_area.height.max(min_h);

    match preset {
        WindowPreset::Compact => {
            let w = 420.min(max_w);
            let h = 560.min(max_h);
            Some(WindowRect {
                x: work_area.x + max_w - w - 16.min((max_w - w).max(0)),
                y: work_area.y + 24.min((max_h - h).max(0)),
                width: w,
                height: h,
            })
        }
        WindowPreset::SideLeft => {
            let w = (max_w / 2).max(min_w).min(max_w);
            Some(WindowRect {
                x: work_area.x,
                y: work_area.y,
                width: w,
                height: max_h,
            })
        }
        WindowPreset::SideRight => {
            let w = (max_w / 2).max(min_w).min(max_w);
            Some(WindowRect {
                x: work_area.x + (max_w - w),
                y: work_area.y,
                width: w,
                height: max_h,
            })
        }
        WindowPreset::Standard => {
            let w = 1120.min(max_w);
            let h = 760.min(max_h);
            Some(WindowRect {
                x: work_area.x + (max_w - w) / 2,
                y: work_area.y + (max_h - h) / 2,
                width: w,
                height: h,
            })
        }
        WindowPreset::Maximized | WindowPreset::Fullscreen => None,
    }
}

/// Ensures saved window coordinates stay visible on at least one connected monitor.
/// Automatically recovers windows stranded off-screen when an external display is disconnected.
#[must_use]
pub fn ensure_window_visible(saved: WindowRect, monitors: &[MonitorBounds]) -> WindowRect {
    let min_visible_px = 48;
    let width = saved.width.max(360);
    let height = saved.height.max(280);

    let is_visible_on_any = monitors.iter().any(|monitor| {
        let m = monitor.work_area;
        let overlap_x = (saved.x + width).min(m.x + m.width) - saved.x.max(m.x);
        let overlap_y = (saved.y + height).min(m.y + m.height) - saved.y.max(m.y);
        overlap_x >= min_visible_px && overlap_y >= min_visible_px
    });

    if is_visible_on_any {
        return WindowRect {
            width,
            height,
            ..saved
        };
    }

    let fallback = monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map(|m| m.work_area)
        .unwrap_or(WindowRect {
            x: 0,
            y: 0,
            width: 1280,
            height: 720,
        });

    let clamped_w = width.min(fallback.width.max(360));
    let clamped_h = height.min(fallback.height.max(280));
    let centered_x = fallback.x + ((fallback.width - clamped_w) / 2).max(0);
    let centered_y = fallback.y + ((fallback.height - clamped_h) / 2).max(0);

    WindowRect {
        x: centered_x,
        y: centered_y,
        width: clamped_w,
        height: clamped_h,
    }
}

/// Apply native OS overlay styles for a platform window handle.
pub fn apply_overlay_styles(raw_handle: isize, state: &OverlayState) -> Result<(), OverlayError> {
    #[cfg(target_os = "windows")]
    {
        windows::apply_styles(raw_handle, state)
    }
    #[cfg(target_os = "macos")]
    {
        macos::apply_styles(raw_handle, state)
    }
    #[cfg(target_os = "linux")]
    {
        linux::apply_styles(raw_handle, state)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let _ = (raw_handle, state);
        Ok(())
    }
}

/// Enumerate currently connected monitor work areas.
#[must_use]
pub fn connected_monitors() -> Vec<MonitorBounds> {
    #[cfg(target_os = "windows")]
    {
        windows::enumerate_monitors()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_monitors() -> Vec<MonitorBounds> {
        vec![MonitorBounds {
            name: "Primary".to_owned(),
            work_area: WindowRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1040,
            },
            is_primary: true,
            scale_factor: 1.0,
        }]
    }

    #[test]
    fn buttons_that_cancel_a_drag_are_refused() {
        for vk in [0, 1, 2, 4, 0x1B] {
            assert!(!is_usable_trigger(vk), "{vk}");
        }
        for vk in [5, 6, 0x11, 0x51, 0x77] {
            assert!(is_usable_trigger(vk), "{vk}");
        }
    }

    #[test]
    fn recovers_window_when_external_monitor_disconnected() {
        let saved_on_disconnected = WindowRect {
            x: 2400,
            y: 120,
            width: 800,
            height: 600,
        };
        let recovered = ensure_window_visible(saved_on_disconnected, &sample_monitors());
        assert!(recovered.x >= 0 && recovered.x + recovered.width <= 1920);
        assert!(recovered.y >= 0 && recovered.y + recovered.height <= 1040);
    }

    #[test]
    fn keeps_window_position_when_still_visible() {
        let saved = WindowRect {
            x: 100,
            y: 80,
            width: 700,
            height: 500,
        };
        let result = ensure_window_visible(saved, &sample_monitors());
        assert_eq!(result, saved);
    }

    #[test]
    fn dynamic_no_activate_yields_during_search_override() {
        let mut state = OverlayState {
            no_activate: true,
            ..OverlayState::default()
        };
        assert!(state.effective_no_activate());
        state.search_focus_override = true;
        assert!(!state.effective_no_activate());
        state.search_focus_override = false;
        assert!(state.effective_no_activate());

        state.edit_focus_override = true;
        state.settings_focus_override = true;
        assert!(!state.effective_no_activate());
        state.settings_focus_override = false;
        assert!(!state.effective_no_activate());
        state.edit_focus_override = false;
        assert!(state.effective_no_activate());
    }

    #[test]
    fn computes_responsive_window_presets_inside_monitor_bounds() {
        let area = WindowRect {
            x: 100,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let compact = compute_preset_rect(WindowPreset::Compact, area);
        assert_eq!(compact.map(|r| (r.width, r.height)), Some((420, 560)));

        let right = compute_preset_rect(WindowPreset::SideRight, area);
        assert_eq!(right.map(|r| (r.x, r.width, r.height)), Some((1060, 960, 1040)));

        let left = compute_preset_rect(WindowPreset::SideLeft, area);
        assert_eq!(left.map(|r| (r.x, r.width, r.height)), Some((100, 960, 1040)));

        let std = compute_preset_rect(WindowPreset::Standard, area);
        assert_eq!(std.map(|r| (r.width, r.height)), Some((1120, 760)));

        assert!(compute_preset_rect(WindowPreset::Fullscreen, area).is_none());
        assert!(compute_preset_rect(WindowPreset::Maximized, area).is_none());
    }
}
