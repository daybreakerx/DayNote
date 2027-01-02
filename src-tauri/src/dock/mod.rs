mod animation;
mod coordinator;
mod geometry;
mod handle;
mod io;
mod state;
mod transitions;
mod types;

#[cfg(test)]
mod tests;

use crate::settings::{
    DEFAULT_DOCK_HANDLE_LENGTH, DEFAULT_DOCK_PEEK_WIDTH, DEFAULT_DOCK_STRIP_WIDTH,
    MAX_DOCK_HANDLE_LENGTH, MAX_DOCK_PEEK_WIDTH, MAX_DOCK_STRIP_WIDTH, MIN_DOCK_HANDLE_LENGTH,
    MIN_DOCK_PEEK_WIDTH, MIN_DOCK_STRIP_WIDTH,
};

#[allow(unused_imports)]
pub use geometry::{
    clamp_window_to_monitors, compute_expanded_position, compute_hidden_position,
    compute_hidden_position_with_peek, compute_new_note_position, compute_strip_hidden_position,
    compute_undocked_position, detect_snap_edge, dockable_edges_for, ease_out_cubic,
    find_merge_target_window, has_adjacent_monitor, header_band_rect, is_cursor_in_keep_open_zone,
    is_cursor_in_strip_trigger_zone, is_hidden_position_drifted, is_minimized_or_degenerate_rect,
    is_user_drag_move, is_valid_onscreen_rect, logical_rect_from_physical, nearest_dock_edge,
    note_logical_rect, should_auto_detach_dock, should_detach_dock, MergeCandidateRect,
};
#[allow(unused_imports)]
pub use handle::{
    build_dock_handle_visual, compute_minimal_hidden_along_pos, compute_staggered_handle_slots,
    compute_tag_clip_geometry, compute_tag_handle_rect, is_cursor_in_tag_trigger_zone,
    note_border_rgb, note_edge_rgb, preferred_handle_slot_for_rect, TagClipGeometry,
};
#[allow(unused_imports)]
pub use io::{
    read_all_monitor_full_rects, read_all_monitor_work_areas, read_monitor_full_rect,
    read_window_and_work_area, read_window_rect,
};
pub use state::DockManager;
#[allow(unused_imports)]
pub use types::{
    should_attempt_topmost_heal, should_expand_after_pause_toggle, should_expand_on_focus,
    should_expand_strip_on_click, should_keep_expanded_dock_open, DockStatePayload,
    DockVisualState, LogicalRect, RectPx,
};

pub const DOCK_STATE_EVENT: &str = "daynote://dock-state";

pub(super) const SNAP_THRESHOLD_LOGICAL: f64 = 16.0;
pub(super) const DETACH_THRESHOLD_LOGICAL: f64 = 36.0;
pub(super) const STRIP_WIDTH_LOGICAL: f64 = DEFAULT_DOCK_STRIP_WIDTH as f64;
pub(super) const MIN_STRIP_WIDTH_LOGICAL: f64 = MIN_DOCK_STRIP_WIDTH as f64;
pub(super) const MAX_STRIP_WIDTH_LOGICAL: f64 = MAX_DOCK_STRIP_WIDTH as f64;
pub(super) const HOVER_TRIGGER_PAD_LOGICAL: f64 = 8.0;
pub(super) const MIN_TRIGGER_SPAN_LOGICAL: f64 = 80.0;
pub(super) const PEEK_STRIP_LOGICAL: f64 = DEFAULT_DOCK_PEEK_WIDTH as f64;
pub(super) const MIN_PEEK_STRIP_LOGICAL: f64 = MIN_DOCK_PEEK_WIDTH as f64;
pub(super) const MAX_PEEK_STRIP_LOGICAL: f64 = MAX_DOCK_PEEK_WIDTH as f64;
pub(super) const HANDLE_LENGTH_LOGICAL: f64 = DEFAULT_DOCK_HANDLE_LENGTH as f64;
pub(super) const MIN_HANDLE_LENGTH_LOGICAL: f64 = MIN_DOCK_HANDLE_LENGTH as f64;
pub(super) const MAX_HANDLE_LENGTH_LOGICAL: f64 = MAX_DOCK_HANDLE_LENGTH as f64;
pub(super) const HANDLE_STAGGER_GAP_LOGICAL: f64 = 6.0;
pub(super) const MIN_HOVER_HIT_THICKNESS_LOGICAL: f64 = 5.0;
pub(super) const TAG_ALONG_PAD_LOGICAL: f64 = 1.0;
pub(super) const HOVER_LEAVE_MARGIN_LOGICAL: f64 = 16.0;
pub(super) const UNDOCK_NUDGE_LOGICAL: f64 = 18.0;

pub(super) const MOVE_DEBOUNCE_MS: u64 = 320;
pub(super) const HIDE_LEAVE_DELAY_MS: u64 = 380;
pub(super) const HOVER_EXPAND_DEBOUNCE_MS: u64 = 90;
pub(super) const STRIP_HOVER_EXPAND_DEBOUNCE_MS: u64 = 60;
pub(super) const ACTIVE_POLL_MS: u64 = 30;
pub(super) const HIDDEN_POLL_MS: u64 = 60;
pub(super) const IDLE_POLL_MS: u64 = 200;
pub(super) const TYPING_GRACE_MS: u64 = 2000;
pub(super) const ANIM_STEPS: usize = 12;
pub(super) const ANIM_STEP_MS: u64 = 12;
pub(super) const POST_ANIM_IGNORE_MS: u64 = 200;
pub(super) const POST_REVEAL_IGNORE_MS: u64 = 500;
pub(super) const SELF_HEAL_BASE_BACKOFF_MS: u64 = 400;
pub(super) const SELF_HEAL_MAX_BACKOFF_MS: u64 = 5_000;
pub(super) const SELF_HEAL_STYLE_INTERVAL_MS: u64 = 2_000;
pub(super) const TOPMOST_HEAL_INTERVAL_MS: u64 = 2_000;
pub const NEW_NOTE_GAP_LOGICAL: f64 = 16.0;
pub const NEW_NOTE_DOCK_MARGIN_LOGICAL: f64 = 48.0;
pub(super) const NEW_NOTE_GRID_STEP_LOGICAL: f64 = 24.0;
pub const HEADER_BAND_LOGICAL_HEIGHT: f64 = 44.0;
pub(super) const RESIZE_SUPPRESS_MERGE_MS: u64 = 120;

