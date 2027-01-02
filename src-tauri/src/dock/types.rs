use daynote_core::DockEdge;
use serde::Serialize;

use crate::settings::DockHideMode;

use super::TOPMOST_HEAL_INTERVAL_MS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DockVisualState {
    Normal,
    Expanded,
    Hidden,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockStatePayload {
    pub window_label: String,
    pub note_id: String,
    pub dock_edge: Option<DockEdge>,
    pub visual_state: DockVisualState,
    pub auto_hide_paused: bool,
    pub dock_hide_mode: DockHideMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle_offset: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle_length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handle_thickness: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl RectPx {
    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

pub fn should_expand_after_pause_toggle(payload: &DockStatePayload) -> bool {
    payload.auto_hide_paused
        && payload.visual_state == DockVisualState::Hidden
        && payload.dock_edge.is_some()
}

/// Decides whether an OS `WindowEvent::Focused(true)` event on a docked-hidden window should
/// trigger expansion. Rejects passive OS focus transfers (e.g. when the user minimizes another
/// foreground window) unless the cursor is actually inside the window's edge trigger zone.
pub fn should_expand_on_focus(
    visual_state: DockVisualState,
    dock_edge: Option<DockEdge>,
    cursor_in_trigger: bool,
) -> bool {
    visual_state == DockVisualState::Hidden && dock_edge.is_some() && cursor_in_trigger
}

/// Decides whether the coordinator should run a periodic non-activating topmost health check
/// for a docked-hidden window. Skips healing while a fullscreen app/game is active.
pub fn should_attempt_topmost_heal(
    is_hidden: bool,
    fullscreen_active: bool,
    elapsed_since_last_ms: Option<u64>,
) -> bool {
    if !is_hidden || fullscreen_active {
        return false;
    }
    elapsed_since_last_ms.map_or(true, |ms| ms >= TOPMOST_HEAL_INTERVAL_MS)
}

/// Decides whether pressing the primary mouse button inside a hidden `Strip`-mode window's
/// edge trigger zone should expand it immediately (compensating for `WS_EX_NOACTIVATE`
/// suppressing OS `Focused(true)` events on direct clicks).
pub fn should_expand_strip_on_click(
    visual_state: DockVisualState,
    hide_mode: DockHideMode,
    mouse_down: bool,
    is_dragging_note_window: bool,
    cursor_in_trigger: bool,
) -> bool {
    visual_state == DockVisualState::Hidden
        && hide_mode == DockHideMode::Strip
        && mouse_down
        && !is_dragging_note_window
        && cursor_in_trigger
}

/// Decides whether an expanded docked window should stay open instead of starting its
/// auto-hide countdown.
pub fn should_keep_expanded_dock_open(
    auto_hide_paused: bool,
    mouse_down: bool,
    hold_open: bool,
    selection_hold: bool,
    typing_recently: bool,
    cursor_in_keep_open_zone: bool,
) -> bool {
    auto_hide_paused
        || mouse_down
        || hold_open
        || selection_hold
        || typing_recently
        || cursor_in_keep_open_zone
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl LogicalRect {
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

