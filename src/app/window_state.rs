//! Window visibility, focus tracking, and blur/reopen decision helpers.

use eframe::egui;
use std::time::{Duration, Instant};

/// Tracks window visibility, focus tracking, and interaction timestamps.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "tracks independent window visibility, focus, and drag-dispatch flags"
)]
pub(crate) struct WindowFocusState {
    pub(crate) is_visible: bool,
    pub(crate) has_been_focused: bool,
    pub(crate) was_inactive_since_hidden: bool,
    pub(crate) last_toggle_instant: Option<Instant>,
    pub(crate) last_drag_or_move_instant: Option<Instant>,
    pub(crate) last_outer_rect: Option<egui::Rect>,
    pub(crate) last_hide_instant: Option<Instant>,
    pub(crate) last_show_instant: Option<Instant>,
    pub(crate) drag_dispatched_for_press: bool,
}

impl WindowFocusState {
    #[must_use]
    pub(crate) fn for_startup(start_hidden: bool) -> Self {
        Self {
            is_visible: !start_hidden,
            last_hide_instant: start_hidden.then(Instant::now),
            last_show_instant: (!start_hidden).then(Instant::now),
            ..Self::default()
        }
    }
}

impl Default for WindowFocusState {
    fn default() -> Self {
        Self {
            is_visible: true,
            has_been_focused: false,
            was_inactive_since_hidden: false,
            last_toggle_instant: None,
            last_drag_or_move_instant: None,
            last_outer_rect: None,
            last_hide_instant: None,
            last_show_instant: Some(Instant::now()),
            drag_dispatched_for_press: false,
        }
    }
}

/// Policy and lifecycle guardrails for hide-on-blur evaluation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BlurPolicy {
    pub(crate) has_been_focused: bool,
    pub(crate) hide_on_blur_setting: bool,
    pub(crate) in_show_grace_period: bool,
}

/// Current window interaction state for hide-on-blur evaluation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BlurWindowState {
    pub(crate) is_minimized: bool,
    pub(crate) is_dragging_or_moving: bool,
    pub(crate) is_outside: bool,
}

/// Current OS activation/focus snapshot for reopen-on-focus evaluation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FocusActivationState {
    pub(crate) is_active: bool,
    pub(crate) is_focused: bool,
    pub(crate) is_minimized: bool,
}

/// Pure decision helper for whether a window should hide on blur.
#[must_use]
pub(crate) const fn should_hide_on_blur(policy: BlurPolicy, window: BlurWindowState) -> bool {
    policy.has_been_focused
        && policy.hide_on_blur_setting
        && !policy.in_show_grace_period
        && !window.is_minimized
        && !window.is_dragging_or_moving
        && window.is_outside
}

/// Pure decision helper for whether `drag_dispatched_for_press` may be cleared.
///
/// The guard must stay latched until `egui` actually observes pointer release
/// (`!pointer_down`) AND no native drag session is active. Clearing it early on
/// `take_native_drag_ended()` while `egui` still reports `pointer_down == true`
/// (e.g. on Windows when a repaint fires before the synthetic `WM_LBUTTONUP` is
/// processed) re-enters `DoDragDrop` on the very next frame, which consumes the
/// queued `WM_LBUTTONUP` and traps the UI in an infinite modal-drag freeze.
#[must_use]
pub(crate) const fn should_clear_drag_dispatched(
    pointer_down: bool,
    native_drag_active: bool,
) -> bool {
    !pointer_down && !native_drag_active
}

/// Pure decision helper for whether a hidden/minimized window should reopen on focus/activation.
#[must_use]
pub(crate) fn should_reopen_on_focus(
    was_inactive_since_hidden: bool,
    elapsed_since_hide: Option<Duration>,
    window: FocusActivationState,
) -> bool {
    if !was_inactive_since_hidden || !(window.is_active || window.is_focused) {
        return false;
    }
    // Once the OS has completed the hide/minimize transition (`was_inactive_since_hidden`),
    // an explicit focus of the non-minimized main window (e.g. Taskbar or Alt+Tab restore)
    // must wake `show_window` immediately so the frame never renders blank.
    if window.is_focused && !window.is_minimized {
        return true;
    }
    elapsed_since_hide.is_none_or(|d| d >= Duration::from_millis(350))
}

#[cfg(test)]
mod tests {
    use super::{
        should_clear_drag_dispatched, should_hide_on_blur, should_reopen_on_focus, BlurPolicy,
        BlurWindowState, FocusActivationState,
    };
    use std::time::Duration;

    #[test]
    fn test_should_hide_on_blur_guardrails() {
        let base_policy = BlurPolicy {
            has_been_focused: true,
            hide_on_blur_setting: true,
            in_show_grace_period: false,
        };
        let base_window = BlurWindowState {
            is_minimized: false,
            is_dragging_or_moving: false,
            is_outside: true,
        };

        // In show grace period: MUST NEVER hide on blur
        assert!(!should_hide_on_blur(
            BlurPolicy {
                in_show_grace_period: true,
                ..base_policy
            },
            base_window,
        ));

        // Window has not yet been focused: MUST NOT hide on blur
        assert!(!should_hide_on_blur(
            BlurPolicy {
                has_been_focused: false,
                ..base_policy
            },
            base_window,
        ));

        // Setting disabled: MUST NOT hide on blur
        assert!(!should_hide_on_blur(
            BlurPolicy {
                hide_on_blur_setting: false,
                ..base_policy
            },
            base_window,
        ));

        // Minimized: MUST NOT hide on blur
        assert!(!should_hide_on_blur(
            base_policy,
            BlurWindowState {
                is_minimized: true,
                ..base_window
            },
        ));

        // Dragging or moving: MUST NOT hide on blur
        assert!(!should_hide_on_blur(
            base_policy,
            BlurWindowState {
                is_dragging_or_moving: true,
                ..base_window
            },
        ));

        // Not outside (still active/focused): MUST NOT hide
        assert!(!should_hide_on_blur(
            base_policy,
            BlurWindowState {
                is_outside: false,
                ..base_window
            },
        ));

        // All conditions met: hides cleanly
        assert!(should_hide_on_blur(base_policy, base_window));
    }

    #[test]
    fn test_should_reopen_on_focus_guardrails() {
        let focused_visible = FocusActivationState {
            is_active: false,
            is_focused: true,
            is_minimized: false,
        };
        let active_only = FocusActivationState {
            is_active: true,
            is_focused: false,
            is_minimized: false,
        };

        // Has not yet observed inactivity after hide: MUST NOT reopen (even if focused)
        assert!(!should_reopen_on_focus(
            false,
            Some(Duration::from_millis(10)),
            focused_visible,
        ));

        // Still inactive and unfocused: MUST NOT reopen
        assert!(!should_reopen_on_focus(
            true,
            Some(Duration::from_millis(500)),
            FocusActivationState {
                is_active: false,
                is_focused: false,
                is_minimized: false,
            },
        ));

        // Explicit OS focus on non-minimized window reopens immediately even <350ms
        assert!(should_reopen_on_focus(
            true,
            Some(Duration::from_millis(80)),
            focused_visible,
        ));

        // Activation-only (without viewport focus) still respects 350ms cooldown
        assert!(!should_reopen_on_focus(
            true,
            Some(Duration::from_millis(80)),
            active_only,
        ));
        assert!(should_reopen_on_focus(
            true,
            Some(Duration::from_millis(400)),
            active_only,
        ));

        // Focused while still reporting minimized respects cooldown
        assert!(!should_reopen_on_focus(
            true,
            Some(Duration::from_millis(80)),
            FocusActivationState {
                is_active: true,
                is_focused: true,
                is_minimized: true,
            },
        ));
    }

    #[test]
    fn test_should_clear_drag_dispatched_requires_pointer_release() {
        // Stale pointer-down after modal OLE DoDragDrop returns: MUST NOT clear yet.
        assert!(!should_clear_drag_dispatched(true, false));
        // Native drag still active: MUST NOT clear.
        assert!(!should_clear_drag_dispatched(false, true));
        assert!(!should_clear_drag_dispatched(true, true));
        // Only clear once egui observes pointer release AND no native drag is active.
        assert!(should_clear_drag_dispatched(false, false));
    }
}
