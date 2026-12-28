# overlay-os

## Overview
Holds the floating-window state model, preset and off-screen-recovery geometry, and the per-OS call that applies overlay styles to a native window. Only Windows changes the window or enumerates monitors. The macOS and Linux apply functions only log and return Ok, and connected_monitors returns an empty list on every non-Windows OS. [src/lib.rs:apply_overlay_styles] [src/lib.rs:connected_monitors] [src/macos.rs:apply_styles] [src/linux.rs:apply_styles]

Citations are `[file:symbol]`, relative to this folder.

## Interface
- OverlayError: InvalidWindowHandle, or PlatformFailure { detail } [src/lib.rs:OverlayError]
- WindowPreset: Compact, SideRight, SideLeft, Standard (default), Maximized, Fullscreen; serialized in camelCase [src/lib.rs:WindowPreset]
- OverlayState: always_on_top, no_activate, three focus overrides (search, edit, settings), ghost_mode, opacity, pinned_app; camelCase serde with defaults for missing fields. Default is always on top, opacity 1.0, everything else off [src/lib.rs:OverlayState]
- OverlayState::effective_no_activate() -> bool and clamped_opacity() -> f32 (0.20 to 1.0) derive the values that get applied [src/lib.rs:OverlayState::effective_no_activate] [src/lib.rs:OverlayState::clamped_opacity]
- WindowRect (i32 x, y, width, height) and MonitorBounds (name, work_area, is_primary, scale_factor); camelCase serde [src/lib.rs:WindowRect] [src/lib.rs:MonitorBounds]
- compute_preset_rect(preset, work_area) -> Option<WindowRect>: target rectangle for a preset [src/lib.rs:compute_preset_rect]
- ensure_window_visible(saved, monitors) -> WindowRect: keeps a visible position, otherwise centers the window on the primary monitor, else the first monitor, else a 1280x720 area at the origin [src/lib.rs:ensure_window_visible]
- apply_overlay_styles(raw_handle: isize, &OverlayState) -> Result<(), OverlayError>: dispatches to the current OS module; returns Ok without action on other targets [src/lib.rs:apply_overlay_styles]
- connected_monitors() -> Vec<MonitorBounds>: real data on Windows, empty elsewhere [src/lib.rs:connected_monitors]
- Windows only: windows::apply_styles and windows::enumerate_monitors [src/windows.rs:apply_styles] [src/windows.rs:enumerate_monitors]
- macOS only: MacPanelPolicy, policy_for(&OverlayState), and apply_styles, which computes the policy but does not apply it [src/macos.rs:MacPanelPolicy] [src/macos.rs:policy_for] [src/macos.rs:apply_styles]
- Linux only: LinuxDisplayServer, detect_display_server(), wayland_compositor_hints() (static Hyprland/KWin rule text), and a log-only apply_styles [src/linux.rs:LinuxDisplayServer] [src/linux.rs:detect_display_server] [src/linux.rs:wayland_compositor_hints] [src/linux.rs:apply_styles]
- is_usable_trigger(vk) -> bool: false for keys and mouse buttons that cannot open the wheel during a drag [src/lib.rs:is_usable_trigger]
- drag: DragEvent, DropEvent and the crate-private DragTracker that decides when a drag plus the trigger key opens the wheel [src/drag.rs:DragTracker]
- Windows only, drag_windows: DragWatcher (own thread, sleeps without a trigger), DropSurface (invisible round drop window), show_round_topmost, hide_window, cursor_position, system_language_is_arabic, and per-user registry helpers [src/drag_windows.rs:DragWatcher] [src/drag_windows.rs:DropSurface]

## Invariants
- Create and drop a DropSurface on the UI thread, and never drop it from inside its own handler [src/drag_windows.rs:DropSurface]
- DropSurface::show starts OLE itself, because in the background no window exists that would have done it [src/drag_windows.rs:DropSurface::show]
- A trigger pressed during the drag opens the wheel at once; one held since before it waits until the pointer rests about 150 ms. Esc is watched here too, because with Alt held Windows uses it for switching windows [src/drag.rs:DragTracker]
- Files are caught by DropSurface, not by the WebView: a WebView created during a drag never receives the drop [src/drag_windows.rs:DropSurface]
- On Windows the raw handle must be a live window handle. The code rejects only zero; the unsafe block relies on the caller for the rest [src/windows.rs:apply_styles]
- Use effective_no_activate(), not the raw no_activate field, when applying focus behavior. Any focus override or ghost_mode must turn no-activate off so inputs can take typing [src/lib.rs:OverlayState::effective_no_activate] [src/windows.rs:apply_styles] [src/macos.rs:policy_for]
- Apply opacity through clamped_opacity(). The opacity field is public and unvalidated, so the 20% floor exists only in that method [src/lib.rs:OverlayState::clamped_opacity] [src/windows.rs:apply_styles]
- Callers must handle None from compute_preset_rect for Maximized and Fullscreen by using native window state APIs [src/lib.rs:compute_preset_rect]
- Preset and recovery sizes keep a 360x280 minimum, so the result can be larger than a very small work area [src/lib.rs:compute_preset_rect] [src/lib.rs:ensure_window_visible]
- Pass a non-empty monitor list to ensure_window_visible to preserve a saved position. An empty list always recenters in the 1280x720 fallback, and connected_monitors() is always empty off Windows [src/lib.rs:ensure_window_visible] [src/lib.rs:connected_monitors]
- A saved window counts as visible only if at least 48 px overlap one monitor's work area on both axes; saved rectangles and work areas must share one coordinate space [src/lib.rs:ensure_window_visible]
- WS_EX_LAYERED must stay set whether or not ghost mode is on, because opacity is applied through SetLayeredWindowAttributes. Ghost mode toggles only WS_EX_TRANSPARENT [src/windows.rs:apply_styles]

## Side Effects
- Windows: rewrites the window's extended style bits for topmost, no-activate, transparent and layered; the SetWindowLongW result is ignored [src/windows.rs:apply_styles]
- Windows: sets whole-window alpha, then changes z-order to topmost or not-topmost without moving, resizing or activating the window. A failure returns an error but does not undo earlier changes [src/windows.rs:apply_styles]
- Windows: queries the OS for monitor work areas and DPI. Enumeration and DPI failures are not reported; DPI starts at a 96 default [src/windows.rs:enumerate_monitors] [src/windows.rs:monitor_enum_proc]
- Linux: reads the XDG_SESSION_TYPE environment variable [src/linux.rs:detect_display_server]
- Emits a tracing debug event when styles are applied (Windows) or only prepared (macOS, Linux) [src/windows.rs:apply_styles] [src/macos.rs:apply_styles] [src/linux.rs:apply_styles]

## Verification
- Run: `cargo test -p overlay-os`
