use crate::{OverlayError, OverlayState};

/// Linux display server session kind detected at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxDisplayServer {
    X11,
    Wayland,
    Unknown,
}

#[must_use]
pub fn detect_display_server() -> LinuxDisplayServer {
    match std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "x11" => LinuxDisplayServer::X11,
        "wayland" => LinuxDisplayServer::Wayland,
        _ => LinuxDisplayServer::Unknown,
    }
}

/// Recommended Hyprland/KWin window rules so PinPane stays floating above fullscreen windows on Wayland.
#[must_use]
pub const fn wayland_compositor_hints() -> &'static str {
    "# Hyprland (~/.config/hypr/hyprland.conf)\n\
     windowrulev2 = float, class:^(pinpane)$\n\
     windowrulev2 = pin, class:^(pinpane)$\n\
     windowrulev2 = stayfocused, class:^(pinpane)$\n\
     # KDE KWin: Window Rules -> Window class: pinpane -> Keep above other windows: Force Yes"
}

pub fn apply_styles(_raw_handle: isize, state: &OverlayState) -> Result<(), OverlayError> {
    let session = detect_display_server();
    tracing::debug!(
        ?session,
        always_on_top = state.always_on_top,
        ghost_mode = state.ghost_mode,
        "Linux overlay style synchronized"
    );
    Ok(())
}
