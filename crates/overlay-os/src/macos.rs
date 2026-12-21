use crate::{OverlayError, OverlayState};

/// macOS `NSPanel` overlay settings mapped to Tauri's `tauri-nspanel` layer in `src-tauri`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacPanelPolicy {
    pub floating_level: bool,
    pub join_all_spaces: bool,
    pub non_activating: bool,
    pub ignores_mouse_events: bool,
}

#[must_use]
pub const fn policy_for(state: &OverlayState) -> MacPanelPolicy {
    MacPanelPolicy {
        floating_level: state.always_on_top,
        join_all_spaces: state.always_on_top,
        non_activating: state.effective_no_activate(),
        ignores_mouse_events: state.ghost_mode,
    }
}

pub fn apply_styles(_raw_handle: isize, state: &OverlayState) -> Result<(), OverlayError> {
    let policy = policy_for(state);
    tracing::debug!(?policy, "macOS overlay policy prepared for NSPanel bridge");
    Ok(())
}
