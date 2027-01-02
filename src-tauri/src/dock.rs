use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use daynote_core::{DockEdge, Note, NoteColor, TabGroupPatch};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

use crate::commands::AppState;
use crate::platform;
use crate::settings::{
    DockHideMode, DEFAULT_DOCK_HANDLE_LENGTH, DEFAULT_DOCK_PEEK_WIDTH, DEFAULT_DOCK_STRIP_WIDTH,
    MAX_DOCK_HANDLE_LENGTH, MAX_DOCK_PEEK_WIDTH, MAX_DOCK_STRIP_WIDTH, MIN_DOCK_HANDLE_LENGTH,
    MIN_DOCK_PEEK_WIDTH, MIN_DOCK_STRIP_WIDTH,
};
use crate::windows::{
    MergePreviewPayload, WindowHost, WindowRegistry, MERGE_PREVIEW_EVENT,
};

pub const DOCK_STATE_EVENT: &str = "daynote://dock-state";

const SNAP_THRESHOLD_LOGICAL: f64 = 16.0;
const DETACH_THRESHOLD_LOGICAL: f64 = 36.0;
const STRIP_WIDTH_LOGICAL: f64 = DEFAULT_DOCK_STRIP_WIDTH as f64;
const MIN_STRIP_WIDTH_LOGICAL: f64 = MIN_DOCK_STRIP_WIDTH as f64;
const MAX_STRIP_WIDTH_LOGICAL: f64 = MAX_DOCK_STRIP_WIDTH as f64;
const HOVER_TRIGGER_PAD_LOGICAL: f64 = 8.0;
const MIN_TRIGGER_SPAN_LOGICAL: f64 = 80.0;
const PEEK_STRIP_LOGICAL: f64 = DEFAULT_DOCK_PEEK_WIDTH as f64;
const MIN_PEEK_STRIP_LOGICAL: f64 = MIN_DOCK_PEEK_WIDTH as f64;
const MAX_PEEK_STRIP_LOGICAL: f64 = MAX_DOCK_PEEK_WIDTH as f64;
const HANDLE_LENGTH_LOGICAL: f64 = DEFAULT_DOCK_HANDLE_LENGTH as f64;
const MIN_HANDLE_LENGTH_LOGICAL: f64 = MIN_DOCK_HANDLE_LENGTH as f64;
const MAX_HANDLE_LENGTH_LOGICAL: f64 = MAX_DOCK_HANDLE_LENGTH as f64;
const HANDLE_STAGGER_GAP_LOGICAL: f64 = 6.0;
const MIN_HOVER_HIT_THICKNESS_LOGICAL: f64 = 5.0;
const TAG_ALONG_PAD_LOGICAL: f64 = 1.0;
const HOVER_LEAVE_MARGIN_LOGICAL: f64 = 16.0;
const UNDOCK_NUDGE_LOGICAL: f64 = 18.0;

const MOVE_DEBOUNCE_MS: u64 = 320;
const HIDE_LEAVE_DELAY_MS: u64 = 380;
const HOVER_EXPAND_DEBOUNCE_MS: u64 = 90;
const STRIP_HOVER_EXPAND_DEBOUNCE_MS: u64 = 60;
const ACTIVE_POLL_MS: u64 = 30;
const HIDDEN_POLL_MS: u64 = 60;
const IDLE_POLL_MS: u64 = 200;
const TYPING_GRACE_MS: u64 = 2000;
const ANIM_STEPS: usize = 12;
const ANIM_STEP_MS: u64 = 12;
const POST_ANIM_IGNORE_MS: u64 = 200;
const POST_REVEAL_IGNORE_MS: u64 = 500;
const SELF_HEAL_BASE_BACKOFF_MS: u64 = 400;
const SELF_HEAL_MAX_BACKOFF_MS: u64 = 5_000;
const SELF_HEAL_STYLE_INTERVAL_MS: u64 = 2_000;
const TOPMOST_HEAL_INTERVAL_MS: u64 = 2_000;
pub const NEW_NOTE_GAP_LOGICAL: f64 = 16.0;
pub const NEW_NOTE_DOCK_MARGIN_LOGICAL: f64 = 48.0;
const NEW_NOTE_GRID_STEP_LOGICAL: f64 = 24.0;
pub const HEADER_BAND_LOGICAL_HEIGHT: f64 = 44.0;
const RESIZE_SUPPRESS_MERGE_MS: u64 = 120;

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

fn rects_overlap(a: LogicalRect, b: LogicalRect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

fn overlaps_any(rect: LogicalRect, existing: &[LogicalRect]) -> bool {
    existing.iter().any(|other| rects_overlap(rect, *other))
}

fn overlap_area(a: LogicalRect, b: LogicalRect) -> f64 {
    let overlap_w = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
    let overlap_h = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
    overlap_w * overlap_h
}

fn compute_safe_bounds(
    work_area: LogicalRect,
    width: f64,
    height: f64,
    dockable_edges: &[DockEdge],
) -> (f64, f64, f64, f64) {
    let left_margin = if dockable_edges.contains(&DockEdge::Left) {
        NEW_NOTE_DOCK_MARGIN_LOGICAL
    } else {
        0.0
    };
    let right_margin = if dockable_edges.contains(&DockEdge::Right) {
        NEW_NOTE_DOCK_MARGIN_LOGICAL
    } else {
        0.0
    };
    let top_margin = if dockable_edges.contains(&DockEdge::Top) {
        NEW_NOTE_DOCK_MARGIN_LOGICAL
    } else {
        0.0
    };
    let min_x = work_area.x + left_margin;
    let max_x = work_area.right() - width - right_margin;
    let min_y = work_area.y + top_margin;
    let max_y = work_area.bottom() - height;

    let (min_x, max_x) = if max_x >= min_x {
        (min_x, max_x)
    } else {
        let fallback = work_area.x + ((work_area.width - width) / 2.0).max(0.0);
        (fallback, fallback)
    };
    let (min_y, max_y) = if max_y >= min_y {
        (min_y, max_y)
    } else {
        let fallback = work_area.y + ((work_area.height - height) / 2.0).max(0.0);
        (fallback, fallback)
    };
    (min_x, min_y, max_x, max_y)
}

fn fits_bounds(rect: LogicalRect, bounds: (f64, f64, f64, f64)) -> bool {
    rect.x >= bounds.0 - 0.01
        && rect.y >= bounds.1 - 0.01
        && rect.x <= bounds.2 + 0.01
        && rect.y <= bounds.3 + 0.01
}

fn clamp_to_bounds(rect: LogicalRect, bounds: (f64, f64, f64, f64)) -> LogicalRect {
    LogicalRect {
        x: rect.x.clamp(bounds.0, bounds.2.max(bounds.0)),
        y: rect.y.clamp(bounds.1, bounds.3.max(bounds.1)),
        ..rect
    }
}

fn axis_candidates(min: f64, max: f64) -> Vec<f64> {
    if max <= min + 0.01 {
        return vec![min];
    }
    let mut values = Vec::new();
    let mut value = min;
    while value < max - 0.01 {
        values.push(value);
        value += NEW_NOTE_GRID_STEP_LOGICAL;
    }
    values.push(max);
    values
}

/// Chooses a logical top-left position for a newly created note.
///
/// The placement tries to sit beside the anchor note with a 16 logical pixel gap (right, left,
/// bottom, top) without overlapping any existing note, and always keeps at least 48 logical
/// pixels away from every dockable outer screen edge so new notes never auto-snap on creation.
pub fn compute_new_note_position(
    new_width: f64,
    new_height: f64,
    anchor: Option<LogicalRect>,
    existing: &[LogicalRect],
    work_area: LogicalRect,
    dockable_edges: &[DockEdge],
) -> (f64, f64) {
    let width = new_width.max(1.0);
    let height = new_height.max(1.0);
    let bounds = compute_safe_bounds(work_area, width, height, dockable_edges);
    let make_rect = |x: f64, y: f64| LogicalRect {
        x,
        y,
        width,
        height,
    };

    if let Some(anchor) = anchor {
        let gap = NEW_NOTE_GAP_LOGICAL;
        let preferred = [
            make_rect(anchor.right() + gap, anchor.y),
            make_rect(anchor.x - gap - width, anchor.y),
            make_rect(anchor.x, anchor.bottom() + gap),
            make_rect(anchor.x, anchor.y - gap - height),
        ];
        for candidate in preferred {
            if fits_bounds(candidate, bounds) && !overlaps_any(candidate, existing) {
                return (candidate.x, candidate.y);
            }
        }
    } else {
        let base_x = work_area.x + ((work_area.width - width) / 2.0).max(0.0);
        let base_y = work_area.y + ((work_area.height - height) / 2.0).max(0.0);
        let cascade = (existing.len() % 6) as f64 * 24.0;
        let base = clamp_to_bounds(make_rect(base_x + cascade, base_y + cascade), bounds);
        if !overlaps_any(base, existing) {
            return (base.x, base.y);
        }
    }

    let target_center = anchor
        .map(|a| (a.x + a.width / 2.0, a.y + a.height / 2.0))
        .unwrap_or((
            work_area.x + work_area.width / 2.0,
            work_area.y + work_area.height / 2.0,
        ));
    let xs = axis_candidates(bounds.0, bounds.2);
    let ys = axis_candidates(bounds.1, bounds.3);
    let mut best_free: Option<(f64, f64, f64)> = None;
    let mut best_any: Option<(f64, f64, f64, f64)> = None;

    for &y in &ys {
        for &x in &xs {
            let rect = make_rect(x, y);
            let overlap: f64 = existing.iter().map(|e| overlap_area(rect, *e)).sum();
            let dx = (x + width / 2.0) - target_center.0;
            let dy = (y + height / 2.0) - target_center.1;
            let distance = dx * dx + dy * dy;
            if overlap <= 0.01 {
                if best_free.map_or(true, |(best_distance, _, _)| distance < best_distance) {
                    best_free = Some((distance, x, y));
                }
            } else if best_any.map_or(true, |(best_overlap, best_distance, _, _)| {
                overlap < best_overlap - 0.01
                    || ((overlap - best_overlap).abs() <= 0.01 && distance < best_distance)
            }) {
                best_any = Some((overlap, distance, x, y));
            }
        }
    }

    if let Some((_, x, y)) = best_free {
        return (x, y);
    }
    if let Some((_, _, x, y)) = best_any {
        return (x, y);
    }
    let fallback_x = work_area.x + ((work_area.width - width) / 2.0).max(0.0);
    let fallback_y = work_area.y + ((work_area.height - height) / 2.0).max(0.0);
    let fallback = clamp_to_bounds(make_rect(fallback_x, fallback_y), bounds);
    (fallback.x, fallback.y)
}

pub fn logical_rect_from_physical(rect: RectPx, scale: f64) -> LogicalRect {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    LogicalRect {
        x: rect.x as f64 / safe_scale,
        y: rect.y as f64 / safe_scale,
        width: rect.width as f64 / safe_scale,
        height: rect.height as f64 / safe_scale,
    }
}

pub fn note_logical_rect(note: &Note) -> LogicalRect {
    let meta = &note.meta;
    LogicalRect {
        x: meta.x,
        y: meta.y,
        width: meta.width.max(240.0),
        height: if meta.collapsed {
            44.0
        } else {
            meta.height.max(180.0)
        },
    }
}

pub fn dockable_edges_for(current_full: RectPx, all_full_monitors: &[RectPx]) -> Vec<DockEdge> {
    [DockEdge::Left, DockEdge::Right, DockEdge::Top]
        .into_iter()
        .filter(|edge| !has_adjacent_monitor(current_full, *edge, all_full_monitors))
        .collect()
}

pub fn ease_out_cubic(t: f64) -> f64 {
    let clamped = t.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

/// Checks whether a settled geometry change represents an actual user drag (position changed
/// while window size stayed effectively constant), filtering out resizes from the left/top
/// border and spurious OS move notifications.
pub fn is_user_drag_move(prev: Option<RectPx>, current: RectPx) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    let dx = (current.x - prev.x).abs();
    let dy = (current.y - prev.y).abs();
    let dw = (current.width - prev.width).abs();
    let dh = (current.height - prev.height).abs();
    (dx > 2 || dy > 2) && dw <= 2 && dh <= 2
}

/// Checks whether another monitor directly touches `current` along `edge`,
/// so dragging across a multi-monitor seam does not falsely auto-dock.
pub fn has_adjacent_monitor(current: RectPx, edge: DockEdge, all: &[RectPx]) -> bool {
    const SEAM_TOLERANCE: i32 = 24;
    for other in all {
        if *other == current {
            continue;
        }
        match edge {
            DockEdge::Left => {
                let touches_x = (other.right() - current.x).abs() <= SEAM_TOLERANCE;
                let overlaps_y = other.y < current.bottom() && other.bottom() > current.y;
                if touches_x && overlaps_y {
                    return true;
                }
            }
            DockEdge::Right => {
                let touches_x = (other.x - current.right()).abs() <= SEAM_TOLERANCE;
                let overlaps_y = other.y < current.bottom() && other.bottom() > current.y;
                if touches_x && overlaps_y {
                    return true;
                }
            }
            DockEdge::Top => {
                let touches_y = (other.bottom() - current.y).abs() <= SEAM_TOLERANCE;
                let overlaps_x = other.x < current.right() && other.right() > current.x;
                if touches_y && overlaps_x {
                    return true;
                }
            }
        }
    }
    false
}

/// Detects whether a normal window stopped close enough to an outer screen edge to auto-dock.
/// Rejects extreme off-screen coordinates (such as Windows minimized `(-32000, -32000)`).
pub fn detect_snap_edge(
    win: RectPx,
    work: RectPx,
    current_full: RectPx,
    all_full_monitors: &[RectPx],
    scale: f64,
) -> Option<DockEdge> {
    let thresh = (SNAP_THRESHOLD_LOGICAL * scale).round() as i32;
    let half_w = (win.width / 2).max(1);
    let half_h = (win.height / 2).max(1);

    let dist_left = (win.x - work.x).abs();
    let dist_right = (work.right() - win.right()).abs();
    let dist_top = (win.y - work.y).abs();

    let near_left = win.x <= work.x + thresh && win.x >= work.x - half_w;
    let near_right = win.right() >= work.right() - thresh && win.right() <= work.right() + half_w;
    let near_top = win.y <= work.y + thresh && win.y >= work.y - half_h;

    let mut best: Option<(DockEdge, i32)> = None;
    let candidates = [
        (DockEdge::Left, dist_left, near_left),
        (DockEdge::Right, dist_right, near_right),
        (DockEdge::Top, dist_top, near_top),
    ];

    for (edge, dist, near) in candidates {
        if !near || has_adjacent_monitor(current_full, edge, all_full_monitors) {
            continue;
        }
        if best.map_or(true, |(_, d)| dist < d) {
            best = Some((edge, dist));
        }
    }
    best.map(|(edge, _)| edge)
}

/// Picks the closest dockable outer edge (Left, Right, or Top) for manual one-click docking,
/// skipping inner seams shared with adjacent monitors.
pub fn nearest_dock_edge(
    win: RectPx,
    work: RectPx,
    current_full: RectPx,
    all_full_monitors: &[RectPx],
) -> DockEdge {
    let dist_left = (win.x - work.x).abs();
    let dist_right = (work.right() - win.right()).abs();
    let dist_top = (win.y - work.y).abs();

    let candidates = [
        (DockEdge::Left, dist_left),
        (DockEdge::Right, dist_right),
        (DockEdge::Top, dist_top),
    ];

    candidates
        .into_iter()
        .filter(|(edge, _)| !has_adjacent_monitor(current_full, *edge, all_full_monitors))
        .min_by_key(|(_, dist)| *dist)
        .map(|(edge, _)| edge)
        .unwrap_or(DockEdge::Top)
}

/// Returns true when `win` has degenerate size or Windows' minimized sentinel coordinates
/// (`(-32000, -32000)`), which must never trigger dock detach or overwrite persisted geometry.
pub fn is_minimized_or_degenerate_rect(win: RectPx) -> bool {
    const MINIMIZED_SENTINEL_BOUND: i32 = -30_000;
    win.width <= 0
        || win.height <= 0
        || win.x <= MINIMIZED_SENTINEL_BOUND
        || win.y <= MINIMIZED_SENTINEL_BOUND
}

/// Returns true when `win` and `work` have valid positive geometry, `win` is not minimized,
/// and `win` intersects `work` by at least 1 pixel.
pub fn is_valid_onscreen_rect(win: RectPx, work: RectPx) -> bool {
    !is_minimized_or_degenerate_rect(win)
        && work.width > 0
        && work.height > 0
        && win.x < work.right()
        && win.right() > work.x
        && win.y < work.bottom()
        && win.bottom() > work.y
}

/// Checks if the docked side of the window has been dragged far enough away from the edge to undock.
/// Measures only the docked side so resizing the opposite border does not falsely detach, and rejects
/// minimized sentinel (`(-32000, -32000)`) or completely off-screen coordinates.
pub fn should_detach_dock(win: RectPx, work: RectPx, edge: DockEdge, scale: f64) -> bool {
    if !is_valid_onscreen_rect(win, work) {
        return false;
    }
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let thresh = (DETACH_THRESHOLD_LOGICAL * safe_scale).round() as i32;
    match edge {
        DockEdge::Left => (win.x - work.x) > thresh,
        DockEdge::Right => (work.right() - win.right()) > thresh,
        DockEdge::Top => (win.y - work.y) > thresh,
    }
}

/// Decides whether a settled geometry update on a docked window should auto-undock.
/// Requires an explicit user drag gesture (`user_drag_detected`) so passive OS-initiated moves
/// (e.g. Windows account switch, lock screen, DPI/display topology changes) never cancel docking.
pub fn should_auto_detach_dock(
    user_drag_detected: bool,
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
) -> bool {
    user_drag_detected && should_detach_dock(win, work, edge, scale)
}

pub fn compute_expanded_position(win: RectPx, work: RectPx, edge: DockEdge) -> (i32, i32) {
    let max_x = (work.right() - win.width).max(work.x);
    let max_y = (work.bottom() - win.height).max(work.y);
    match edge {
        DockEdge::Left => (work.x, win.y.clamp(work.y, max_y)),
        DockEdge::Right => (work.right() - win.width, win.y.clamp(work.y, max_y)),
        DockEdge::Top => (win.x.clamp(work.x, max_x), work.y),
    }
}

pub fn compute_hidden_position_with_peek(
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
    peek_strip_logical: f64,
) -> (i32, i32) {
    let clamped_peek = peek_strip_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let peek = (clamped_peek * scale).round().max(MIN_PEEK_STRIP_LOGICAL) as i32;
    let (exp_x, exp_y) = compute_expanded_position(win, work, edge);
    match edge {
        DockEdge::Left => (work.x - win.width + peek, exp_y),
        DockEdge::Right => (work.right() - peek, exp_y),
        DockEdge::Top => (exp_x, work.y - win.height + peek),
    }
}

#[allow(dead_code)]
pub fn compute_hidden_position(
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
) -> (i32, i32) {
    compute_hidden_position_with_peek(win, work, edge, scale, PEEK_STRIP_LOGICAL)
}

pub fn compute_strip_hidden_position(
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
    strip_width_logical: f64,
) -> (i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_strip =
        strip_width_logical.clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL);
    let strip_px = (clamped_strip * safe_scale)
        .round()
        .max(MIN_STRIP_WIDTH_LOGICAL) as i32;
    let (exp_x, exp_y) = compute_expanded_position(win, work, edge);
    match edge {
        DockEdge::Left => (work.x - win.width + strip_px, exp_y),
        DockEdge::Right => (work.right() - strip_px, exp_y),
        DockEdge::Top => (exp_x, work.y - win.height + strip_px),
    }
}

pub fn is_cursor_in_strip_trigger_zone(
    cx: f64,
    cy: f64,
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
    strip_width_logical: f64,
) -> bool {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_strip =
        strip_width_logical.clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL);
    let pad = HOVER_TRIGGER_PAD_LOGICAL * safe_scale;
    let band = (clamped_strip + HOVER_TRIGGER_PAD_LOGICAL) * safe_scale;
    let outer_pad = 2.0 * safe_scale;
    let min_span = MIN_TRIGGER_SPAN_LOGICAL * safe_scale;

    match edge {
        DockEdge::Left => {
            let center_y = win.y as f64 + (win.height as f64) / 2.0;
            let half_h = (win.height as f64).max(min_span) / 2.0 + pad;
            cx >= work.x as f64 - outer_pad
                && cx <= work.x as f64 + band
                && cy >= center_y - half_h
                && cy <= center_y + half_h
        }
        DockEdge::Right => {
            let center_y = win.y as f64 + (win.height as f64) / 2.0;
            let half_h = (win.height as f64).max(min_span) / 2.0 + pad;
            cx >= work.right() as f64 - band
                && cx <= work.right() as f64 + outer_pad
                && cy >= center_y - half_h
                && cy <= center_y + half_h
        }
        DockEdge::Top => {
            let center_x = win.x as f64 + (win.width as f64) / 2.0;
            let half_w = (win.width as f64).max(min_span) / 2.0 + pad;
            cy >= work.y as f64 - outer_pad
                && cy <= work.y as f64 + band
                && cx >= center_x - half_w
                && cx <= center_x + half_w
        }
    }
}

/// Checks whether a docked-hidden window's actual physical position has drifted away from its
/// expected off-screen hidden position (e.g. OS clamping off-screen windows back into the
/// work area after a display topology change).
pub fn is_hidden_position_drifted(
    win: RectPx,
    expected_x: i32,
    expected_y: i32,
    scale: f64,
) -> bool {
    let tolerance = (8.0 * scale).round().max(6.0) as i32;
    (win.x - expected_x).abs() > tolerance || (win.y - expected_y).abs() > tolerance
}

pub fn compute_undocked_position(
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
) -> (i32, i32) {
    let nudge = (UNDOCK_NUDGE_LOGICAL * scale).round() as i32;
    let (exp_x, exp_y) = compute_expanded_position(win, work, edge);
    match edge {
        DockEdge::Left => (exp_x + nudge, exp_y),
        DockEdge::Right => (exp_x - nudge, exp_y),
        DockEdge::Top => (exp_x, exp_y + nudge),
    }
}

/// Computes non-overlapping physical start coordinates along a docked edge for a group
/// of bookmark handles. Sorts deterministically by `(preferred_start, id)`, pushes overlapping
/// slots forward by `prev_end + gap`, and shifts overflowing tail groups back inside
/// `[work_min + margin, work_max - margin - length]`.
pub fn compute_staggered_handle_slots(
    items: &[(String, i32, i32)],
    work_bounds: (i32, i32),
    gap: i32,
) -> HashMap<String, i32> {
    let mut result = HashMap::with_capacity(items.len());
    if items.is_empty() {
        return result;
    }

    let gap = gap.max(0);
    let margin = gap;
    let (raw_min, raw_max) = work_bounds;
    let (min_bound, max_bound) = if raw_max - raw_min > margin * 2 {
        (raw_min + margin, raw_max - margin)
    } else {
        (raw_min, raw_max.max(raw_min))
    };

    let mut sorted: Vec<(&str, i32, i32)> = items
        .iter()
        .map(|(id, pref, len)| (id.as_str(), *pref, (*len).max(1)))
        .collect();
    sorted.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));

    let mut starts: Vec<i32> = Vec::with_capacity(sorted.len());
    let mut cursor = min_bound;
    for &(_, pref, len) in &sorted {
        let max_start = (max_bound - len).max(min_bound);
        let desired = pref.clamp(min_bound, max_start);
        let start = desired.max(cursor);
        starts.push(start);
        cursor = start + len + gap;
    }

    if let Some(&last_start) = starts.last() {
        let last_len = sorted[sorted.len() - 1].2;
        if last_start + last_len > max_bound {
            let last_idx = starts.len() - 1;
            starts[last_idx] = (max_bound - last_len).max(min_bound);
            for i in (0..last_idx).rev() {
                let len = sorted[i].2;
                let max_allowed = starts[i + 1] - gap - len;
                if starts[i] > max_allowed {
                    starts[i] = max_allowed;
                }
            }
        }
    }

    for (i, &(id, _, len)) in sorted.iter().enumerate() {
        let max_start = (max_bound - len).max(min_bound);
        result.insert(id.to_string(), starts[i].clamp(min_bound, max_start));
    }

    result
}

/// Shifts a window's along-edge coordinate minimally so `[slot_start, slot_start + slot_len]`
/// fits inside `[hidden_along, hidden_along + win_span]`.
pub fn compute_minimal_hidden_along_pos(
    exp_along: i32,
    win_span: i32,
    slot_start: i32,
    slot_len: i32,
) -> i32 {
    let slot_end = slot_start + slot_len;
    if slot_start < exp_along {
        slot_start
    } else if slot_end > exp_along + win_span {
        slot_end - win_span
    } else {
        exp_along
    }
}

pub fn note_edge_rgb(color: NoteColor) -> (u8, u8, u8) {
    match color {
        NoteColor::Yellow => (0xF5, 0xED, 0xC0),
        NoteColor::Pink => (0xF8, 0xCE, 0xDD),
        NoteColor::Mint => (0xC9, 0xEB, 0xD9),
        NoteColor::Sky => (0xCA, 0xE5, 0xFC),
        NoteColor::Lavender => (0xE1, 0xD3, 0xFC),
        NoteColor::Graphite => (0x1F, 0x21, 0x25),
    }
}

pub fn note_border_rgb(color: NoteColor) -> (u8, u8, u8) {
    match color {
        NoteColor::Yellow => (0xE7, 0xDD, 0xB0),
        NoteColor::Pink => (0xEC, 0xB0, 0xC6),
        NoteColor::Mint => (0xA3, 0xD9, 0xBE),
        NoteColor::Sky => (0xA2, 0xCF, 0xF7),
        NoteColor::Lavender => (0xC6, 0xB0, 0xF5),
        NoteColor::Graphite => (0x3A, 0x3D, 0x44),
    }
}

pub fn compute_tag_handle_rect(
    work: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    thick_px: i32,
) -> RectPx {
    let thick = thick_px.max(1);
    let len = slot_len.max(1);
    match edge {
        DockEdge::Left => RectPx {
            x: work.x,
            y: slot_start,
            width: thick,
            height: len,
        },
        DockEdge::Right => RectPx {
            x: work.right() - thick,
            y: slot_start,
            width: thick,
            height: len,
        },
        DockEdge::Top => RectPx {
            x: slot_start,
            y: work.y,
            width: len,
            height: thick,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_dock_handle_visual(
    work: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    scale: f64,
    peek_logical: f64,
    colors_rgb: Vec<(u8, u8, u8)>,
    border_rgb: (u8, u8, u8),
) -> platform::DockHandleVisual {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_peek = peek_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thick_px = (clamped_peek * safe_scale).round().max(2.0) as i32;
    let corner_radius_px = (clamped_peek.min(6.0).max(2.0) * safe_scale).round() as i32;
    let rect = compute_tag_handle_rect(work, edge, slot_start, slot_len, thick_px);
    platform::DockHandleVisual {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
        edge,
        corner_radius_px,
        colors_rgb,
        border_rgb,
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn resolve_window_edge_colors(
    app: &AppHandle,
    window_label: &str,
) -> (Vec<(u8, u8, u8)>, (u8, u8, u8)) {
    let fallback = (
        vec![note_edge_rgb(NoteColor::Yellow)],
        note_border_rgb(NoteColor::Yellow),
    );
    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return fallback;
    };
    let Some(state) = app.try_state::<AppState>() else {
        return fallback;
    };
    let Ok(store) = state.store.lock() else {
        return fallback;
    };

    match host {
        WindowHost::Single(note_id) => store
            .get_note(&note_id)
            .map(|note| {
                (
                    vec![note_edge_rgb(note.meta.color)],
                    note_border_rgb(note.meta.color),
                )
            })
            .unwrap_or(fallback),
        WindowHost::Group(group_id) => {
            let Ok(group) = store.get_tab_group(&group_id) else {
                return fallback;
            };
            let Ok(notes) = store.list_notes() else {
                return fallback;
            };
            let color_map: HashMap<String, NoteColor> = notes
                .into_iter()
                .map(|n| (n.meta.id, n.meta.color))
                .collect();
            let colors: Vec<(u8, u8, u8)> = group
                .note_ids
                .iter()
                .filter_map(|id| color_map.get(id).copied().map(note_edge_rgb))
                .collect();
            let primary_color = color_map
                .get(&group.active_note_id)
                .copied()
                .or_else(|| {
                    group
                        .note_ids
                        .first()
                        .and_then(|id| color_map.get(id).copied())
                })
                .unwrap_or(NoteColor::Yellow);
            if colors.is_empty() {
                fallback
            } else {
                (colors, note_border_rgb(primary_color))
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TagClipGeometry {
    pub hidden_x: i32,
    pub hidden_y: i32,
    pub clip_rect: (i32, i32, i32, i32, i32),
    pub handle_offset: f64,
    pub handle_length: f64,
    pub handle_thickness: f64,
}

pub fn compute_tag_clip_geometry(
    exp_rect: RectPx,
    work_rect: RectPx,
    edge: DockEdge,
    slot_start: i32,
    slot_len: i32,
    scale: f64,
    peek_logical: f64,
) -> TagClipGeometry {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_peek = peek_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thick_px = (clamped_peek * safe_scale).round().max(2.0) as i32;
    let radius_px = (clamped_peek.min(6.0).max(2.0) * safe_scale).round() as i32;
    let (exp_x, exp_y) = compute_expanded_position(exp_rect, work_rect, edge);

    let (hidden_x, hidden_y, local_along, clip_rect) = match edge {
        DockEdge::Right => {
            let hidden_y =
                compute_minimal_hidden_along_pos(exp_y, exp_rect.height, slot_start, slot_len);
            let local_y = slot_start - hidden_y;
            let clip = (
                exp_rect.width - thick_px,
                local_y,
                exp_rect.width + radius_px,
                local_y + slot_len,
                radius_px,
            );
            (exp_x, hidden_y, local_y, clip)
        }
        DockEdge::Left => {
            let hidden_y =
                compute_minimal_hidden_along_pos(exp_y, exp_rect.height, slot_start, slot_len);
            let local_y = slot_start - hidden_y;
            let clip = (-radius_px, local_y, thick_px, local_y + slot_len, radius_px);
            (exp_x, hidden_y, local_y, clip)
        }
        DockEdge::Top => {
            let hidden_x =
                compute_minimal_hidden_along_pos(exp_x, exp_rect.width, slot_start, slot_len);
            let local_x = slot_start - hidden_x;
            let clip = (local_x, -radius_px, local_x + slot_len, thick_px, radius_px);
            (hidden_x, exp_y, local_x, clip)
        }
    };

    TagClipGeometry {
        hidden_x,
        hidden_y,
        clip_rect,
        handle_offset: local_along as f64 / safe_scale,
        handle_length: slot_len as f64 / safe_scale,
        handle_thickness: clamped_peek,
    }
}

pub fn preferred_handle_slot_for_rect(
    exp_rect: RectPx,
    edge: DockEdge,
    scale: f64,
    handle_length_logical: f64,
) -> (i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let clamped_len = handle_length_logical.clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL);
    let desired_len = (clamped_len * safe_scale).round().max(1.0) as i32;
    match edge {
        DockEdge::Left | DockEdge::Right => {
            let slot_len = desired_len.min(exp_rect.height.max(1));
            let pref = exp_rect.y + (exp_rect.height - slot_len) / 2;
            (pref, slot_len)
        }
        DockEdge::Top => {
            let slot_len = desired_len.min(exp_rect.width.max(1));
            let pref = exp_rect.x + (exp_rect.width - slot_len) / 2;
            (pref, slot_len)
        }
    }
}

pub fn is_cursor_in_tag_trigger_zone(
    cx: f64,
    cy: f64,
    slot_start: i32,
    slot_len: i32,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
    peek_strip_logical: f64,
) -> bool {
    let clamped_peek = peek_strip_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
    let thickness = clamped_peek.max(MIN_HOVER_HIT_THICKNESS_LOGICAL) * scale;
    let along_pad = TAG_ALONG_PAD_LOGICAL * scale;
    let outer_pad = 2.0 * scale;
    let start = slot_start as f64 - along_pad;
    let end = (slot_start + slot_len) as f64 + along_pad;

    match edge {
        DockEdge::Left => {
            cx >= work.x as f64 - outer_pad
                && cx <= work.x as f64 + thickness
                && cy >= start
                && cy <= end
        }
        DockEdge::Right => {
            cx >= work.right() as f64 - thickness
                && cx <= work.right() as f64 + outer_pad
                && cy >= start
                && cy <= end
        }
        DockEdge::Top => {
            cy >= work.y as f64 - outer_pad
                && cy <= work.y as f64 + thickness
                && cx >= start
                && cx <= end
        }
    }
}

fn edge_group_key(edge: DockEdge) -> u8 {
    match edge {
        DockEdge::Left => 0,
        DockEdge::Right => 1,
        DockEdge::Top => 2,
    }
}

pub fn is_cursor_in_keep_open_zone(cx: f64, cy: f64, win: RectPx, scale: f64) -> bool {
    let margin = HOVER_LEAVE_MARGIN_LOGICAL * scale;
    cx >= win.x as f64 - margin
        && cx <= win.right() as f64 + margin
        && cy >= win.y as f64 - margin
        && cy <= win.bottom() as f64 + margin
}

/// Ensures a restored window sits at least partially inside one of the available monitor work areas.
pub fn clamp_window_to_monitors(win: RectPx, monitors: &[RectPx]) -> (i32, i32) {
    if monitors.is_empty() {
        return (win.x, win.y);
    }
    let cx = win.x + win.width / 2;
    let cy = win.y + 20;
    for m in monitors {
        if cx >= m.x && cx <= m.right() && cy >= m.y && cy <= m.bottom() {
            return (win.x, win.y);
        }
    }
    let primary = monitors[0];
    let max_x = (primary.right() - win.width).max(primary.x);
    let max_y = (primary.bottom() - win.height).max(primary.y);
    (
        win.x.clamp(primary.x, max_x),
        win.y.clamp(primary.y, max_y),
    )
}

#[derive(Debug, Clone)]
pub struct MergeCandidateRect {
    pub window_label: String,
    pub rect: RectPx,
    pub scale: f64,
}

/// Computes the physical header band rectangle (`top 44 * scale` px) for a sticky window.
pub fn header_band_rect(rect: RectPx, scale: f64) -> RectPx {
    let safe_scale = if scale.is_finite() && scale > 0.1 {
        scale
    } else {
        1.0
    };
    let header_h = (HEADER_BAND_LOGICAL_HEIGHT * safe_scale)
        .round()
        .max(1.0) as i32;
    let clamped_h = if rect.height > 0 {
        header_h.min(rect.height)
    } else {
        header_h
    };
    RectPx {
        x: rect.x,
        y: rect.y,
        width: rect.width.max(0),
        height: clamped_h,
    }
}

fn rect_px_overlap_area(a: RectPx, b: RectPx) -> i64 {
    let overlap_w = (a.right().min(b.right()) - a.x.max(b.x)).max(0) as i64;
    let overlap_h = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0) as i64;
    overlap_w * overlap_h
}

/// Finds the best non-self candidate window whose header band (`top 44 * scale` px) intersects
/// the dragged window's header band, selecting the candidate with the largest overlap area.
pub fn find_merge_target_window(
    dragged_label: &str,
    dragged_rect: RectPx,
    dragged_scale: f64,
    candidates: &[MergeCandidateRect],
) -> Option<String> {
    let dragged_band = header_band_rect(dragged_rect, dragged_scale);
    let mut best: Option<(i64, &str)> = None;

    for candidate in candidates {
        if candidate.window_label == dragged_label {
            continue;
        }
        let target_band = header_band_rect(candidate.rect, candidate.scale);
        let area = rect_px_overlap_area(dragged_band, target_band);
        if area > 0
            && best.map_or(true, |(best_area, best_label)| {
                area > best_area
                    || (area == best_area && candidate.window_label.as_str() < best_label)
            })
        {
            best = Some((area, candidate.window_label.as_str()));
        }
    }

    best.map(|(_, label)| label.to_string())
}

#[derive(Debug, Clone)]
struct NoteWindowRuntime {
    active_note_id: String,
    tab_count: usize,
    dock_edge: Option<DockEdge>,
    visual_state: DockVisualState,
    pinned: bool,
    collapsed: bool,
    auto_hide_paused: bool,
    effective_topmost: bool,
    revealed: bool,
    last_scale_factor: f64,
    last_known_rect: Option<RectPx>,
    latest_moved_pos: Option<PhysicalPosition<i32>>,
    last_move_event_at: Option<Instant>,
    last_resize_event_at: Option<Instant>,
    active_merge_target: Option<String>,
    expanded_rect: Option<RectPx>,
    hidden_work_area: Option<(RectPx, f64)>,
    handle_slot: Option<(i32, i32)>,
    handle_metrics: Option<(f64, f64, f64)>,
    applied_handle_visual: Option<platform::DockHandleVisual>,
    animating: bool,
    anim_gen: u64,
    ignore_moved_until: Option<Instant>,
    last_user_move_at: Option<Instant>,
    user_drag_detected: bool,
    mouse_left_at: Option<Instant>,
    hover_entered_at: Option<Instant>,
    last_typing_at: Option<Instant>,
    hold_open: bool,
    selection_hold: bool,
}

/// Per-window backoff state for hidden-position self-healing. Kept on the coordinator
/// thread so repeated OS clamping cannot turn into a continuous reposition/restyle storm.
#[derive(Debug, Clone, Copy)]
struct HiddenHealState {
    attempts: u32,
    next_attempt_at: Instant,
    last_style_at: Option<Instant>,
}

impl HiddenHealState {
    fn delay_for_attempt(attempts: u32) -> Duration {
        let exponent = attempts.saturating_sub(1).min(4);
        let delay_ms = SELF_HEAL_BASE_BACKOFF_MS
            .saturating_mul(1u64 << exponent)
            .min(SELF_HEAL_MAX_BACKOFF_MS);
        Duration::from_millis(delay_ms)
    }
}

struct DockInner {
    windows: HashMap<String, NoteWindowRuntime>,
    hide_mode: DockHideMode,
    strip_width_logical: f64,
    peek_strip_logical: f64,
    handle_length_logical: f64,
}

impl Default for DockInner {
    fn default() -> Self {
        Self {
            windows: HashMap::new(),
            hide_mode: DockHideMode::Strip,
            strip_width_logical: STRIP_WIDTH_LOGICAL,
            peek_strip_logical: PEEK_STRIP_LOGICAL,
            handle_length_logical: HANDLE_LENGTH_LOGICAL,
        }
    }
}

#[derive(Clone, Default)]
pub struct DockManager {
    inner: Arc<Mutex<DockInner>>,
}

impl DockManager {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_dock_settings(
        hide_mode: DockHideMode,
        strip_width_logical: f64,
        peek_strip_logical: f64,
        handle_length_logical: f64,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(DockInner {
                windows: HashMap::new(),
                hide_mode,
                strip_width_logical: strip_width_logical
                    .clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL),
                peek_strip_logical: peek_strip_logical
                    .clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL),
                handle_length_logical: handle_length_logical
                    .clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL),
            })),
        }
    }

    #[allow(dead_code)]
    pub fn with_peek_width(peek_strip_logical: f64) -> Self {
        Self::with_dock_settings(
            DockHideMode::default(),
            STRIP_WIDTH_LOGICAL,
            peek_strip_logical,
            HANDLE_LENGTH_LOGICAL,
        )
    }

    pub fn hide_mode(&self) -> DockHideMode {
        self.inner
            .lock()
            .map(|g| g.hide_mode)
            .unwrap_or_default()
    }

    #[allow(dead_code)]
    pub fn strip_width_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.strip_width_logical)
            .unwrap_or(STRIP_WIDTH_LOGICAL)
    }

    #[allow(dead_code)]
    pub fn peek_strip_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.peek_strip_logical)
            .unwrap_or(PEEK_STRIP_LOGICAL)
    }

    #[allow(dead_code)]
    pub fn handle_length_logical(&self) -> f64 {
        self.inner
            .lock()
            .map(|g| g.handle_length_logical)
            .unwrap_or(HANDLE_LENGTH_LOGICAL)
    }

    /// Switches between classic edge-strip (`Strip`) and floating bookmark-tag (`Tag`) hiding
    /// in real time, migrating every currently hidden and expanded docked window immediately.
    pub fn set_hide_mode(&self, app: &AppHandle, mode: DockHideMode) {
        let (strip_width, hidden_windows, expanded_windows) = match self.inner.lock() {
            Ok(mut guard) => {
                if guard.hide_mode == mode {
                    return;
                }
                guard.hide_mode = mode;
                let mut hidden = Vec::new();
                let mut expanded = Vec::new();
                for (label, rt) in &guard.windows {
                    if !rt.revealed {
                        continue;
                    }
                    let Some(edge) = rt.dock_edge else {
                        continue;
                    };
                    match rt.visual_state {
                        DockVisualState::Hidden => {
                            hidden.push((
                                label.clone(),
                                edge,
                                rt.expanded_rect,
                                rt.hidden_work_area,
                                rt.active_note_id.clone(),
                                rt.auto_hide_paused,
                            ));
                        }
                        DockVisualState::Expanded => {
                            expanded.push((
                                label.clone(),
                                edge,
                                rt.active_note_id.clone(),
                                rt.auto_hide_paused,
                            ));
                        }
                        DockVisualState::Normal => {}
                    }
                }
                (guard.strip_width_logical, hidden, expanded)
            }
            Err(_) => return,
        };

        crate::telemetry::record_event(
            app,
            crate::telemetry::TelemetryEvent::DockHideModeChanged(
                crate::telemetry::DockHideModeChangedProps {
                    hide_mode: crate::telemetry::TelemetryDockHideMode::from(mode),
                },
            ),
        );

        let now = Instant::now();
        match mode {
            DockHideMode::Strip => {
                platform::clear_all_dock_handles(app);
                for (label, edge, saved_exp, saved_hidden_work, active_note_id, auto_hide_paused) in
                    hidden_windows
                {
                    let Some(win) = app.get_webview_window(&label) else {
                        continue;
                    };
                    let geometry = match (saved_exp, saved_hidden_work) {
                        (Some(exp), Some((work, sc))) => Some((exp, work, sc)),
                        _ => read_window_and_work_area(&win).map(|(win_rect, work, sc)| {
                            let exp = saved_exp
                                .map(|e| RectPx {
                                    x: e.x,
                                    y: e.y,
                                    width: if win_rect.width > 0 {
                                        win_rect.width
                                    } else {
                                        e.width
                                    },
                                    height: if win_rect.height > 0 {
                                        win_rect.height
                                    } else {
                                        e.height
                                    },
                                })
                                .unwrap_or(win_rect);
                            (exp, work, sc)
                        }),
                    };
                    let Some((exp_rect, work_rect, scale)) = geometry else {
                        continue;
                    };

                    let (hx, hy) = compute_strip_hidden_position(
                        exp_rect,
                        work_rect,
                        edge,
                        scale,
                        strip_width,
                    );
                    if let Ok(mut guard) = self.inner.lock() {
                        if guard.hide_mode != DockHideMode::Strip {
                            continue;
                        }
                        if let Some(rt) = guard.windows.get_mut(&label) {
                            if rt.visual_state != DockVisualState::Hidden
                                || rt.dock_edge != Some(edge)
                            {
                                continue;
                            }
                            rt.applied_handle_visual = None;
                            rt.handle_metrics = None;
                            rt.handle_slot = None;
                            rt.hidden_work_area = None;
                            rt.hover_entered_at = None;
                    rt.selection_hold = false;
                            rt.ignore_moved_until =
                                Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        }
                    }

                    let _ = win.set_position(PhysicalPosition::new(hx, hy));
                    platform::set_window_no_activate(&win, true);
                    platform::show_window_no_activate(&win);
                    platform::apply_sticky_window_style(&win);
                    if !platform::is_fullscreen_app_active() {
                        let _ = platform::ensure_window_topmost_no_activate(&win);
                    }
                    if let Some(updated_rect) = read_window_rect(&win) {
                        if let Ok(mut guard) = self.inner.lock() {
                            if let Some(rt) = guard.windows.get_mut(&label) {
                                if rt.visual_state == DockVisualState::Hidden {
                                    rt.last_known_rect = Some(updated_rect);
                                }
                            }
                        }
                    }

                    let _ = app.emit_to(
                        &label,
                        DOCK_STATE_EVENT,
                        DockStatePayload {
                            window_label: label.clone(),
                            note_id: active_note_id,
                            dock_edge: Some(edge),
                            visual_state: DockVisualState::Hidden,
                            auto_hide_paused,
                            dock_hide_mode: DockHideMode::Strip,
                            handle_offset: None,
                            handle_length: None,
                            handle_thickness: None,
                        },
                    );
                }
            }
            DockHideMode::Tag => {
                for (label, edge, saved_exp, _, _, _) in &hidden_windows {
                    let Some(win) = app.get_webview_window(label) else {
                        continue;
                    };
                    let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                        continue;
                    };
                    let (ex, ey) = compute_expanded_position(
                        saved_exp.unwrap_or(win_rect),
                        work_rect,
                        *edge,
                    );
                    let exp_rect = RectPx {
                        x: ex,
                        y: ey,
                        width: if win_rect.width > 0 {
                            win_rect.width
                        } else {
                            saved_exp.map_or(win_rect.width, |e| e.width)
                        },
                        height: if win_rect.height > 0 {
                            win_rect.height
                        } else {
                            saved_exp.map_or(win_rect.height, |e| e.height)
                        },
                    };
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(rt) = guard.windows.get_mut(label) {
                            if rt.visual_state == DockVisualState::Hidden {
                                if rt.expanded_rect.is_none() {
                                    rt.expanded_rect = Some(exp_rect);
                                }
                                rt.hidden_work_area = Some((work_rect, scale));
                                rt.applied_handle_visual = None;
                                rt.handle_metrics = None;
                                rt.hover_entered_at = None;
                    rt.selection_hold = false;
                            }
                        }
                    }
                }

                self.recompute_stagger_slots(app, None);

                #[cfg(target_os = "windows")]
                for (label, edge, _, _, _, _) in &hidden_windows {
                    let still_hidden_tag = self
                        .inner
                        .lock()
                        .ok()
                        .and_then(|g| {
                            if g.hide_mode != DockHideMode::Tag {
                                return Some(false);
                            }
                            g.windows.get(label).map(|rt| {
                                rt.visual_state == DockVisualState::Hidden
                                    && rt.dock_edge == Some(*edge)
                            })
                        })
                        .unwrap_or(false);
                    if still_hidden_tag {
                        if let Some(win) = app.get_webview_window(label) {
                            platform::set_window_no_activate(&win, false);
                            platform::hide_window(&win);
                        }
                    }
                }
            }
        }

        for (label, edge, active_note_id, auto_hide_paused) in expanded_windows {
            let _ = app.emit_to(
                &label,
                DOCK_STATE_EVENT,
                DockStatePayload {
                    window_label: label.clone(),
                    note_id: active_note_id,
                    dock_edge: Some(edge),
                    visual_state: DockVisualState::Expanded,
                    auto_hide_paused,
                    dock_hide_mode: mode,
                    handle_offset: None,
                    handle_length: None,
                    handle_thickness: None,
                },
            );
        }
    }

    /// Updates the logical exposed strip width for `Strip` mode and immediately repositions
    /// all currently hidden docked windows when `Strip` mode is active.
    pub fn set_strip_width_logical(&self, app: &AppHandle, strip_width_logical: f64) {
        let clamped = strip_width_logical.clamp(MIN_STRIP_WIDTH_LOGICAL, MAX_STRIP_WIDTH_LOGICAL);
        let (is_strip, hidden_targets) = match self.inner.lock() {
            Ok(mut guard) => {
                guard.strip_width_logical = clamped;
                let is_strip = guard.hide_mode == DockHideMode::Strip;
                let targets = if is_strip {
                    guard
                        .windows
                        .iter()
                        .filter_map(|(label, rt)| {
                            if rt.revealed
                                && !rt.animating
                                && rt.visual_state == DockVisualState::Hidden
                            {
                                rt.dock_edge.map(|edge| {
                                    (
                                        label.clone(),
                                        edge,
                                        rt.expanded_rect,
                                        rt.active_note_id.clone(),
                                        rt.auto_hide_paused,
                                    )
                                })
                            } else {
                                None
                            }
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                (is_strip, targets)
            }
            Err(_) => return,
        };

        if !is_strip {
            return;
        }

        let now = Instant::now();
        for (label, edge, saved_exp, active_note_id, auto_hide_paused) in hidden_targets {
            let Some(win) = app.get_webview_window(&label) else {
                continue;
            };
            let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                continue;
            };
            let exp_rect = saved_exp
                .map(|exp| RectPx {
                    x: exp.x,
                    y: exp.y,
                    width: if win_rect.width > 0 {
                        win_rect.width
                    } else {
                        exp.width
                    },
                    height: if win_rect.height > 0 {
                        win_rect.height
                    } else {
                        exp.height
                    },
                })
                .unwrap_or(win_rect);
            let (hx, hy) =
                compute_strip_hidden_position(exp_rect, work_rect, edge, scale, clamped);
            if let Ok(mut guard) = self.inner.lock() {
                if guard.hide_mode != DockHideMode::Strip {
                    continue;
                }
                if let Some(rt) = guard.windows.get_mut(&label) {
                    if rt.visual_state != DockVisualState::Hidden
                        || rt.dock_edge != Some(edge)
                    {
                        continue;
                    }
                    rt.ignore_moved_until =
                        Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                }
            }
            let _ = win.set_position(PhysicalPosition::new(hx, hy));
            if let Some(updated_rect) = read_window_rect(&win) {
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(&label) {
                        if rt.visual_state == DockVisualState::Hidden {
                            rt.last_known_rect = Some(updated_rect);
                        }
                    }
                }
            }
            let _ = app.emit_to(
                &label,
                DOCK_STATE_EVENT,
                DockStatePayload {
                    window_label: label.clone(),
                    note_id: active_note_id,
                    dock_edge: Some(edge),
                    visual_state: DockVisualState::Hidden,
                    auto_hide_paused,
                    dock_hide_mode: DockHideMode::Strip,
                    handle_offset: None,
                    handle_length: None,
                    handle_thickness: None,
                },
            );
        }
    }

    /// Updates the logical tag thickness for docked-hidden windows in `Tag` mode and immediately
    /// refreshes every currently hidden window's handle visual and payload.
    pub fn set_peek_strip_logical(&self, app: &AppHandle, peek_strip_logical: f64) {
        let clamped = peek_strip_logical.clamp(MIN_PEEK_STRIP_LOGICAL, MAX_PEEK_STRIP_LOGICAL);
        let is_tag = if let Ok(mut guard) = self.inner.lock() {
            guard.peek_strip_logical = clamped;
            guard.hide_mode == DockHideMode::Tag
        } else {
            false
        };
        if is_tag {
            self.recompute_stagger_slots(app, None);
        }
    }

    /// Updates the logical tag length for docked-hidden windows in `Tag` mode and immediately
    /// re-staggers and refreshes every currently hidden window.
    pub fn set_handle_length(&self, app: &AppHandle, length_logical: f64) {
        let clamped = length_logical.clamp(MIN_HANDLE_LENGTH_LOGICAL, MAX_HANDLE_LENGTH_LOGICAL);
        let is_tag = if let Ok(mut guard) = self.inner.lock() {
            guard.handle_length_logical = clamped;
            guard.hide_mode == DockHideMode::Tag
        } else {
            false
        };
        if is_tag {
            self.recompute_stagger_slots(app, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_window(
        &self,
        window_label: &str,
        active_note_id: &str,
        tab_count: usize,
        dock_edge: Option<DockEdge>,
        pinned: bool,
        collapsed: bool,
        initial_rect: Option<RectPx>,
    ) {
        let visual_state = if dock_edge.is_some() {
            DockVisualState::Expanded
        } else {
            DockVisualState::Normal
        };
        if let Ok(mut guard) = self.inner.lock() {
            guard.windows.insert(
                window_label.to_string(),
                NoteWindowRuntime {
                    active_note_id: active_note_id.to_string(),
                    tab_count: tab_count.max(1),
                    dock_edge,
                    visual_state,
                    pinned,
                    collapsed,
                    auto_hide_paused: false,
                    effective_topmost: pinned || dock_edge.is_some(),
                    revealed: false,
                    last_scale_factor: 1.0,
                    last_known_rect: initial_rect,
                    latest_moved_pos: None,
                    last_move_event_at: None,
                    last_resize_event_at: None,
                    active_merge_target: None,
                    expanded_rect: if dock_edge.is_some() {
                        initial_rect
                    } else {
                        None
                    },
                    hidden_work_area: None,
                    handle_slot: None,
                    handle_metrics: None,
                    applied_handle_visual: None,
                    animating: false,
                    anim_gen: 0,
                    ignore_moved_until: Some(
                        Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS),
                    ),
                    last_user_move_at: None,
                    user_drag_detected: false,
                    mouse_left_at: None,
                    hover_entered_at: None,
                    last_typing_at: None,
                    hold_open: false,
                    selection_hold: false,
                },
            );
        }
    }

    pub fn sync_window_tab_metadata(
        &self,
        window_label: &str,
        active_note_id: &str,
        tab_count: usize,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.active_note_id = active_note_id.to_string();
                rt.tab_count = tab_count.max(1);
            }
        }
    }

    pub fn set_scale_factor(&self, window_label: &str, scale: f64) {
        let safe_scale = if scale.is_finite() && scale > 0.1 {
            scale
        } else {
            1.0
        };
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.last_scale_factor = safe_scale;
            }
        }
    }

    pub fn is_revealed(&self, window_label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).map(|rt| rt.revealed))
            .unwrap_or(false)
    }

    pub fn is_docked_hidden(&self, window_label: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| {
                g.windows.get(window_label).map(|rt| {
                    rt.revealed
                        && rt.dock_edge.is_some()
                        && rt.visual_state == DockVisualState::Hidden
                })
            })
            .unwrap_or(false)
    }

    /// Refreshes the native edge-tag visual if `window_label` is currently docked and hidden
    /// in `Tag` mode (e.g. after note color or multi-tab list changes).
    pub fn refresh_window_handle(&self, app: &AppHandle, window_label: &str) {
        let edge = self.inner.lock().ok().and_then(|g| {
            if g.hide_mode != DockHideMode::Tag {
                return None;
            }
            g.windows.get(window_label).and_then(|rt| {
                if rt.revealed && rt.visual_state == DockVisualState::Hidden {
                    rt.dock_edge
                } else {
                    None
                }
            })
        });
        if let Some(edge) = edge {
            self.recompute_stagger_slots(app, Some(edge));
        }
    }

    /// Marks the window as revealed (idempotent). Returns `true` on the first transition
    /// from hidden-during-boot to visible, seeding `last_known_rect` and resetting grace timers.
    pub fn mark_revealed(&self, window_label: &str, rect: Option<RectPx>, scale: f64) -> bool {
        let safe_scale = if scale.is_finite() && scale > 0.1 {
            scale
        } else {
            1.0
        };
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                let first_time = !rt.revealed;
                rt.revealed = true;
                rt.last_scale_factor = safe_scale;
                if let Some(r) = rect {
                    if !rt.animating {
                        rt.last_known_rect = Some(r);
                        if rt.dock_edge.is_some() && rt.visual_state != DockVisualState::Hidden {
                            rt.expanded_rect = Some(r);
                        }
                    }
                }
                if first_time {
                    rt.ignore_moved_until =
                        Some(Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS));
                    rt.last_user_move_at = None;
                    rt.user_drag_detected = false;
                    rt.latest_moved_pos = None;
                    rt.mouse_left_at = None;
                    rt.hover_entered_at = None;
                    rt.selection_hold = false;
                }
                return first_time;
            }
        }
        false
    }

    pub fn set_last_known_rect(&self, window_label: &str, rect: RectPx) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.last_known_rect = Some(rect);
                if rt.dock_edge.is_some() && rt.visual_state != DockVisualState::Hidden {
                    rt.expanded_rect = Some(rect);
                }
            }
        }
    }

    pub fn unregister_window(&self, window_label: &str) -> Option<DockEdge> {
        let mut guard = self.inner.lock().ok()?;
        for rt in guard.windows.values_mut() {
            if rt.active_merge_target.as_deref() == Some(window_label) {
                rt.active_merge_target = None;
            }
        }
        guard
            .windows
            .remove(window_label)
            .and_then(|rt| rt.dock_edge)
    }

    /// Unregisters a sticky window, removes any active native dock handle and merge preview,
    /// and asynchronously re-staggers remaining docked handles along its former edge.
    pub fn unregister_window_and_rebalance(&self, app: &AppHandle, window_label: &str) {
        platform::remove_dock_handle(app, window_label);
        let stale_preview_target = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.active_merge_target.clone()));
        if let Some(target_label) = stale_preview_target {
            let _ = app.emit_to(
                &target_label,
                MERGE_PREVIEW_EVENT,
                MergePreviewPayload {
                    active: false,
                    incoming_count: 0,
                },
            );
        }
        if let Some(old_edge) = self.unregister_window(window_label) {
            let manager = self.clone();
            let app_handle = app.clone();
            thread::spawn(move || {
                manager.recompute_stagger_slots(&app_handle, Some(old_edge));
            });
        }
    }

    /// Expands a hidden docked window when the user directly clicks its visible edge strip/tag,
    /// while ignoring passive OS focus transfers (such as minimizing another foreground window).
    pub fn on_window_focused(&self, app: &AppHandle, window_label: &str) {
        let candidate = self.inner.lock().ok().and_then(|g| {
            let rt = g.windows.get(window_label)?;
            if !rt.revealed || rt.visual_state != DockVisualState::Hidden {
                return None;
            }
            let edge = rt.dock_edge?;
            Some((
                edge,
                g.hide_mode,
                g.strip_width_logical,
                g.peek_strip_logical,
                g.handle_length_logical,
                rt.expanded_rect,
                rt.hidden_work_area,
                rt.handle_slot,
                rt.visual_state,
            ))
        });

        let Some((
            edge,
            hide_mode,
            strip_width,
            peek_strip,
            handle_length,
            saved_exp,
            saved_hidden_work,
            handle_slot,
            visual_state,
        )) = candidate
        else {
            return;
        };

        let manager = self.clone();
        let app_handle = app.clone();
        let label_owned = window_label.to_string();
        thread::spawn(move || {
            let cursor_in_trigger = match app_handle.cursor_position().ok() {
                Some(cursor_pos) => {
                    let geom = app_handle
                        .get_webview_window(&label_owned)
                        .and_then(|win| read_window_and_work_area(&win))
                        .or_else(|| {
                            let (exp, (work, sc)) = (saved_exp?, saved_hidden_work?);
                            Some((exp, work, sc))
                        });
                    match geom {
                        Some((win_rect, work_rect, scale)) => match hide_mode {
                            DockHideMode::Strip => is_cursor_in_strip_trigger_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                work_rect,
                                edge,
                                scale,
                                strip_width,
                            ),
                            DockHideMode::Tag => {
                                let exp_rect = saved_exp.unwrap_or(win_rect);
                                let (slot_start, slot_len) = handle_slot.unwrap_or_else(|| {
                                    preferred_handle_slot_for_rect(
                                        exp_rect,
                                        edge,
                                        scale,
                                        handle_length,
                                    )
                                });
                                is_cursor_in_tag_trigger_zone(
                                    cursor_pos.x,
                                    cursor_pos.y,
                                    slot_start,
                                    slot_len,
                                    work_rect,
                                    edge,
                                    scale,
                                    peek_strip,
                                )
                            }
                        },
                        None => false,
                    }
                }
                None => false,
            };

            if should_expand_on_focus(visual_state, Some(edge), cursor_in_trigger) {
                manager.expand_docked_window(
                    &app_handle,
                    &label_owned,
                    edge,
                    crate::telemetry::DockExpandTrigger::Hover,
                );
            }
        });
    }

    pub fn clear_all(&self, app: &AppHandle) {
        platform::clear_all_dock_handles(app);
        let labels: Vec<String> = if let Ok(mut guard) = self.inner.lock() {
            guard.windows.drain().map(|(label, _)| label).collect()
        } else {
            Vec::new()
        };
        for label in labels {
            if let Some(win) = app.get_webview_window(&label) {
                platform::set_window_no_activate(&win, false);
            }
        }
    }

    /// Updates `always_on_top` only when the effective topmost flag actually changed,
    /// avoiding redundant `SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)` calls on Windows.
    fn sync_effective_topmost(&self, window_label: &str, win: &WebviewWindow, desired: bool) {
        let should_apply = self
            .inner
            .lock()
            .ok()
            .and_then(|mut guard| {
                let rt = guard.windows.get_mut(window_label)?;
                if rt.effective_topmost == desired {
                    Some(false)
                } else {
                    rt.effective_topmost = desired;
                    Some(true)
                }
            })
            .unwrap_or(false);

        if should_apply {
            let _ = win.set_always_on_top(desired);
            platform::apply_tool_window_style(win);
        }
    }

    pub fn update_flags(
        &self,
        app: &AppHandle,
        window_label: &str,
        pinned: Option<bool>,
        collapsed: Option<bool>,
    ) {
        let desired_topmost = if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if let Some(p) = pinned {
                    rt.pinned = p;
                }
                if let Some(c) = collapsed {
                    rt.collapsed = c;
                    rt.ignore_moved_until = Some(Instant::now() + Duration::from_millis(300));
                }
                Some(rt.pinned || rt.dock_edge.is_some())
            } else {
                None
            }
        } else {
            None
        };

        if let Some(topmost) = desired_topmost {
            if let Some(win) = app.get_webview_window(window_label) {
                self.sync_effective_topmost(window_label, &win, topmost);
            }
        }
    }

    pub fn on_window_unfocused(&self, window_label: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                rt.selection_hold = false;
            }
        }
    }

    pub fn notify_activity(
        &self,
        window_label: &str,
        typing: bool,
        hold_open: Option<bool>,
        selection_hold: Option<bool>,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if typing {
                    rt.last_typing_at = Some(Instant::now());
                }
                if let Some(hold) = hold_open {
                    rt.hold_open = hold;
                }
                if let Some(selection) = selection_hold {
                    rt.selection_hold = selection;
                }
                if typing || hold_open == Some(true) || selection_hold == Some(true) {
                    rt.mouse_left_at = None;
                }
            }
        }
    }

    pub fn on_window_moved(&self, window_label: &str, pos: PhysicalPosition<i32>) {
        // On Windows, verify the primary mouse button is held so passive OS moves (account switch,
        // lock screen, display topology/DPI shifts) never masquerade as an intentional user drag.
        let mouse_down = if cfg!(target_os = "windows") {
            platform::is_primary_mouse_down()
        } else {
            true
        };
        self.on_window_moved_with_mouse_state(window_label, pos, mouse_down);
    }

    pub(crate) fn on_window_moved_with_mouse_state(
        &self,
        window_label: &str,
        pos: PhysicalPosition<i32>,
        mouse_down: bool,
    ) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if !rt.revealed || rt.animating {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden {
                    return;
                }
                if let Some(until) = rt.ignore_moved_until {
                    if now < until {
                        // Record real user drags during post-animation/reveal ignore windows
                        // and defer settlement evaluation until the ignore window expires.
                        if mouse_down {
                            rt.latest_moved_pos = Some(pos);
                            rt.last_move_event_at = Some(until);
                            rt.last_user_move_at = Some(until);
                            rt.user_drag_detected = true;
                        }
                        return;
                    }
                }
                rt.latest_moved_pos = Some(pos);
                rt.last_move_event_at = Some(now);
                rt.last_user_move_at = Some(now);
                if mouse_down {
                    rt.user_drag_detected = true;
                }
            }
        }
    }

    pub fn on_window_resized(&self, window_label: &str) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(window_label) {
                if !rt.revealed || rt.animating {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden {
                    return;
                }
                if let Some(until) = rt.ignore_moved_until {
                    if now < until {
                        if platform::is_primary_mouse_down() {
                            rt.last_resize_event_at = Some(until);
                            rt.last_user_move_at = Some(until);
                        }
                        return;
                    }
                }
                rt.last_resize_event_at = Some(now);
                rt.last_user_move_at = Some(now);
            }
        }
    }

    #[allow(dead_code)]
    pub fn on_window_moved_or_resized(&self, window_label: &str) {
        self.on_window_resized(window_label);
    }

    pub fn get_dock_state(&self, window_label: &str) -> DockStatePayload {
        if let Ok(guard) = self.inner.lock() {
            let hide_mode = guard.hide_mode;
            if let Some(rt) = guard.windows.get(window_label) {
                let (handle_offset, handle_length, handle_thickness) =
                    if hide_mode == DockHideMode::Tag && rt.visual_state == DockVisualState::Hidden
                    {
                        match rt.handle_metrics {
                            Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
                            None => (None, None, None),
                        }
                    } else {
                        (None, None, None)
                    };
                return DockStatePayload {
                    window_label: window_label.to_string(),
                    note_id: rt.active_note_id.clone(),
                    dock_edge: rt.dock_edge,
                    visual_state: rt.visual_state,
                    auto_hide_paused: rt.auto_hide_paused,
                    dock_hide_mode: hide_mode,
                    handle_offset,
                    handle_length,
                    handle_thickness,
                };
            }
            return DockStatePayload {
                window_label: window_label.to_string(),
                note_id: window_label.to_string(),
                dock_edge: None,
                visual_state: DockVisualState::Normal,
                auto_hide_paused: false,
                dock_hide_mode: hide_mode,
                handle_offset: None,
                handle_length: None,
                handle_thickness: None,
            };
        }
        DockStatePayload {
            window_label: window_label.to_string(),
            note_id: window_label.to_string(),
            dock_edge: None,
            visual_state: DockVisualState::Normal,
            auto_hide_paused: false,
            dock_hide_mode: DockHideMode::default(),
            handle_offset: None,
            handle_length: None,
            handle_thickness: None,
        }
    }

    /// Toggles the in-memory "pause auto-hide" flag for a docked window without moving any
    /// expanded window. Returns `None` when the window is not docked or unknown.
    pub fn toggle_auto_hide_paused_state(&self, window_label: &str) -> Option<DockStatePayload> {
        let mut guard = self.inner.lock().ok()?;
        let hide_mode = guard.hide_mode;
        let rt = guard.windows.get_mut(window_label)?;
        if rt.dock_edge.is_none() {
            return None;
        }
        rt.auto_hide_paused = !rt.auto_hide_paused;
        let (handle_offset, handle_length, handle_thickness) =
            if hide_mode == DockHideMode::Tag && rt.visual_state == DockVisualState::Hidden {
                match rt.handle_metrics {
                    Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
                    None => (None, None, None),
                }
            } else {
                (None, None, None)
            };
        Some(DockStatePayload {
            window_label: window_label.to_string(),
            note_id: rt.active_note_id.clone(),
            dock_edge: rt.dock_edge,
            visual_state: rt.visual_state,
            auto_hide_paused: rt.auto_hide_paused,
            dock_hide_mode: hide_mode,
            handle_offset,
            handle_length,
            handle_thickness,
        })
    }

    /// Toggles the temporary "pause auto-hide" lock for a docked window. Expanded windows are
    /// never moved; a paused window currently in `Hidden` state first expands cleanly.
    pub fn toggle_auto_hide_paused(&self, app: &AppHandle, window_label: &str) -> DockStatePayload {
        let Some(payload) = self.toggle_auto_hide_paused_state(window_label) else {
            return self.get_dock_state(window_label);
        };
        if should_expand_after_pause_toggle(&payload) {
            if let Some(edge) = payload.dock_edge {
                self.expand_docked_window(
                    app,
                    window_label,
                    edge,
                    crate::telemetry::DockExpandTrigger::PauseToggle,
                );
                return self.get_dock_state(window_label);
            }
        }
        let _ = app.emit_to(window_label, DOCK_STATE_EVENT, &payload);
        payload
    }

    /// Manually sets or clears the dock edge for a sticky window.
    pub fn set_dock_edge(
        &self,
        app: &AppHandle,
        window_label: &str,
        target_edge: Option<DockEdge>,
    ) -> Result<(), String> {
        let Some(win) = app.get_webview_window(window_label) else {
            return Ok(());
        };
        let (hide_mode, prev_edge, prev_visual_state, pinned, saved_expanded, saved_hidden_work) = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                let hide_mode = g.hide_mode;
                let rt_tuple = g
                    .windows
                    .get(window_label)
                    .map(|rt| {
                        (
                            rt.dock_edge,
                            rt.visual_state,
                            rt.pinned,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        )
                    })
                    .unwrap_or((None, DockVisualState::Normal, false, None, None));
                (
                    hide_mode,
                    rt_tuple.0,
                    rt_tuple.1,
                    rt_tuple.2,
                    rt_tuple.3,
                    rt_tuple.4,
                )
            })
            .unwrap_or((
                DockHideMode::default(),
                None,
                DockVisualState::Normal,
                false,
                None,
                None,
            ));

        let (win_rect, work_rect, scale) = match read_window_and_work_area(&win) {
            Some(tuple) => tuple,
            None => {
                let (Some(exp), Some((work, sc))) = (saved_expanded, saved_hidden_work) else {
                    return Ok(());
                };
                (exp, work, sc)
            }
        };
        self.set_scale_factor(window_label, scale);

        // Always remove any native dock handle and restore normal activation before changing dock edge or undocking.
        platform::remove_dock_handle(app, window_label);
        platform::set_window_no_activate(&win, false);
        let base_rect = saved_expanded
            .map(|exp| RectPx {
                x: exp.x,
                y: exp.y,
                width: if win_rect.width > 0 {
                    win_rect.width
                } else {
                    exp.width
                },
                height: if win_rect.height > 0 {
                    win_rect.height
                } else {
                    exp.height
                },
            })
            .unwrap_or(win_rect);

        #[cfg(target_os = "windows")]
        if prev_visual_state == DockVisualState::Hidden && !win.is_visible().unwrap_or(false) {
            let _ = win.set_position(PhysicalPosition::new(base_rect.x, base_rect.y));
            let show_win = win.clone();
            let _ = app.run_on_main_thread(move || {
                let _ = show_win.show();
                platform::apply_sticky_window_style(&show_win);
            });
        }
        #[cfg(not(target_os = "windows"))]
        let _ = prev_visual_state;

        match target_edge {
            Some(edge) => {
                let (exp_x, exp_y) = compute_expanded_position(base_rect, work_rect, edge);
                let exp_rect = RectPx {
                    x: exp_x,
                    y: exp_y,
                    width: base_rect.width,
                    height: base_rect.height,
                };
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(window_label) {
                        rt.expanded_rect = Some(exp_rect);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    }
                }
                self.sync_effective_topmost(window_label, &win, true);

                persist_geometry_and_dock(
                    app,
                    window_label,
                    exp_x,
                    exp_y,
                    base_rect,
                    scale,
                    Some(edge),
                );
                self.animate_to(
                    app,
                    window_label,
                    exp_x,
                    exp_y,
                    Some(edge),
                    DockVisualState::Expanded,
                );
                self.recompute_stagger_slots(app, Some(edge));
                if let Some(old_edge) = prev_edge {
                    if old_edge != edge {
                        self.recompute_stagger_slots(app, Some(old_edge));
                    }
                }
            }
            None => {
                let (target_x, target_y) = if let Some(edge) = prev_edge {
                    compute_undocked_position(base_rect, work_rect, edge, scale)
                } else {
                    (base_rect.x, base_rect.y)
                };

                self.sync_effective_topmost(window_label, &win, pinned);
                if let Ok(mut guard) = self.inner.lock() {
                    if let Some(rt) = guard.windows.get_mut(window_label) {
                        rt.auto_hide_paused = false;
                        rt.expanded_rect = None;
                        rt.hidden_work_area = None;
                        rt.handle_slot = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    }
                }

                persist_geometry_and_dock(
                    app,
                    window_label,
                    target_x,
                    target_y,
                    base_rect,
                    scale,
                    None,
                );
                self.animate_to(
                    app,
                    window_label,
                    target_x,
                    target_y,
                    None,
                    DockVisualState::Normal,
                );
                if let Some(old_edge) = prev_edge {
                    self.recompute_stagger_slots(app, Some(old_edge));
                }
            }
        }

        if target_edge != prev_edge {
            match (target_edge, prev_edge) {
                (Some(edge), _) => {
                    crate::telemetry::record_event(
                        app,
                        crate::telemetry::TelemetryEvent::DockToggled(
                            crate::telemetry::DockToggledProps {
                                action: crate::telemetry::DockToggleAction::Docked,
                                edge: crate::telemetry::DockToggleEdge::from(edge),
                                hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            },
                        ),
                    );
                }
                (None, Some(old_edge)) => {
                    crate::telemetry::record_event(
                        app,
                        crate::telemetry::TelemetryEvent::DockToggled(
                            crate::telemetry::DockToggledProps {
                                action: crate::telemetry::DockToggleAction::Undocked,
                                edge: crate::telemetry::DockToggleEdge::from(old_edge),
                                hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            },
                        ),
                    );
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Toggles docking: if already docked, undocks; otherwise snaps to the nearest outer Left/Right/Top edge.
    pub fn toggle_dock(&self, app: &AppHandle, window_label: &str) -> Result<Option<DockEdge>, String> {
        let current_edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.dock_edge));

        if current_edge.is_some() {
            self.set_dock_edge(app, window_label, None)?;
            return Ok(None);
        }

        let all_full_monitors = read_all_monitor_full_rects(app);
        let edge = if let Some(win) = app.get_webview_window(window_label) {
            if let Some((win_rect, work_rect, _)) = read_window_and_work_area(&win) {
                let current_full = read_monitor_full_rect(&win).unwrap_or(work_rect);
                nearest_dock_edge(win_rect, work_rect, current_full, &all_full_monitors)
            } else {
                DockEdge::Right
            }
        } else {
            DockEdge::Right
        };

        self.set_dock_edge(app, window_label, Some(edge))?;
        Ok(Some(edge))
    }

    /// Immediately hides a docked window (e.g. triggered by Esc key).
    pub fn hide_docked_now(&self, app: &AppHandle, window_label: &str) {
        let edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(window_label).and_then(|rt| rt.dock_edge));
        let Some(edge) = edge else {
            return;
        };
        self.hide_docked_window(app, window_label, edge);
    }

    /// Expands a single docked window if it is currently in the hidden state.
    pub fn expand_window_if_hidden(
        &self,
        app: &AppHandle,
        window_label: &str,
        trigger: crate::telemetry::DockExpandTrigger,
    ) {
        let edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| {
                g.windows.get(window_label).and_then(|rt| {
                    if rt.visual_state == DockVisualState::Hidden {
                        rt.dock_edge
                    } else {
                        None
                    }
                })
            });
        let Some(edge) = edge else {
            return;
        };
        self.expand_docked_window(app, window_label, edge, trigger);
    }

    /// Expands all currently hidden docked windows (e.g. when user clicks "Show All Notes" in tray).
    pub fn expand_all_docked(&self, app: &AppHandle) {
        let targets: Vec<(String, DockEdge)> = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                g.windows
                    .iter()
                    .filter_map(|(label, rt)| {
                        if rt.visual_state == DockVisualState::Hidden {
                            rt.dock_edge.map(|e| (label.clone(), e))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        for (window_label, edge) in targets {
            self.expand_docked_window(
                app,
                &window_label,
                edge,
                crate::telemetry::DockExpandTrigger::ShowAll,
            );
        }
    }

    /// Transitions a docked window into the hidden state (`Strip` edge peek or `Tag` bookmark
    /// handle) without altering its true `expanded_rect` or `.daynote/meta.json` coordinates.
    fn hide_docked_window(&self, app: &AppHandle, window_label: &str, edge: DockEdge) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
            return;
        };
        self.set_scale_factor(window_label, scale);

        let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
        let current_exp = RectPx {
            x: ex,
            y: ey,
            width: win_rect.width,
            height: win_rect.height,
        };

        let (hide_mode, strip_width, peek_strip, exp_for_slide) = match self.inner.lock() {
            Ok(mut guard) => {
                let hide_mode = guard.hide_mode;
                let strip_width = guard.strip_width_logical;
                let peek_strip = guard.peek_strip_logical;
                let Some(rt) = guard.windows.get_mut(window_label) else {
                    return;
                };
                if rt.dock_edge != Some(edge) {
                    return;
                }
                if rt.visual_state == DockVisualState::Hidden && !rt.animating {
                    (hide_mode, strip_width, peek_strip, None)
                } else {
                    if rt.visual_state != DockVisualState::Hidden || rt.expanded_rect.is_none() {
                        rt.expanded_rect = Some(current_exp);
                    }
                    rt.hover_entered_at = None;
                    rt.selection_hold = false;
                    if hide_mode == DockHideMode::Tag {
                        rt.hidden_work_area = Some((work_rect, scale));
                    } else {
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                    }
                    (
                        hide_mode,
                        strip_width,
                        peek_strip,
                        rt.expanded_rect.or(Some(current_exp)),
                    )
                }
            }
            Err(_) => return,
        };

        let Some(exp_rect) = exp_for_slide else {
            return;
        };

        match hide_mode {
            DockHideMode::Strip => {
                let (hx, hy) = compute_strip_hidden_position(
                    exp_rect,
                    work_rect,
                    edge,
                    scale,
                    strip_width,
                );
                platform::set_window_no_activate(&win, true);
                if !win.is_visible().unwrap_or(true) {
                    platform::show_window_no_activate(&win);
                    platform::apply_sticky_window_style(&win);
                }
                self.animate_to(
                    app,
                    window_label,
                    hx,
                    hy,
                    Some(edge),
                    DockVisualState::Hidden,
                );
            }
            DockHideMode::Tag => {
                let (hx, hy) = compute_hidden_position_with_peek(
                    exp_rect,
                    work_rect,
                    edge,
                    scale,
                    peek_strip,
                );
                self.animate_to(
                    app,
                    window_label,
                    hx,
                    hy,
                    Some(edge),
                    DockVisualState::Hidden,
                );
                #[cfg(not(target_os = "windows"))]
                self.recompute_stagger_slots(app, Some(edge));
            }
        }
    }

    /// Transitions a hidden docked window back to `Expanded`, removing any native edge handle
    /// and restoring its exact `expanded_rect`.
    fn expand_docked_window(
        &self,
        app: &AppHandle,
        window_label: &str,
        edge: DockEdge,
        trigger: crate::telemetry::DockExpandTrigger,
    ) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        let (hide_mode, was_hidden, saved_exp, saved_hidden_work) = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                let triple = g
                    .windows
                    .get(window_label)
                    .map(|rt| {
                        (
                            rt.visual_state == DockVisualState::Hidden,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        )
                    })
                    .unwrap_or((false, None, None));
                (g.hide_mode, triple.0, triple.1, triple.2)
            })
            .unwrap_or((DockHideMode::default(), false, None, None));

        let (win_rect, work_rect, scale) = match read_window_and_work_area(&win) {
            Some(tuple) => tuple,
            None => {
                let (Some(exp), Some((work, sc))) = (saved_exp, saved_hidden_work) else {
                    return;
                };
                (exp, work, sc)
            }
        };
        self.set_scale_factor(window_label, scale);

        let base_rect = saved_exp
            .map(|exp| RectPx {
                x: exp.x,
                y: exp.y,
                width: if win_rect.width > 0 {
                    win_rect.width
                } else {
                    exp.width
                },
                height: if win_rect.height > 0 {
                    win_rect.height
                } else {
                    exp.height
                },
            })
            .unwrap_or(win_rect);
        let (ex, ey) = compute_expanded_position(base_rect, work_rect, edge);
        let target_exp = RectPx {
            x: ex,
            y: ey,
            width: base_rect.width,
            height: base_rect.height,
        };

        if hide_mode == DockHideMode::Strip {
            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }
            platform::set_window_no_activate(&win, false);
            if !win.is_visible().unwrap_or(true) {
                let show_win = win.clone();
                let _ = app.run_on_main_thread(move || {
                    let _ = show_win.show();
                    platform::apply_sticky_window_style(&show_win);
                });
            }
            self.animate_to(
                app,
                window_label,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
            return;
        }

        #[cfg(target_os = "windows")]
        {
            let (was_animating, prev_state) = self
                .inner
                .lock()
                .ok()
                .and_then(|g| {
                    g.windows
                        .get(window_label)
                        .map(|rt| (rt.animating, rt.visual_state))
                })
                .unwrap_or((false, DockVisualState::Hidden));

            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                    rt.selection_hold = false;
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }

            platform::set_window_no_activate(&win, false);
            let is_visible = win.is_visible().unwrap_or(false);
            let start_override =
                if !is_visible || (prev_state == DockVisualState::Hidden && !was_animating) {
                    let peek_strip = self.peek_strip_logical();
                    let (off_x, off_y) = compute_hidden_position_with_peek(
                        target_exp, work_rect, edge, scale, peek_strip,
                    );
                    let _ = win.set_position(PhysicalPosition::new(off_x, off_y));
                    platform::remove_dock_handle(app, window_label);
                    let show_win = win.clone();
                    let _ = app.run_on_main_thread(move || {
                        let _ = show_win.show();
                        platform::apply_sticky_window_style(&show_win);
                    });
                    Some((off_x, off_y))
                } else {
                    platform::remove_dock_handle(app, window_label);
                    None
                };

            self.animate_to_with_start(
                app,
                window_label,
                start_override,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            self.recompute_stagger_slots(app, Some(edge));
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            platform::remove_dock_handle(app, window_label);
            let valid = if let Ok(mut guard) = self.inner.lock() {
                if let Some(rt) = guard.windows.get_mut(window_label) {
                    if rt.dock_edge != Some(edge) {
                        false
                    } else {
                        rt.expanded_rect = Some(target_exp);
                        rt.hidden_work_area = None;
                        rt.handle_metrics = None;
                        rt.applied_handle_visual = None;
                        rt.hover_entered_at = None;
                        rt.selection_hold = false;
                        true
                    }
                } else {
                    false
                }
            } else {
                false
            };
            if !valid {
                return;
            }
            self.animate_to(app, window_label, ex, ey, Some(edge), DockVisualState::Expanded);
            self.recompute_stagger_slots(app, Some(edge));
            if was_hidden {
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockExpanded(
                        crate::telemetry::DockExpandedProps {
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(hide_mode),
                            trigger,
                        },
                    ),
                );
            }
        }
    }

    /// Recomputes always-on auto-staggered bookmark handle slots per `(monitor_work_area, edge)`
    /// across all docked windows in `Tag` mode, and live-updates any currently hidden windows
    /// whose slot, native handle visual, position, or frontend handle metrics changed.
    fn recompute_stagger_slots(&self, app: &AppHandle, filter_edge: Option<DockEdge>) {
        let (peek_logical, handle_length_logical, candidates) = match self.inner.lock() {
            Ok(guard) => {
                if guard.hide_mode != DockHideMode::Tag {
                    return;
                }
                let list: Vec<(
                    String,
                    DockEdge,
                    DockVisualState,
                    Option<RectPx>,
                    Option<(RectPx, f64)>,
                )> = guard
                    .windows
                    .iter()
                    .filter_map(|(label, rt)| {
                        let edge = rt.dock_edge?;
                        if !rt.revealed {
                            return None;
                        }
                        if let Some(only_edge) = filter_edge {
                            if edge != only_edge {
                                return None;
                            }
                        }
                        Some((
                            label.clone(),
                            edge,
                            rt.visual_state,
                            rt.expanded_rect,
                            rt.hidden_work_area,
                        ))
                    })
                    .collect();
                (guard.peek_strip_logical, guard.handle_length_logical, list)
            }
            Err(_) => return,
        };

        if candidates.is_empty() {
            return;
        }

        struct DockedEntry {
            window_label: String,
            #[cfg_attr(target_os = "windows", allow(dead_code))]
            win: WebviewWindow,
            #[cfg_attr(target_os = "windows", allow(dead_code))]
            win_rect: RectPx,
            exp_rect: RectPx,
            scale: f64,
            pref_start: i32,
            slot_len: i32,
            visual_state: DockVisualState,
        }

        let mut groups: HashMap<(RectPx, u8), (RectPx, DockEdge, f64, Vec<DockedEntry>)> =
            HashMap::new();

        for (window_label, edge, visual_state, saved_exp, saved_hidden_work) in candidates {
            let Some(win) = app.get_webview_window(&window_label) else {
                continue;
            };

            let (win_rect, work_rect, scale) = {
                #[cfg(target_os = "windows")]
                {
                    if visual_state == DockVisualState::Hidden {
                        if let (Some(exp), Some((work, sc))) = (saved_exp, saved_hidden_work) {
                            (exp, work, sc)
                        } else if let Some(tuple) = read_window_and_work_area(&win) {
                            tuple
                        } else {
                            continue;
                        }
                    } else if let Some(tuple) = read_window_and_work_area(&win) {
                        tuple
                    } else {
                        continue;
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = saved_hidden_work;
                    let Some(tuple) = read_window_and_work_area(&win) else {
                        continue;
                    };
                    tuple
                }
            };

            let base_rect = if visual_state == DockVisualState::Hidden {
                saved_exp
                    .map(|exp| RectPx {
                        x: exp.x,
                        y: exp.y,
                        width: if win_rect.width > 0 {
                            win_rect.width
                        } else {
                            exp.width
                        },
                        height: if win_rect.height > 0 {
                            win_rect.height
                        } else {
                            exp.height
                        },
                    })
                    .unwrap_or(win_rect)
            } else {
                win_rect
            };
            let (ex, ey) = compute_expanded_position(base_rect, work_rect, edge);
            let exp_rect = RectPx {
                x: ex,
                y: ey,
                width: base_rect.width,
                height: base_rect.height,
            };
            let (pref_start, slot_len) =
                preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length_logical);

            let key = (work_rect, edge_group_key(edge));
            groups
                .entry(key)
                .or_insert_with(|| (work_rect, edge, scale, Vec::new()))
                .3
                .push(DockedEntry {
                    window_label,
                    win,
                    win_rect,
                    exp_rect,
                    scale,
                    pref_start,
                    slot_len,
                    visual_state,
                });
        }

        let now = Instant::now();
        for (_key, (work_rect, edge, group_scale, entries)) in groups {
            let items: Vec<(String, i32, i32)> = entries
                .iter()
                .map(|e| (e.window_label.clone(), e.pref_start, e.slot_len))
                .collect();
            let work_bounds = match edge {
                DockEdge::Left | DockEdge::Right => (work_rect.y, work_rect.bottom()),
                DockEdge::Top => (work_rect.x, work_rect.right()),
            };
            let gap = (HANDLE_STAGGER_GAP_LOGICAL * group_scale).round() as i32;
            let slots = compute_staggered_handle_slots(&items, work_bounds, gap);

            for entry in entries {
                let Some(&slot_start) = slots.get(&entry.window_label) else {
                    continue;
                };
                let geom = compute_tag_clip_geometry(
                    entry.exp_rect,
                    work_rect,
                    edge,
                    slot_start,
                    entry.slot_len,
                    entry.scale,
                    peek_logical,
                );
                let next_metrics = (
                    geom.handle_offset,
                    geom.handle_length,
                    geom.handle_thickness,
                );

                // Resolve colors outside the DockManager mutex to preserve lock order.
                #[cfg(target_os = "windows")]
                let candidate_visual = if entry.visual_state == DockVisualState::Hidden {
                    let (colors, border_rgb) = resolve_window_edge_colors(app, &entry.window_label);
                    Some(build_dock_handle_visual(
                        work_rect,
                        edge,
                        slot_start,
                        entry.slot_len,
                        entry.scale,
                        peek_logical,
                        colors,
                        border_rgb,
                    ))
                } else {
                    None
                };
                #[cfg(not(target_os = "windows"))]
                let _ = entry.visual_state;

                let apply_info: Option<(bool, String, Option<platform::DockHandleVisual>)> =
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(rt) = guard.windows.get_mut(&entry.window_label) {
                            if rt.dock_edge != Some(edge) {
                                None
                            } else {
                                let prev_slot = rt.handle_slot;
                                let prev_metrics = rt.handle_metrics;
                                rt.handle_slot = Some((slot_start, entry.slot_len));
                                rt.last_scale_factor = entry.scale;
                                if rt.visual_state != DockVisualState::Hidden
                                    || rt.expanded_rect.is_none()
                                {
                                    rt.expanded_rect = Some(entry.exp_rect);
                                }

                                if rt.revealed
                                    && !rt.animating
                                    && rt.visual_state == DockVisualState::Hidden
                                {
                                    rt.hidden_work_area = Some((work_rect, entry.scale));
                                    #[cfg(target_os = "windows")]
                                    {
                                        let next_visual = candidate_visual;
                                        let changed = prev_slot != Some((slot_start, entry.slot_len))
                                            || prev_metrics != Some(next_metrics)
                                            || rt.applied_handle_visual != next_visual;
                                        rt.handle_metrics = Some(next_metrics);
                                        if changed {
                                            rt.applied_handle_visual = next_visual.clone();
                                            rt.ignore_moved_until = Some(
                                                now + Duration::from_millis(POST_ANIM_IGNORE_MS),
                                            );
                                            Some((
                                                rt.auto_hide_paused,
                                                rt.active_note_id.clone(),
                                                next_visual,
                                            ))
                                        } else {
                                            None
                                        }
                                    }

                                    #[cfg(not(target_os = "windows"))]
                                    {
                                        let expected_pos = compute_hidden_position_with_peek(
                                            entry.exp_rect,
                                            work_rect,
                                            edge,
                                            entry.scale,
                                            peek_logical,
                                        );
                                        let changed = prev_slot != Some((slot_start, entry.slot_len))
                                            || prev_metrics != Some(next_metrics)
                                            || entry.win_rect.x != expected_pos.0
                                            || entry.win_rect.y != expected_pos.1;
                                        rt.handle_metrics = Some(next_metrics);
                                        if changed {
                                            rt.ignore_moved_until = Some(
                                                now + Duration::from_millis(POST_ANIM_IGNORE_MS),
                                            );
                                            Some((
                                                rt.auto_hide_paused,
                                                rt.active_note_id.clone(),
                                                None,
                                            ))
                                        } else {
                                            None
                                        }
                                    }
                                } else {
                                    None
                                }
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                let Some((auto_hide_paused, active_note_id, next_visual)) = apply_info else {
                    continue;
                };

                #[cfg(target_os = "windows")]
                if let Some(visual) = next_visual {
                    platform::show_or_update_dock_handle(app, &entry.window_label, visual);
                }
                #[cfg(not(target_os = "windows"))]
                let _ = next_visual;

                let _ = app.emit_to(
                    &entry.window_label,
                    DOCK_STATE_EVENT,
                    DockStatePayload {
                        window_label: entry.window_label.clone(),
                        note_id: active_note_id,
                        dock_edge: Some(edge),
                        visual_state: DockVisualState::Hidden,
                        auto_hide_paused,
                        dock_hide_mode: DockHideMode::Tag,
                        handle_offset: Some(geom.handle_offset),
                        handle_length: Some(geom.handle_length),
                        handle_thickness: Some(geom.handle_thickness),
                    },
                );

                #[cfg(not(target_os = "windows"))]
                {
                    let (hx, hy) = compute_hidden_position_with_peek(
                        entry.exp_rect,
                        work_rect,
                        edge,
                        entry.scale,
                        peek_logical,
                    );
                    if entry.win_rect.x != hx || entry.win_rect.y != hy {
                        let _ = entry.win.set_position(PhysicalPosition::new(hx, hy));
                    }

                    // Read geometry outside the mutex to prevent lock-order deadlocks.
                    if let Some(updated_rect) = read_window_rect(&entry.win) {
                        if let Ok(mut guard) = self.inner.lock() {
                            if let Some(rt) = guard.windows.get_mut(&entry.window_label) {
                                if rt.visual_state == DockVisualState::Hidden {
                                    rt.last_known_rect = Some(updated_rect);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Smoothly animates the window to `(target_x, target_y)`, preempting any earlier in-flight
    /// animation via `anim_gen`. Never toggles Win32 `GWL_STYLE` (`set_resizable`) or broadcasts
    /// globally to sibling windows.
    fn animate_to(
        &self,
        app: &AppHandle,
        window_label: &str,
        target_x: i32,
        target_y: i32,
        dock_edge: Option<DockEdge>,
        target_state: DockVisualState,
    ) {
        self.animate_to_with_start(
            app,
            window_label,
            None,
            target_x,
            target_y,
            dock_edge,
            target_state,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn animate_to_with_start(
        &self,
        app: &AppHandle,
        window_label: &str,
        start_pos_override: Option<(i32, i32)>,
        target_x: i32,
        target_y: i32,
        dock_edge: Option<DockEdge>,
        target_state: DockVisualState,
    ) {
        let Some(win) = app.get_webview_window(window_label) else {
            return;
        };
        if target_state != DockVisualState::Hidden {
            platform::remove_dock_handle(app, window_label);
        }
        let (start_x, start_y) = match start_pos_override {
            Some(pos) => pos,
            None => match win.outer_position() {
                Ok(pos) => (pos.x, pos.y),
                Err(_) => return,
            },
        };

        let (my_gen, auto_hide_paused, hide_mode, metrics, active_note_id) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let hide_mode = guard.hide_mode;
            let Some(rt) = guard.windows.get_mut(window_label) else {
                return;
            };
            rt.anim_gen = rt.anim_gen.wrapping_add(1);
            rt.animating = true;
            rt.visual_state = target_state;
            rt.dock_edge = dock_edge;
            if dock_edge.is_none() {
                rt.auto_hide_paused = false;
                rt.expanded_rect = None;
                rt.hidden_work_area = None;
                rt.handle_slot = None;
            }
            if target_state != DockVisualState::Hidden {
                rt.handle_metrics = None;
                rt.applied_handle_visual = None;
                rt.hidden_work_area = None;
            }
            rt.last_user_move_at = None;
            rt.user_drag_detected = false;
            rt.latest_moved_pos = None;
            rt.mouse_left_at = None;
            rt.hover_entered_at = None;
            let metrics =
                if hide_mode == DockHideMode::Tag && target_state == DockVisualState::Hidden {
                    rt.handle_metrics
                } else {
                    None
                };
            (
                rt.anim_gen,
                rt.auto_hide_paused,
                hide_mode,
                metrics,
                rt.active_note_id.clone(),
            )
        };

        let (handle_offset, handle_length, handle_thickness) = match metrics {
            Some((off, len, thick)) => (Some(off), Some(len), Some(thick)),
            None => (None, None, None),
        };
        let _ = app.emit_to(
            window_label,
            DOCK_STATE_EVENT,
            DockStatePayload {
                window_label: window_label.to_string(),
                note_id: active_note_id,
                dock_edge,
                visual_state: target_state,
                auto_hide_paused,
                dock_hide_mode: hide_mode,
                handle_offset,
                handle_length,
                handle_thickness,
            },
        );

        let manager = self.clone();
        let app_handle = app.clone();
        let label_owned = window_label.to_string();
        let sx = start_x as f64;
        let sy = start_y as f64;
        let dx = target_x as f64 - sx;
        let dy = target_y as f64 - sy;

        thread::spawn(move || {
            if dx.abs() < 1.0 && dy.abs() < 1.0 {
                let _ = win.set_position(PhysicalPosition::new(target_x, target_y));
            } else {
                for step in 1..=ANIM_STEPS {
                    let still_current = manager
                        .inner
                        .lock()
                        .ok()
                        .and_then(|g| g.windows.get(&label_owned).map(|rt| rt.anim_gen == my_gen))
                        .unwrap_or(false);
                    if !still_current {
                        return;
                    }
                    let t = ease_out_cubic(step as f64 / ANIM_STEPS as f64);
                    let nx = (sx + dx * t).round() as i32;
                    let ny = (sy + dy * t).round() as i32;
                    if win.set_position(PhysicalPosition::new(nx, ny)).is_err() {
                        break;
                    }
                    if step < ANIM_STEPS {
                        thread::sleep(Duration::from_millis(ANIM_STEP_MS));
                    }
                }
            }

            let final_rect = read_window_rect(&win);
            let should_finalize_windows_tag_hide = if let Ok(mut guard) = manager.inner.lock() {
                let is_tag_mode = guard.hide_mode == DockHideMode::Tag;
                if let Some(rt) = guard.windows.get_mut(&label_owned) {
                    if rt.anim_gen == my_gen {
                        rt.animating = false;
                        rt.last_user_move_at = None;
                        rt.user_drag_detected = false;
                        rt.latest_moved_pos = None;
                        if let Some(r) = final_rect {
                            rt.last_known_rect = Some(r);
                            if rt.visual_state == DockVisualState::Expanded {
                                rt.expanded_rect = Some(r);
                            }
                        }
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                        if target_state == DockVisualState::Hidden && is_tag_mode {
                            rt.applied_handle_visual = None;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };

            #[cfg(target_os = "windows")]
            if should_finalize_windows_tag_hide {
                manager.recompute_stagger_slots(&app_handle, dock_edge);
                let still_hidden_tag = manager
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| {
                        if g.hide_mode != DockHideMode::Tag {
                            return Some(false);
                        }
                        g.windows.get(&label_owned).map(|rt| {
                            rt.anim_gen == my_gen && rt.visual_state == DockVisualState::Hidden
                        })
                    })
                    .unwrap_or(false);
                if still_hidden_tag {
                    platform::hide_window(&win);
                }
            }
            #[cfg(not(target_os = "windows"))]
            let _ = (should_finalize_windows_tag_hide, &app_handle);

            if target_state == DockVisualState::Hidden {
                let still_hidden_strip = manager
                    .inner
                    .lock()
                    .ok()
                    .and_then(|g| {
                        if g.hide_mode != DockHideMode::Strip {
                            return Some(false);
                        }
                        g.windows.get(&label_owned).map(|rt| {
                            rt.anim_gen == my_gen && rt.visual_state == DockVisualState::Hidden
                        })
                    })
                    .unwrap_or(false);
                if still_hidden_strip {
                    platform::set_window_no_activate(&win, true);
                    if !platform::is_fullscreen_app_active() {
                        let _ = platform::ensure_window_topmost_no_activate(&win);
                    }
                }
            }
        });
    }

    /// Starts the single background coordinator thread handling debounced geometry saves,
    /// drag-to-merge titlebar overlap previews, edge auto-dock/auto-detach, and cursor-proximity
    /// hover expand/auto-hide.
    pub fn start_coordinator(&self, app: AppHandle) {
        let manager = self.clone();
        let mut hidden_heal_states: HashMap<String, HiddenHealState> = HashMap::new();
        let mut last_topmost_heal_at: HashMap<String, Instant> = HashMap::new();
        let mut strip_cached_geom: HashMap<String, (RectPx, RectPx, f64)> = HashMap::new();
        thread::spawn(move || loop {
            let (has_active_work, hide_mode, strip_width, peek_strip, handle_length, snapshot) =
                match manager.inner.lock() {
                    Ok(guard) => {
                        let active = guard.windows.values().any(|rt| {
                            rt.revealed
                                && (rt.dock_edge.is_some()
                                    || rt.last_user_move_at.is_some()
                                    || rt.active_merge_target.is_some()
                                    || rt.latest_moved_pos.is_some())
                        });
                        let snap: Vec<(String, NoteWindowRuntime)> = guard
                            .windows
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        (
                            active,
                            guard.hide_mode,
                            guard.strip_width_logical,
                            guard.peek_strip_logical,
                            guard.handle_length_logical,
                            snap,
                        )
                    }
                    Err(_) => break,
                };

            if !has_active_work {
                hidden_heal_states.clear();
                last_topmost_heal_at.clear();
                strip_cached_geom.clear();
                thread::sleep(Duration::from_millis(IDLE_POLL_MS));
                continue;
            }

            let mouse_down = platform::is_primary_mouse_down();
            let now = Instant::now();
            let mut is_dragging_note_window = false;

            // 0. Mid-drag titlebar overlap detection & merge-on-drop (strictly using cached
            //    `latest_moved_pos` / `last_known_rect` so we never deadlock on Win32 main thread).
            if mouse_down {
                let active_drag = snapshot
                    .iter()
                    .filter(|(_, rt)| {
                        if !rt.revealed
                            || rt.animating
                            || rt.visual_state == DockVisualState::Hidden
                        {
                            return false;
                        }
                        let (Some(moved), Some(base)) = (rt.latest_moved_pos, rt.last_known_rect)
                        else {
                            return false;
                        };
                        let actually_moved =
                            (moved.x - base.x).abs() > 2 || (moved.y - base.y).abs() > 2;
                        let recently_resized = rt.last_resize_event_at.is_some_and(|t| {
                            now.saturating_duration_since(t) <= Duration::from_millis(RESIZE_SUPPRESS_MERGE_MS)
                        });
                        actually_moved && !recently_resized
                    })
                    .max_by_key(|(_, rt)| rt.last_move_event_at);

                if let Some((dragged_label, dragged_rt)) = active_drag {
                    is_dragging_note_window = true;
                    let moved = dragged_rt.latest_moved_pos.unwrap();
                    let base = dragged_rt.last_known_rect.unwrap();
                    let dragged_rect = RectPx {
                        x: moved.x,
                        y: moved.y,
                        width: base.width,
                        height: base.height,
                    };
                    let candidates: Vec<MergeCandidateRect> = snapshot
                        .iter()
                        .filter_map(|(other_label, other_rt)| {
                            if other_label == dragged_label
                                || !other_rt.revealed
                                || other_rt.animating
                                || other_rt.visual_state == DockVisualState::Hidden
                            {
                                return None;
                            }
                            if app.get_webview_window(other_label).is_none() {
                                return None;
                            }
                            let rect = other_rt.last_known_rect?;
                            Some(MergeCandidateRect {
                                window_label: other_label.clone(),
                                rect,
                                scale: other_rt.last_scale_factor,
                            })
                        })
                        .collect();

                    let next_target = find_merge_target_window(
                        dragged_label,
                        dragged_rect,
                        dragged_rt.last_scale_factor,
                        &candidates,
                    );

                    if next_target != dragged_rt.active_merge_target {
                        let prev_target = if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(dragged_label) {
                                let prev = entry.active_merge_target.take();
                                entry.active_merge_target = next_target.clone();
                                prev
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        if let Some(prev) = prev_target {
                            let _ = app.emit_to(
                                &prev,
                                MERGE_PREVIEW_EVENT,
                                MergePreviewPayload {
                                    active: false,
                                    incoming_count: 0,
                                },
                            );
                        }
                        if let Some(next) = next_target {
                            let _ = app.emit_to(
                                &next,
                                MERGE_PREVIEW_EVENT,
                                MergePreviewPayload {
                                    active: true,
                                    incoming_count: dragged_rt.tab_count.max(1),
                                },
                            );
                        }
                    }
                }
            } else {
                // Mouse released: if any dragged window had an active merge target, merge
                // immediately BEFORE debounced auto-dock (`detect_snap_edge`) can trigger!
                let mut merged_any = false;
                for (dragged_label, rt) in &snapshot {
                    if rt.active_merge_target.is_none() {
                        continue;
                    }
                    let claimed_target = if let Ok(mut guard) = manager.inner.lock() {
                        if let Some(entry) = guard.windows.get_mut(dragged_label) {
                            let target = entry.active_merge_target.take();
                            entry.latest_moved_pos = None;
                            entry.last_user_move_at = None;
                            entry.user_drag_detected = false;
                            target
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some(target_label) = claimed_target {
                        let _ = app.emit_to(
                            &target_label,
                            MERGE_PREVIEW_EVENT,
                            MergePreviewPayload {
                                active: false,
                                incoming_count: 0,
                            },
                        );
                        let _ = crate::windows::merge_windows_into_target(
                            &app,
                            &target_label,
                            dragged_label,
                        );
                        merged_any = true;
                    }
                }
                if merged_any {
                    thread::sleep(Duration::from_millis(ACTIVE_POLL_MS));
                    continue;
                }
            }

            let cursor = app.cursor_position().ok();
            let all_docked_hidden = !snapshot.is_empty()
                && snapshot.iter().all(|(_, rt)| {
                    rt.dock_edge.is_some()
                        && rt.visual_state == DockVisualState::Hidden
                        && !rt.animating
                        && rt.last_user_move_at.is_none()
                });

            for (window_label, rt) in snapshot {
                if rt.animating || !rt.revealed {
                    continue;
                }
                let Some(win) = app.get_webview_window(&window_label) else {
                    hidden_heal_states.remove(&window_label);
                    last_topmost_heal_at.remove(&window_label);
                    strip_cached_geom.remove(&window_label);
                    continue;
                };
                if !mouse_down
                    && rt.visual_state != DockVisualState::Hidden
                    && win.is_minimized().unwrap_or(false)
                {
                    continue;
                }
                if rt.visual_state != DockVisualState::Hidden {
                    hidden_heal_states.remove(&window_label);
                    last_topmost_heal_at.remove(&window_label);
                    strip_cached_geom.remove(&window_label);
                }

                // 1. Handle debounced post-move / post-resize geometry save & auto-snap/detach
                if !mouse_down && rt.visual_state != DockVisualState::Hidden {
                    if let Some(moved_at) = rt.last_user_move_at {
                        if now.saturating_duration_since(moved_at) >= Duration::from_millis(MOVE_DEBOUNCE_MS) {
                            let claimed = manager
                                .inner
                                .lock()
                                .ok()
                                .and_then(|mut guard| {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        if entry.last_user_move_at == Some(moved_at)
                                            && entry.revealed
                                            && !entry.animating
                                            && entry.visual_state != DockVisualState::Hidden
                                        {
                                            let was_user_drag = entry.user_drag_detected;
                                            entry.last_user_move_at = None;
                                            entry.user_drag_detected = false;
                                            entry.latest_moved_pos = None;
                                            return Some(was_user_drag);
                                        }
                                    }
                                    None
                                });
                            if let Some(user_drag_detected) = claimed {
                                manager.handle_settled_geometry(
                                    &app,
                                    &win,
                                    &window_label,
                                    &rt,
                                    user_drag_detected,
                                );
                                continue;
                            }
                        }
                    }
                }

                // 2. Handle hover/click expand & leave auto-hide for docked windows
                let Some(edge) = rt.dock_edge else {
                    continue;
                };

                #[cfg(target_os = "windows")]
                if rt.visual_state == DockVisualState::Hidden && hide_mode == DockHideMode::Tag {
                    // On Windows in `Tag` mode, the Tauri sticky window is hidden via `hide_window`
                    // while its pure-Win32 layered edge handle is visible. Never skip polling
                    // because the Tauri window is hidden, and skip off-screen position drift healing.
                    hidden_heal_states.remove(&window_label);
                    let elapsed_ms = last_topmost_heal_at
                        .get(&window_label)
                        .map(|t| now.duration_since(*t).as_millis() as u64);
                    if elapsed_ms.map_or(true, |ms| ms >= TOPMOST_HEAL_INTERVAL_MS)
                        && should_attempt_topmost_heal(
                            true,
                            platform::is_fullscreen_app_active(),
                            elapsed_ms,
                        )
                    {
                        last_topmost_heal_at.insert(window_label.clone(), now);
                        platform::ensure_dock_handle_topmost(&app, &window_label);
                    }
                    let cached = match (rt.expanded_rect, rt.hidden_work_area) {
                        (Some(exp), Some((work, sc))) => Some((exp, work, sc)),
                        _ if !mouse_down => {
                            read_window_and_work_area(&win).map(|(w_rect, work, sc)| {
                                let exp = rt.expanded_rect.unwrap_or(w_rect);
                                (exp, work, sc)
                            })
                        }
                        _ => None,
                    };
                    let Some((exp_rect, work_rect, scale)) = cached else {
                        continue;
                    };
                    let (slot_start, slot_len) = rt.handle_slot.unwrap_or_else(|| {
                        preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length)
                    });
                    let Some(cursor_pos) = cursor else {
                        continue;
                    };
                    let in_trigger = !is_dragging_note_window
                        && is_cursor_in_tag_trigger_zone(
                            cursor_pos.x,
                            cursor_pos.y,
                            slot_start,
                            slot_len,
                            work_rect,
                            edge,
                            scale,
                            peek_strip,
                        );
                    if in_trigger {
                        if mouse_down {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        } else {
                            let entered_at = match rt.hover_entered_at {
                                Some(t) => t,
                                None => {
                                    if let Ok(mut guard) = manager.inner.lock() {
                                        if let Some(entry) = guard.windows.get_mut(&window_label) {
                                            entry.hover_entered_at = Some(now);
                                        }
                                    }
                                    now
                                }
                            };
                            if now.duration_since(entered_at)
                                >= Duration::from_millis(HOVER_EXPAND_DEBOUNCE_MS)
                            {
                                manager.expand_docked_window(
                                    &app,
                                    &window_label,
                                    edge,
                                    crate::telemetry::DockExpandTrigger::Hover,
                                );
                            }
                        }
                    } else if rt.hover_entered_at.is_some() {
                        if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(&window_label) {
                                entry.hover_entered_at = None;
                            }
                        }
                    }
                    continue;
                }

                // Skip blocking OS geometry queries while dragging, but allow direct clicks on
                // a hidden Strip-mode edge to expand immediately using cached geometry.
                if mouse_down {
                    if let (Some(cursor_pos), Some((cached_win, cached_work, cached_scale))) =
                        (cursor, strip_cached_geom.get(&window_label).copied())
                    {
                        let in_trigger = is_cursor_in_strip_trigger_zone(
                            cursor_pos.x,
                            cursor_pos.y,
                            cached_win,
                            cached_work,
                            edge,
                            cached_scale,
                            strip_width,
                        );
                        if should_expand_strip_on_click(
                            rt.visual_state,
                            hide_mode,
                            mouse_down,
                            is_dragging_note_window,
                            in_trigger,
                        ) {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        }
                    }
                    continue;
                }
                let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                    continue;
                };
                manager.set_scale_factor(&window_label, scale);

                if rt.visual_state == DockVisualState::Hidden {
                    if hide_mode == DockHideMode::Strip {
                        strip_cached_geom.insert(window_label.clone(), (win_rect, work_rect, scale));
                    }
                    let exp_rect = rt
                        .expanded_rect
                        .map(|exp| RectPx {
                            x: exp.x,
                            y: exp.y,
                            width: if win_rect.width > 0 {
                                win_rect.width
                            } else {
                                exp.width
                            },
                            height: if win_rect.height > 0 {
                                win_rect.height
                            } else {
                                exp.height
                            },
                        })
                        .unwrap_or(win_rect);

                    // Self-heal if OS shifted a docked-hidden window away from its expected edge
                    // position (e.g. after display topology changes or account switches).
                    let (expected_hx, expected_hy) = match hide_mode {
                        DockHideMode::Strip => compute_strip_hidden_position(
                            exp_rect,
                            work_rect,
                            edge,
                            scale,
                            strip_width,
                        ),
                        DockHideMode::Tag => compute_hidden_position_with_peek(
                            exp_rect,
                            work_rect,
                            edge,
                            scale,
                            peek_strip,
                        ),
                    };

                    if is_hidden_position_drifted(win_rect, expected_hx, expected_hy, scale) {
                        let previous_heal = hidden_heal_states.get(&window_label).copied();
                        let can_attempt = previous_heal
                            .map_or(true, |state| now >= state.next_attempt_at);
                        if can_attempt {
                            let still_hidden = if let Ok(mut guard) = manager.inner.lock() {
                                if guard.hide_mode != hide_mode {
                                    false
                                } else if let Some(entry) = guard.windows.get_mut(&window_label) {
                                    if entry.revealed
                                        && !entry.animating
                                        && entry.visual_state == DockVisualState::Hidden
                                        && entry.dock_edge == Some(edge)
                                    {
                                        entry.ignore_moved_until =
                                            Some(now + Duration::from_millis(POST_ANIM_IGNORE_MS));
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                            if !still_hidden {
                                hidden_heal_states.remove(&window_label);
                                continue;
                            }
                            let _ =
                                win.set_position(PhysicalPosition::new(expected_hx, expected_hy));

                            let should_restore_style = previous_heal
                                .and_then(|state| state.last_style_at)
                                .map_or(true, |last| {
                                    now.duration_since(last)
                                        >= Duration::from_millis(SELF_HEAL_STYLE_INTERVAL_MS)
                                });
                            if should_restore_style {
                                platform::apply_sticky_window_style(&win);
                                if !platform::is_fullscreen_app_active() {
                                    let _ = platform::ensure_window_topmost_no_activate(&win);
                                }
                            }

                            let attempts = previous_heal
                                .map_or(1, |state| state.attempts.saturating_add(1));
                            hidden_heal_states.insert(
                                window_label.clone(),
                                HiddenHealState {
                                    attempts,
                                    next_attempt_at: now
                                        + HiddenHealState::delay_for_attempt(attempts),
                                    last_style_at: if should_restore_style {
                                        Some(now)
                                    } else {
                                        previous_heal.and_then(|state| state.last_style_at)
                                    },
                                },
                            );

                            // Read geometry outside the mutex: window getters block on the main
                            // event loop, whose move/resize callbacks lock `inner`.
                            if let Some(updated_rect) = read_window_rect(&win) {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.last_known_rect = Some(updated_rect);
                                    }
                                }
                            }
                            continue;
                        }
                    } else {
                        hidden_heal_states.remove(&window_label);
                        if hide_mode == DockHideMode::Strip {
                            let elapsed_ms = last_topmost_heal_at
                                .get(&window_label)
                                .map(|t| now.duration_since(*t).as_millis() as u64);
                            if elapsed_ms.map_or(true, |ms| ms >= TOPMOST_HEAL_INTERVAL_MS)
                                && should_attempt_topmost_heal(
                                    true,
                                    platform::is_fullscreen_app_active(),
                                    elapsed_ms,
                                )
                            {
                                let still_hidden_strip = manager
                                    .inner
                                    .lock()
                                    .ok()
                                    .and_then(|g| {
                                        if g.hide_mode != DockHideMode::Strip {
                                            return Some(false);
                                        }
                                        g.windows.get(&window_label).map(|entry| {
                                            entry.visual_state == DockVisualState::Hidden
                                                && !entry.animating
                                        })
                                    })
                                    .unwrap_or(false);
                                if still_hidden_strip {
                                    last_topmost_heal_at.insert(window_label.clone(), now);
                                    platform::set_window_no_activate(&win, true);
                                    let _ = platform::ensure_window_topmost_no_activate(&win);
                                }
                            }
                        }
                    }

                    let Some(cursor_pos) = cursor else {
                        continue;
                    };

                    let (in_trigger, debounce_ms) = match hide_mode {
                        DockHideMode::Strip => (
                            !is_dragging_note_window
                                && is_cursor_in_strip_trigger_zone(
                                    cursor_pos.x,
                                    cursor_pos.y,
                                    win_rect,
                                    work_rect,
                                    edge,
                                    scale,
                                    strip_width,
                                ),
                            STRIP_HOVER_EXPAND_DEBOUNCE_MS,
                        ),
                        DockHideMode::Tag => {
                            let (slot_start, slot_len) = rt.handle_slot.unwrap_or_else(|| {
                                preferred_handle_slot_for_rect(exp_rect, edge, scale, handle_length)
                            });
                            (
                                !is_dragging_note_window
                                    && is_cursor_in_tag_trigger_zone(
                                        cursor_pos.x,
                                        cursor_pos.y,
                                        slot_start,
                                        slot_len,
                                        work_rect,
                                        edge,
                                        scale,
                                        peek_strip,
                                    ),
                                HOVER_EXPAND_DEBOUNCE_MS,
                            )
                        }
                    };

                    if in_trigger {
                        let entered_at = match rt.hover_entered_at {
                            Some(t) => t,
                            None => {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.hover_entered_at = Some(now);
                                    }
                                }
                                now
                            }
                        };
                        if now.duration_since(entered_at) >= Duration::from_millis(debounce_ms) {
                            manager.expand_docked_window(
                                &app,
                                &window_label,
                                edge,
                                crate::telemetry::DockExpandTrigger::Hover,
                            );
                        }
                    } else if rt.hover_entered_at.is_some() {
                        if let Ok(mut guard) = manager.inner.lock() {
                            if let Some(entry) = guard.windows.get_mut(&window_label) {
                                entry.hover_entered_at = None;
                            }
                        }
                    }
                    continue;
                }

                let Some(cursor_pos) = cursor else {
                    continue;
                };

                match rt.visual_state {
                    DockVisualState::Hidden => {}
                    DockVisualState::Expanded => {
                        let typing_recently = rt.last_typing_at.is_some_and(|t| {
                            now.duration_since(t) < Duration::from_millis(TYPING_GRACE_MS)
                        });
                        let keep_open = should_keep_expanded_dock_open(
                            rt.auto_hide_paused,
                            mouse_down,
                            rt.hold_open,
                            rt.selection_hold,
                            typing_recently,
                            is_cursor_in_keep_open_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                scale,
                            ),
                        );

                        if keep_open {
                            if rt.mouse_left_at.is_some() {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&window_label) {
                                        entry.mouse_left_at = None;
                                    }
                                }
                            }
                        } else {
                            let left_at = match rt.mouse_left_at {
                                Some(t) => t,
                                None => {
                                    if let Ok(mut guard) = manager.inner.lock() {
                                        if let Some(entry) = guard.windows.get_mut(&window_label) {
                                            entry.mouse_left_at = Some(now);
                                        }
                                    }
                                    now
                                }
                            };
                            if now.duration_since(left_at)
                                >= Duration::from_millis(HIDE_LEAVE_DELAY_MS)
                            {
                                manager.hide_docked_window(&app, &window_label, edge);
                            }
                        }
                    }
                    DockVisualState::Normal => {}
                }
            }

            let poll_ms = if all_docked_hidden && !mouse_down {
                HIDDEN_POLL_MS
            } else {
                ACTIVE_POLL_MS
            };
            thread::sleep(Duration::from_millis(poll_ms));
        });
    }

    fn handle_settled_geometry(
        &self,
        app: &AppHandle,
        win: &WebviewWindow,
        window_label: &str,
        rt: &NoteWindowRuntime,
        user_drag_detected: bool,
    ) {
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(win) else {
            return;
        };
        if win.is_minimized().unwrap_or(false)
            || is_minimized_or_degenerate_rect(win_rect)
            || work_rect.width <= 0
            || work_rect.height <= 0
        {
            return;
        }
        self.set_scale_factor(window_label, scale);
        let all_full_monitors = read_all_monitor_full_rects(app);
        let current_full = read_monitor_full_rect(&win).unwrap_or(work_rect);

        if let Some(edge) = rt.dock_edge {
            if should_auto_detach_dock(user_drag_detected, win_rect, work_rect, edge, scale) {
                // User dragged the docked window away from the screen edge -> auto-undock.
                platform::remove_dock_handle(app, window_label);
                platform::set_window_no_activate(win, false);
                let (latest_pinned, active_note_id) = if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(window_label) {
                        entry.dock_edge = None;
                        entry.visual_state = DockVisualState::Normal;
                        entry.auto_hide_paused = false;
                        entry.expanded_rect = None;
                        entry.hidden_work_area = None;
                        entry.handle_slot = None;
                        entry.handle_metrics = None;
                        entry.applied_handle_visual = None;
                        entry.mouse_left_at = None;
                        entry.hover_entered_at = None;
                        entry.last_known_rect = Some(win_rect);
                        entry.latest_moved_pos = None;
                        (entry.pinned, entry.active_note_id.clone())
                    } else {
                        (rt.pinned, rt.active_note_id.clone())
                    }
                } else {
                    (rt.pinned, rt.active_note_id.clone())
                };
                self.sync_effective_topmost(window_label, win, latest_pinned);
                persist_geometry_and_dock(
                    app,
                    window_label,
                    win_rect.x,
                    win_rect.y,
                    win_rect,
                    scale,
                    None,
                );
                let _ = app.emit_to(
                    window_label,
                    DOCK_STATE_EVENT,
                    DockStatePayload {
                        window_label: window_label.to_string(),
                        note_id: active_note_id,
                        dock_edge: None,
                        visual_state: DockVisualState::Normal,
                        auto_hide_paused: false,
                        dock_hide_mode: self.hide_mode(),
                        handle_offset: None,
                        handle_length: None,
                        handle_thickness: None,
                    },
                );
                self.recompute_stagger_slots(app, Some(edge));
                crate::telemetry::record_event(
                    app,
                    crate::telemetry::TelemetryEvent::DockToggled(
                        crate::telemetry::DockToggledProps {
                            action: crate::telemetry::DockToggleAction::Undocked,
                            edge: crate::telemetry::DockToggleEdge::from(edge),
                            hide_mode: crate::telemetry::TelemetryDockHideMode::from(
                                self.hide_mode(),
                            ),
                        },
                    ),
                );
            } else {
                // Still docked: align flush to edge and persist expanded geometry.
                let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
                let exp_rect = RectPx {
                    x: ex,
                    y: ey,
                    width: win_rect.width,
                    height: win_rect.height,
                };
                if (ex - win_rect.x).abs() > 1 || (ey - win_rect.y).abs() > 1 {
                    if let Ok(mut guard) = self.inner.lock() {
                        if let Some(entry) = guard.windows.get_mut(window_label) {
                            entry.expanded_rect = Some(exp_rect);
                        }
                    }
                    self.animate_to(
                        app,
                        window_label,
                        ex,
                        ey,
                        Some(edge),
                        DockVisualState::Expanded,
                    );
                } else if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(window_label) {
                        entry.last_known_rect = Some(win_rect);
                        entry.latest_moved_pos = None;
                        entry.expanded_rect = Some(exp_rect);
                    }
                }
                persist_geometry_and_dock(
                    app,
                    window_label,
                    ex,
                    ey,
                    win_rect,
                    scale,
                    Some(edge),
                );
                self.recompute_stagger_slots(app, Some(edge));
            }
        } else if let Some(edge) = (user_drag_detected
            && is_user_drag_move(rt.last_known_rect, win_rect))
            .then(|| detect_snap_edge(win_rect, work_rect, current_full, &all_full_monitors, scale))
            .flatten()
        {
            // User dragged a normal window to an outer screen edge -> auto-dock.
            let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
            let exp_rect = RectPx {
                x: ex,
                y: ey,
                width: win_rect.width,
                height: win_rect.height,
            };
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(entry) = guard.windows.get_mut(window_label) {
                    entry.expanded_rect = Some(exp_rect);
                }
            }
            self.sync_effective_topmost(window_label, win, true);
            persist_geometry_and_dock(app, window_label, ex, ey, win_rect, scale, Some(edge));
            self.animate_to(
                app,
                window_label,
                ex,
                ey,
                Some(edge),
                DockVisualState::Expanded,
            );
            self.recompute_stagger_slots(app, Some(edge));
            crate::telemetry::record_event(
                app,
                crate::telemetry::TelemetryEvent::DockToggled(
                    crate::telemetry::DockToggledProps {
                        action: crate::telemetry::DockToggleAction::Docked,
                        edge: crate::telemetry::DockToggleEdge::from(edge),
                        hide_mode: crate::telemetry::TelemetryDockHideMode::from(self.hide_mode()),
                    },
                ),
            );
        } else {
            // Normal window move/resize -> persist logical geometry and update baseline rect.
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(entry) = guard.windows.get_mut(window_label) {
                    entry.last_known_rect = Some(win_rect);
                    entry.latest_moved_pos = None;
                }
            }
            persist_normal_geometry(app, window_label, win_rect, scale, rt.collapsed);
        }
    }
}

pub fn read_window_rect(win: &WebviewWindow) -> Option<RectPx> {
    let pos = win.outer_position().ok()?;
    let size = win.outer_size().ok()?;
    Some(RectPx {
        x: pos.x,
        y: pos.y,
        width: size.width as i32,
        height: size.height as i32,
    })
}

pub fn read_window_and_work_area(win: &WebviewWindow) -> Option<(RectPx, RectPx, f64)> {
    let win_rect = read_window_rect(win)?;
    let scale = win.scale_factor().ok().unwrap_or(1.0).max(0.5);
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())?;
    let wa = monitor.work_area();
    let work_rect = RectPx {
        x: wa.position.x,
        y: wa.position.y,
        width: wa.size.width as i32,
        height: wa.size.height as i32,
    };
    Some((win_rect, work_rect, scale))
}

pub fn read_monitor_full_rect(win: &WebviewWindow) -> Option<RectPx> {
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())?;
    let pos = monitor.position();
    let size = monitor.size();
    Some(RectPx {
        x: pos.x,
        y: pos.y,
        width: size.width as i32,
        height: size.height as i32,
    })
}

pub fn read_all_monitor_full_rects(app: &AppHandle) -> Vec<RectPx> {
    app.available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let pos = m.position();
            let size = m.size();
            RectPx {
                x: pos.x,
                y: pos.y,
                width: size.width as i32,
                height: size.height as i32,
            }
        })
        .collect()
}

pub fn read_all_monitor_work_areas(app: &AppHandle) -> Vec<RectPx> {
    let primary_rect = app.primary_monitor().ok().flatten().map(|m| {
        let wa = m.work_area();
        RectPx {
            x: wa.position.x,
            y: wa.position.y,
            width: wa.size.width as i32,
            height: wa.size.height as i32,
        }
    });
    let mut rects: Vec<RectPx> = app
        .available_monitors()
        .unwrap_or_default()
        .into_iter()
        .map(|m| {
            let wa = m.work_area();
            RectPx {
                x: wa.position.x,
                y: wa.position.y,
                width: wa.size.width as i32,
                height: wa.size.height as i32,
            }
        })
        .collect();
    if let Some(primary) = primary_rect {
        if let Some(idx) = rects.iter().position(|r| *r == primary) {
            if idx != 0 {
                rects.swap(0, idx);
            }
        } else {
            rects.insert(0, primary);
        }
    }
    rects
}

fn persist_normal_geometry(
    app: &AppHandle,
    window_label: &str,
    win_rect: RectPx,
    scale: f64,
    collapsed: bool,
) {
    let lx = (win_rect.x as f64 / scale).round();
    let ly = (win_rect.y as f64 / scale).round();
    let lw = (win_rect.width as f64 / scale).round().max(240.0);
    let lh = if collapsed {
        None
    } else {
        Some((win_rect.height as f64 / scale).round().max(180.0))
    };

    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return;
    };

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        match host {
            WindowHost::Single(note_id) => {
                let _ = store.set_geometry(&note_id, lx, ly, lw, lh);
            }
            WindowHost::Group(group_id) => {
                if let Some(height) = lh {
                    let _ = store.set_tab_group_geometry(&group_id, lx, ly, lw, height);
                } else {
                    let _ = store.patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            x: Some(lx),
                            y: Some(ly),
                            width: Some(lw),
                            ..Default::default()
                        },
                    );
                }
            }
        }
    };
}

fn persist_geometry_and_dock(
    app: &AppHandle,
    window_label: &str,
    phys_x: i32,
    phys_y: i32,
    win_rect: RectPx,
    scale: f64,
    dock_edge: Option<DockEdge>,
) {
    let collapsed = app
        .state::<DockManager>()
        .inner
        .lock()
        .ok()
        .and_then(|g| g.windows.get(window_label).map(|rt| rt.collapsed))
        .unwrap_or(false);

    let lx = (phys_x as f64 / scale).round();
    let ly = (phys_y as f64 / scale).round();
    let lw = (win_rect.width as f64 / scale).round().max(240.0);
    let lh = if collapsed {
        None
    } else {
        Some((win_rect.height as f64 / scale).round().max(180.0))
    };

    let Some(host) = app
        .try_state::<WindowRegistry>()
        .and_then(|reg| reg.host_for_label(window_label))
    else {
        return;
    };

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        match host {
            WindowHost::Single(note_id) => {
                let _ = store.set_geometry(&note_id, lx, ly, lw, lh);
                let _ = store.set_dock_edge(&note_id, dock_edge);
            }
            WindowHost::Group(group_id) => {
                if let Some(height) = lh {
                    let _ = store.set_tab_group_geometry(&group_id, lx, ly, lw, height);
                } else {
                    let _ = store.patch_tab_group(
                        &group_id,
                        TabGroupPatch {
                            x: Some(lx),
                            y: Some(ly),
                            width: Some(lw),
                            ..Default::default()
                        },
                    );
                }
                let _ = store.set_tab_group_dock_edge(&group_id, dock_edge);
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work_1080p() -> RectPx {
        RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1040,
        }
    }

    #[test]
    fn hidden_self_heal_backoff_grows_and_caps() {
        let d1 = HiddenHealState::delay_for_attempt(1);
        let d2 = HiddenHealState::delay_for_attempt(2);
        let d3 = HiddenHealState::delay_for_attempt(3);
        let d4 = HiddenHealState::delay_for_attempt(4);
        let d5 = HiddenHealState::delay_for_attempt(5);
        assert_eq!(d1, Duration::from_millis(SELF_HEAL_BASE_BACKOFF_MS));
        assert!(d1 < d2 && d2 < d3 && d3 < d4);
        assert_eq!(d5, Duration::from_millis(SELF_HEAL_MAX_BACKOFF_MS));
        assert_eq!(
            HiddenHealState::delay_for_attempt(50),
            Duration::from_millis(SELF_HEAL_MAX_BACKOFF_MS)
        );
    }

    #[test]
    fn detects_outer_edges_and_skips_inner_monitor_seam() {
        let left_mon = work_1080p();
        let right_mon = RectPx {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let both = vec![left_mon, right_mon];

        let seam_win = RectPx {
            x: 1600,
            y: 200,
            width: 315,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(seam_win, left_mon, left_mon, &both, 1.0),
            None
        );
        assert_eq!(
            nearest_dock_edge(seam_win, left_mon, left_mon, &both),
            DockEdge::Top
        );

        let left_win = RectPx {
            x: 10,
            y: 200,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(left_win, left_mon, left_mon, &both, 1.0),
            Some(DockEdge::Left)
        );

        let top_win = RectPx {
            x: 500,
            y: 8,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(top_win, left_mon, left_mon, &both, 1.0),
            Some(DockEdge::Top)
        );
    }

    #[test]
    fn vertically_stacked_monitors_with_48px_taskbar_and_left_vertical_taskbar_skip_seams() {
        // Case 1: Vertically stacked monitors where top monitor has a 48px bottom taskbar.
        // Full rects touch cleanly at y=1080, while work areas have a 48px gap (1032 vs 1080).
        let top_full = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let bottom_full = RectPx {
            x: 0,
            y: 1080,
            width: 1920,
            height: 1080,
        };
        let bottom_work = RectPx {
            x: 0,
            y: 1080,
            width: 1920,
            height: 1032,
        };
        let all_vertical_full = [top_full, bottom_full];

        assert!(has_adjacent_monitor(
            bottom_full,
            DockEdge::Top,
            &all_vertical_full
        ));
        let top_seam_win = RectPx {
            x: 600,
            y: 1084,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(
                top_seam_win,
                bottom_work,
                bottom_full,
                &all_vertical_full,
                1.0
            ),
            None
        );
        let bottom_edges = dockable_edges_for(bottom_full, &all_vertical_full);
        assert!(!bottom_edges.contains(&DockEdge::Top));
        assert!(bottom_edges.contains(&DockEdge::Left));
        assert!(bottom_edges.contains(&DockEdge::Right));

        // Case 2: Side-by-side monitors where right monitor has a 60px left vertical taskbar.
        // Full rects touch at x=1920, while work_area starts at x=1980.
        let left_full = RectPx {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let right_full = RectPx {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let right_work = RectPx {
            x: 1980,
            y: 0,
            width: 1860,
            height: 1080,
        };
        let all_horiz_full = [left_full, right_full];

        assert!(has_adjacent_monitor(
            right_full,
            DockEdge::Left,
            &all_horiz_full
        ));
        let left_seam_win = RectPx {
            x: 1984,
            y: 300,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(
                left_seam_win,
                right_work,
                right_full,
                &all_horiz_full,
                1.0
            ),
            None
        );
        assert_ne!(
            nearest_dock_edge(left_seam_win, right_work, right_full, &all_horiz_full),
            DockEdge::Left
        );
    }

    #[test]
    fn minimized_windows_offscreen_coords_never_trigger_auto_dock() {
        let work = work_1080p();
        let minimized = RectPx {
            x: -32000,
            y: -32000,
            width: 320,
            height: 360,
        };
        assert_eq!(detect_snap_edge(minimized, work, work, &[work], 1.0), None);
    }

    #[test]
    fn user_drag_move_distinguishes_drag_from_left_border_resize_and_noop() {
        let base = RectPx {
            x: 100,
            y: 120,
            width: 320,
            height: 360,
        };
        assert!(!is_user_drag_move(None, base));
        assert!(!is_user_drag_move(Some(base), base));

        // Left-border resize shifts both x and width -> NOT a drag
        let resized = RectPx {
            x: 10,
            y: 120,
            width: 410,
            height: 360,
        };
        assert!(!is_user_drag_move(Some(base), resized));

        // Genuine drag shifts x/y while width/height stay constant -> drag
        let dragged = RectPx {
            x: 8,
            y: 125,
            width: 320,
            height: 360,
        };
        assert!(is_user_drag_move(Some(base), dragged));
    }

    #[test]
    fn unrevealed_window_ignores_move_events_and_sibling_state_stays_isolated() {
        let mgr = DockManager::new();
        let rect_a = RectPx {
            x: 1600,
            y: 100,
            width: 320,
            height: 360,
        };
        let rect_b = RectPx {
            x: 300,
            y: 200,
            width: 320,
            height: 360,
        };
        mgr.register_window(
            "note-win-a",
            "note-a",
            1,
            Some(DockEdge::Right),
            false,
            false,
            Some(rect_a),
        );
        mgr.register_window("note-win-b", "note-b", 1, None, false, false, Some(rect_b));

        assert!(!mgr.is_revealed("note-win-a"));
        mgr.on_window_moved_or_resized("note-win-b");
        {
            let guard = mgr.inner.lock().unwrap();
            assert!(guard.windows["note-win-b"].last_user_move_at.is_none());
        }

        // First mark_revealed returns true, second is idempotent false
        assert!(mgr.mark_revealed("note-win-a", Some(rect_a), 1.0));
        assert!(!mgr.mark_revealed("note-win-a", Some(rect_a), 1.0));
        assert!(mgr.is_revealed("note-win-a"));
        assert!(!mgr.is_revealed("note-win-b"));

        let state_b = mgr.get_dock_state("note-win-b");
        assert_eq!(state_b.window_label, "note-win-b");
        assert_eq!(state_b.note_id, "note-b");
        assert_eq!(state_b.dock_edge, None);
        assert_eq!(state_b.visual_state, DockVisualState::Normal);
    }

    #[test]
    fn resizing_inner_border_does_not_falsely_undock() {
        let work = work_1080p();
        let resized_right = RectPx {
            x: 1500,
            y: 200,
            width: 420,
            height: 360,
        };
        assert!(!should_detach_dock(resized_right, work, DockEdge::Right, 1.0));

        let dragged_away = RectPx {
            x: 1540,
            y: 200,
            width: 320,
            height: 360,
        };
        assert!(should_detach_dock(dragged_away, work, DockEdge::Right, 1.0));
    }

    #[test]
    fn hidden_position_leaves_exact_peek_strip_scaled() {
        let work = work_1080p();
        let win = RectPx {
            x: 0,
            y: 200,
            width: 480,
            height: 540,
        };
        let (hx, hy) = compute_hidden_position(win, work, DockEdge::Left, 1.5);
        assert_eq!(hx, -474);
        assert_eq!(hy, 200);

        let (rx, ry) = compute_hidden_position(win, work, DockEdge::Right, 1.5);
        assert_eq!(rx, 1920 - 6);
        assert_eq!(ry, 200);
    }

    #[test]
    fn tag_trigger_zone_uses_exact_slot_and_minimum_hit_thickness_without_cross_trigger() {
        let work = work_1080p();
        // Two staggered handles on Right edge with 6px gap: [300, 352] and [358, 410].
        // Even at 2px visual thickness, perpendicular hit thickness is at least 5px (x >= 1915).
        assert!(is_cursor_in_tag_trigger_zone(
            1915.0,
            326.0,
            300,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        assert!(!is_cursor_in_tag_trigger_zone(
            1914.0,
            326.0,
            300,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));

        // Along-edge tolerance is strictly +/- 1px: cursor in the 6px gap (y=355) triggers neither.
        assert!(is_cursor_in_tag_trigger_zone(
            1919.0,
            353.0,
            300,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        assert!(!is_cursor_in_tag_trigger_zone(
            1919.0,
            355.0,
            300,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        assert!(!is_cursor_in_tag_trigger_zone(
            1919.0,
            355.0,
            358,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        // Cursor over tag B (y=380) never cross-triggers tag A.
        assert!(!is_cursor_in_tag_trigger_zone(
            1919.0,
            380.0,
            300,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        assert!(is_cursor_in_tag_trigger_zone(
            1919.0,
            380.0,
            358,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
    }

    #[test]
    fn staggered_handle_slots_resolve_overlaps_overflow_and_deterministic_order() {
        // 1. Overlapping handles at the same preferred start stagger with exact 6px gap,
        //    ordered deterministically by (preferred_start, id).
        let items = vec![
            ("note-c".to_string(), 200, 52),
            ("note-a".to_string(), 200, 52),
            ("note-b".to_string(), 200, 52),
        ];
        let slots = compute_staggered_handle_slots(&items, (0, 1040), 6);
        assert_eq!(slots["note-a"], 200);
        assert_eq!(slots["note-b"], 258); // 200 + 52 + 6
        assert_eq!(slots["note-c"], 316); // 258 + 52 + 6

        // 2. Overflowing tail near bottom/right shifts the overflowing group back inside
        //    [work_min + margin, work_max - margin - length] without disturbing distant slots.
        let near_bottom = vec![
            ("top".to_string(), 100, 52),
            ("tail-1".to_string(), 980, 52),
            ("tail-2".to_string(), 980, 52),
        ];
        let shifted = compute_staggered_handle_slots(&near_bottom, (0, 1040), 6);
        // max_bound = 1040 - 6 = 1034; tail-2 ends at 1034 => starts at 982;
        // tail-1 ends at 982 - 6 = 976 => starts at 924.
        assert_eq!(shifted["top"], 100);
        assert_eq!(shifted["tail-1"], 924);
        assert_eq!(shifted["tail-2"], 982);
        assert_eq!(shifted["tail-2"] - (shifted["tail-1"] + 52), 6);
        assert!(shifted["tail-2"] + 52 <= 1040 - 6);
    }

    #[test]
    fn tag_clip_geometry_aligns_edges_rounds_inner_corners_and_shifts_minimally() {
        let work = work_1080p();
        let exp = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };

        // Right edge: slot inside expanded span => no along-edge shift.
        let right = compute_tag_clip_geometry(exp, work, DockEdge::Right, 354, 52, 1.0, 4.0);
        assert_eq!(right.hidden_x, 1600);
        assert_eq!(right.hidden_y, 200);
        assert_eq!(right.clip_rect, (316, 154, 324, 206, 4));
        assert_eq!(right.handle_offset, 154.0);
        assert_eq!(right.handle_length, 52.0);
        assert_eq!(right.handle_thickness, 4.0);

        // Right edge: staggered slot pushed below expanded bottom (560) => minimal shift.
        let shifted = compute_tag_clip_geometry(exp, work, DockEdge::Right, 540, 52, 1.0, 4.0);
        assert_eq!(shifted.hidden_x, 1600);
        assert_eq!(shifted.hidden_y, 232); // 540 + 52 - 360 = 232
        assert_eq!(shifted.clip_rect, (316, 308, 324, 360, 4));

        // Left edge at 2px thickness and 1.5x DPI => thick_px=3, radius_px=3.
        let left_exp = RectPx {
            x: 0,
            y: 120,
            width: 480,
            height: 540,
        };
        let left = compute_tag_clip_geometry(left_exp, work, DockEdge::Left, 300, 78, 1.5, 2.0);
        assert_eq!(left.hidden_x, 0);
        assert_eq!(left.hidden_y, 120);
        assert_eq!(left.clip_rect, (-3, 180, 3, 258, 3));

        // Top edge at 14px thickness => radius capped at 6px.
        let top_exp = RectPx {
            x: 400,
            y: 0,
            width: 320,
            height: 360,
        };
        let top = compute_tag_clip_geometry(top_exp, work, DockEdge::Top, 500, 60, 1.0, 14.0);
        assert_eq!(top.hidden_x, 400);
        assert_eq!(top.hidden_y, 0);
        assert_eq!(top.clip_rect, (100, -6, 160, 14, 6));
    }

    #[test]
    fn clamps_offscreen_window_back_into_primary_monitor() {
        let primary = work_1080p();
        let offscreen = RectPx {
            x: 2500,
            y: 300,
            width: 320,
            height: 360,
        };
        let (cx, cy) = clamp_window_to_monitors(offscreen, &[primary]);
        assert_eq!(cx, 1920 - 320);
        assert_eq!(cy, 300);
    }

    fn logical_work_area() -> LogicalRect {
        LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        }
    }

    fn logical_rect(x: f64, y: f64, width: f64, height: f64) -> LogicalRect {
        LogicalRect {
            x,
            y,
            width,
            height,
        }
    }

    fn all_dockable() -> [DockEdge; 3] {
        [DockEdge::Left, DockEdge::Right, DockEdge::Top]
    }

    fn assert_no_dock_margin_violation(rect: LogicalRect, work: LogicalRect, dockable: &[DockEdge]) {
        if dockable.contains(&DockEdge::Left) {
            assert!(rect.x >= work.x + NEW_NOTE_DOCK_MARGIN_LOGICAL);
        }
        if dockable.contains(&DockEdge::Right) {
            assert!(rect.right() <= work.right() - NEW_NOTE_DOCK_MARGIN_LOGICAL);
        }
        if dockable.contains(&DockEdge::Top) {
            assert!(rect.y >= work.y + NEW_NOTE_DOCK_MARGIN_LOGICAL);
        }
        assert!(rect.x >= work.x);
        assert!(rect.y >= work.y);
        assert!(rect.bottom() <= work.bottom());
    }

    #[test]
    fn new_note_sits_beside_anchor_with_gap_and_no_overlap() {
        let work = logical_work_area();
        let dockable = all_dockable();
        let anchor = logical_rect(800.0, 400.0, 320.0, 360.0);
        let (x, y) = compute_new_note_position(
            320.0,
            360.0,
            Some(anchor),
            &[anchor],
            work,
            &dockable,
        );
        let placed = logical_rect(x, y, 320.0, 360.0);
        assert!(!rects_overlap(placed, anchor));
        assert_no_dock_margin_violation(placed, work, &dockable);
        assert_eq!(placed.x, anchor.right() + NEW_NOTE_GAP_LOGICAL);
        assert_eq!(placed.y, anchor.y);
    }

    #[test]
    fn new_note_from_docked_anchor_avoids_snap_zones() {
        let work = logical_work_area();
        let dockable = all_dockable();

        // Dock right parent flush against the right screen edge.
        let right_anchor = logical_rect(1600.0, 200.0, 320.0, 360.0);
        let (x, y) = compute_new_note_position(
            320.0,
            360.0,
            Some(right_anchor),
            &[right_anchor],
            work,
            &dockable,
        );
        let placed = logical_rect(x, y, 320.0, 360.0);
        assert!(!rects_overlap(placed, right_anchor));
        assert_no_dock_margin_violation(placed, work, &dockable);
        assert_eq!(placed.x + placed.width, right_anchor.x - NEW_NOTE_GAP_LOGICAL);

        // Dock top parent flush against the top screen edge.
        let top_anchor = logical_rect(600.0, 0.0, 320.0, 360.0);
        let (tx, ty) = compute_new_note_position(
            320.0,
            360.0,
            Some(top_anchor),
            &[top_anchor],
            work,
            &dockable,
        );
        let top_placed = logical_rect(tx, ty, 320.0, 360.0);
        assert!(!rects_overlap(top_placed, top_anchor));
        assert_no_dock_margin_violation(top_placed, work, &dockable);
    }

    #[test]
    fn new_note_avoids_other_notes_when_side_slot_is_blocked() {
        let work = logical_work_area();
        let dockable = all_dockable();
        let anchor = logical_rect(700.0, 400.0, 320.0, 360.0);
        let blocker_right = logical_rect(1036.0, 400.0, 320.0, 360.0);
        let existing = [anchor, blocker_right];
        let (x, y) = compute_new_note_position(
            320.0,
            360.0,
            Some(anchor),
            &existing,
            work,
            &dockable,
        );
        let placed = logical_rect(x, y, 320.0, 360.0);
        assert!(!rects_overlap(placed, anchor));
        assert!(!rects_overlap(placed, blocker_right));
        assert_no_dock_margin_violation(placed, work, &dockable);
    }

    #[test]
    fn new_note_without_anchor_stays_off_dockable_edges() {
        let work = logical_work_area();
        let dockable = all_dockable();
        let (x, y) = compute_new_note_position(320.0, 360.0, None, &[], work, &dockable);
        let placed = logical_rect(x, y, 320.0, 360.0);
        assert_no_dock_margin_violation(placed, work, &dockable);
        assert!(x >= NEW_NOTE_DOCK_MARGIN_LOGICAL);
        assert!(y >= NEW_NOTE_DOCK_MARGIN_LOGICAL);
    }

    #[test]
    fn inner_monitor_seams_are_not_treated_as_dockable_edges() {
        let left_mon = work_1080p();
        let right_mon = RectPx {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let both = [left_mon, right_mon];
        let edges = dockable_edges_for(left_mon, &both);
        assert!(edges.contains(&DockEdge::Left));
        assert!(edges.contains(&DockEdge::Top));
        assert!(!edges.contains(&DockEdge::Right));
    }

    #[test]
    fn logical_rect_conversion_applies_scale_factor() {
        let physical = RectPx {
            x: 1920,
            y: 480,
            width: 640,
            height: 720,
        };
        let logical = logical_rect_from_physical(physical, 2.0);
        assert_eq!(
            logical,
            LogicalRect {
                x: 960.0,
                y: 240.0,
                width: 320.0,
                height: 360.0
            }
        );
    }

    #[test]
    fn auto_hide_pause_only_toggles_docked_windows_and_preserves_state() {
        let mgr = DockManager::new();
        let rect = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };
        mgr.register_window(
            "note-win-docked",
            "note-docked",
            1,
            Some(DockEdge::Right),
            false,
            false,
            Some(rect),
        );
        mgr.register_window(
            "note-win-normal",
            "note-normal",
            1,
            None,
            false,
            false,
            Some(rect),
        );

        let initial = mgr.get_dock_state("note-win-docked");
        assert!(!initial.auto_hide_paused);
        assert_eq!(initial.visual_state, DockVisualState::Expanded);

        let toggled = mgr
            .toggle_auto_hide_paused_state("note-win-docked")
            .expect("docked note should toggle");
        assert!(toggled.auto_hide_paused);
        assert_eq!(toggled.dock_edge, Some(DockEdge::Right));
        assert_eq!(toggled.visual_state, DockVisualState::Expanded);
        assert!(!should_expand_after_pause_toggle(&toggled));

        let toggled_off = mgr
            .toggle_auto_hide_paused_state("note-win-docked")
            .expect("docked note should toggle off");
        assert!(!toggled_off.auto_hide_paused);

        assert!(mgr.toggle_auto_hide_paused_state("note-win-normal").is_none());
        let normal = mgr.get_dock_state("note-win-normal");
        assert!(!normal.auto_hide_paused);
        assert_eq!(normal.dock_edge, None);

        // Hidden paused note requests expansion without mutating the expanded flag logic.
        {
            let mut guard = mgr.inner.lock().unwrap();
            let rt = guard.windows.get_mut("note-win-docked").unwrap();
            rt.visual_state = DockVisualState::Hidden;
        }
        let hidden_toggled = mgr
            .toggle_auto_hide_paused_state("note-win-docked")
            .expect("hidden docked note should toggle");
        assert!(hidden_toggled.auto_hide_paused);
        assert_eq!(hidden_toggled.visual_state, DockVisualState::Hidden);
        assert!(should_expand_after_pause_toggle(&hidden_toggled));
    }

    #[test]
    fn custom_peek_width_is_clamped_and_applied_to_hidden_position_and_trigger_zone() {
        let work = work_1080p();
        let win = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };
        let (hx_thin, _) = compute_hidden_position_with_peek(win, work, DockEdge::Right, 1.0, 2.0);
        assert_eq!(hx_thin, 1920 - 2);

        let (hx_wide, _) = compute_hidden_position_with_peek(win, work, DockEdge::Right, 1.0, 12.0);
        assert_eq!(hx_wide, 1920 - 12);

        // Out-of-range values are clamped to [2, 14].
        let (hx_clamped_low, _) =
            compute_hidden_position_with_peek(win, work, DockEdge::Right, 1.0, 1.0);
        assert_eq!(hx_clamped_low, 1920 - 2);
        let (hx_clamped_high, _) =
            compute_hidden_position_with_peek(win, work, DockEdge::Right, 1.0, 40.0);
        assert_eq!(hx_clamped_high, 1920 - 14);

        // Wider peek strip expands the hover trigger zone accordingly.
        assert!(!is_cursor_in_tag_trigger_zone(
            1910.0,
            300.0,
            274,
            52,
            work,
            DockEdge::Right,
            1.0,
            2.0
        ));
        assert!(is_cursor_in_tag_trigger_zone(
            1910.0,
            300.0,
            274,
            52,
            work,
            DockEdge::Right,
            1.0,
            12.0
        ));
    }

    #[test]
    fn hidden_position_drift_detects_os_clamped_window_after_account_switch() {
        let work = work_1080p();
        let hidden_win = RectPx {
            x: 1910,
            y: 200,
            width: 320,
            height: 360,
        };
        let (hx, hy) = compute_hidden_position_with_peek(hidden_win, work, DockEdge::Right, 1.0, 10.0);
        assert!(!is_hidden_position_drifted(hidden_win, hx, hy, 1.0));

        // OS clamps the off-screen docked window back into the visible work area.
        let os_clamped_win = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };
        assert!(is_hidden_position_drifted(os_clamped_win, hx, hy, 1.0));
    }

    #[test]
    fn find_merge_target_window_matches_header_bands_and_picks_largest_overlap() {
        let target_a = MergeCandidateRect {
            window_label: "note-win-a".to_string(),
            rect: RectPx {
                x: 100,
                y: 100,
                width: 320,
                height: 360,
            },
            scale: 1.0,
        };
        let target_b = MergeCandidateRect {
            window_label: "note-win-b".to_string(),
            rect: RectPx {
                x: 340,
                y: 100,
                width: 320,
                height: 360,
            },
            scale: 1.0,
        };
        let candidates = vec![target_a.clone(), target_b.clone()];

        // Body-only overlap (dragged header is below target headers at y=160) -> no merge.
        let body_only = RectPx {
            x: 120,
            y: 160,
            width: 320,
            height: 360,
        };
        assert_eq!(
            find_merge_target_window("note-win-drag", body_only, 1.0, &candidates),
            None
        );

        // Overlaps target_a's header only -> picks target_a.
        let over_a = RectPx {
            x: 110,
            y: 120,
            width: 320,
            height: 360,
        };
        // Note: over_a spans x=[110..430]: overlaps target_a [100..420] by 310px, target_b [340..660] by 90px.
        assert_eq!(
            find_merge_target_window("note-win-drag", over_a, 1.0, &candidates).as_deref(),
            Some("note-win-a")
        );

        // Overlaps target_b more strongly -> picks target_b.
        let over_b = RectPx {
            x: 360,
            y: 110,
            width: 320,
            height: 360,
        };
        assert_eq!(
            find_merge_target_window("note-win-drag", over_b, 1.0, &candidates).as_deref(),
            Some("note-win-b")
        );

        // Never merges with itself.
        assert_eq!(
            find_merge_target_window("note-win-a", target_a.rect, 1.0, &[target_a]),
            None
        );

        // High-DPI scaling (1.5x -> header height = 66px): y=155 still overlaps target starting at y=100.
        let hidpi_target = MergeCandidateRect {
            window_label: "note-win-hidpi".to_string(),
            rect: RectPx {
                x: 200,
                y: 100,
                width: 480,
                height: 540,
            },
            scale: 1.5,
        };
        let hidpi_drag = RectPx {
            x: 220,
            y: 155,
            width: 480,
            height: 540,
        };
        assert_eq!(
            find_merge_target_window("note-win-drag", hidpi_drag, 1.5, &[hidpi_target]).as_deref(),
            Some("note-win-hidpi")
        );
    }

    #[test]
    fn tag_handle_rect_and_edge_colors_align_with_work_area_and_theme() {
        let work = work_1080p();
        assert_eq!(
            compute_tag_handle_rect(work, DockEdge::Left, 300, 52, 4),
            RectPx {
                x: 0,
                y: 300,
                width: 4,
                height: 52,
            }
        );
        assert_eq!(
            compute_tag_handle_rect(work, DockEdge::Right, 300, 52, 2),
            RectPx {
                x: 1918,
                y: 300,
                width: 2,
                height: 52,
            }
        );
        assert_eq!(
            compute_tag_handle_rect(work, DockEdge::Top, 420, 60, 6),
            RectPx {
                x: 420,
                y: 0,
                width: 60,
                height: 6,
            }
        );

        assert_eq!(note_edge_rgb(NoteColor::Yellow), (0xF5, 0xED, 0xC0));
        assert_eq!(note_edge_rgb(NoteColor::Pink), (0xF8, 0xCE, 0xDD));
        assert_eq!(note_edge_rgb(NoteColor::Mint), (0xC9, 0xEB, 0xD9));
        assert_eq!(note_edge_rgb(NoteColor::Sky), (0xCA, 0xE5, 0xFC));
        assert_eq!(note_edge_rgb(NoteColor::Lavender), (0xE1, 0xD3, 0xFC));
        assert_eq!(note_edge_rgb(NoteColor::Graphite), (0x1F, 0x21, 0x25));

        assert_eq!(note_border_rgb(NoteColor::Yellow), (0xE7, 0xDD, 0xB0));
        assert_eq!(note_border_rgb(NoteColor::Pink), (0xEC, 0xB0, 0xC6));
        assert_eq!(note_border_rgb(NoteColor::Mint), (0xA3, 0xD9, 0xBE));
        assert_eq!(note_border_rgb(NoteColor::Sky), (0xA2, 0xCF, 0xF7));
        assert_eq!(note_border_rgb(NoteColor::Lavender), (0xC6, 0xB0, 0xF5));
        assert_eq!(note_border_rgb(NoteColor::Graphite), (0x3A, 0x3D, 0x44));

        let visual = build_dock_handle_visual(
            work,
            DockEdge::Right,
            300,
            52,
            1.5,
            2.0,
            vec![note_edge_rgb(NoteColor::Mint)],
            note_border_rgb(NoteColor::Mint),
        );
        assert_eq!(visual.x, 1920 - 3);
        assert_eq!(visual.y, 300);
        assert_eq!(visual.width, 3);
        assert_eq!(visual.height, 52);
        assert_eq!(visual.corner_radius_px, 3);
        assert_eq!(visual.colors_rgb, vec![(0xC9, 0xEB, 0xD9)]);
        assert_eq!(visual.border_rgb, (0xA3, 0xD9, 0xBE));
    }

    #[test]
    fn is_docked_hidden_tracks_revealed_hidden_docked_windows_only() {
        let mgr = DockManager::new();
        let rect = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };
        mgr.register_window(
            "note-win-dock",
            "note-dock",
            1,
            Some(DockEdge::Right),
            false,
            false,
            Some(rect),
        );
        assert!(!mgr.is_docked_hidden("note-win-dock"));

        mgr.mark_revealed("note-win-dock", Some(rect), 1.0);
        assert!(!mgr.is_docked_hidden("note-win-dock"));

        {
            let mut guard = mgr.inner.lock().unwrap();
            guard.windows.get_mut("note-win-dock").unwrap().visual_state = DockVisualState::Hidden;
        }
        assert!(mgr.is_docked_hidden("note-win-dock"));
    }

    #[test]
    fn strip_hidden_position_clamps_width_and_scales_across_edges() {
        let work = work_1080p();
        let win = RectPx {
            x: 0,
            y: 200,
            width: 320,
            height: 360,
        };

        // Default 10px strip at 1.0x scale
        assert_eq!(
            compute_strip_hidden_position(win, work, DockEdge::Left, 1.0, 10.0),
            (10 - 320, 200)
        );
        assert_eq!(
            compute_strip_hidden_position(win, work, DockEdge::Right, 1.0, 10.0),
            (1920 - 10, 200)
        );
        assert_eq!(
            compute_strip_hidden_position(
                RectPx {
                    x: 400,
                    y: 0,
                    width: 320,
                    height: 360,
                },
                work,
                DockEdge::Top,
                1.0,
                10.0
            ),
            (400, 10 - 360)
        );

        // Clamping to [2, 20] and HiDPI 1.5x scaling
        assert_eq!(
            compute_strip_hidden_position(win, work, DockEdge::Right, 1.0, 0.0),
            (1920 - 2, 200)
        );
        assert_eq!(
            compute_strip_hidden_position(win, work, DockEdge::Right, 1.0, 50.0),
            (1920 - 20, 200)
        );
        assert_eq!(
            compute_strip_hidden_position(win, work, DockEdge::Right, 1.5, 10.0),
            (1920 - 15, 200)
        );
    }

    #[test]
    fn strip_trigger_zone_covers_full_window_span_with_pad_and_min_span() {
        let work = work_1080p();
        let right_win = RectPx {
            x: 1910,
            y: 200,
            width: 320,
            height: 360,
        };
        // Strip = 10px, pad = 8px => band = 18px => X in [1902, 1922], Y in [192, 568].
        assert!(is_cursor_in_strip_trigger_zone(
            1915.0,
            380.0,
            right_win,
            work,
            DockEdge::Right,
            1.0,
            10.0
        ));
        assert!(is_cursor_in_strip_trigger_zone(
            1902.0,
            192.0,
            right_win,
            work,
            DockEdge::Right,
            1.0,
            10.0
        ));
        assert!(!is_cursor_in_strip_trigger_zone(
            1901.0,
            380.0,
            right_win,
            work,
            DockEdge::Right,
            1.0,
            10.0
        ));
        assert!(!is_cursor_in_strip_trigger_zone(
            1915.0,
            569.0,
            right_win,
            work,
            DockEdge::Right,
            1.0,
            10.0
        ));

        // Collapsed 44px note expands trigger span to at least MIN_TRIGGER_SPAN_LOGICAL (80px) + 2*pad.
        let collapsed_left = RectPx {
            x: -310,
            y: 200,
            width: 320,
            height: 44,
        };
        // Center Y = 222, half_h = 80/2 + 8 = 48 => [174, 270]
        assert!(is_cursor_in_strip_trigger_zone(
            5.0,
            174.0,
            collapsed_left,
            work,
            DockEdge::Left,
            1.0,
            10.0
        ));
        assert!(is_cursor_in_strip_trigger_zone(
            5.0,
            270.0,
            collapsed_left,
            work,
            DockEdge::Left,
            1.0,
            10.0
        ));
        assert!(!is_cursor_in_strip_trigger_zone(
            5.0,
            173.0,
            collapsed_left,
            work,
            DockEdge::Left,
            1.0,
            10.0
        ));

        // Top edge covers full width along X.
        let top_win = RectPx {
            x: 400,
            y: -350,
            width: 320,
            height: 360,
        };
        assert!(is_cursor_in_strip_trigger_zone(
            560.0,
            18.0,
            top_win,
            work,
            DockEdge::Top,
            1.0,
            10.0
        ));
        assert!(!is_cursor_in_strip_trigger_zone(
            560.0,
            19.0,
            top_win,
            work,
            DockEdge::Top,
            1.0,
            10.0
        ));
    }

    #[test]
    fn dock_manager_defaults_to_strip_mode_and_payload_serializes_dock_hide_mode() {
        let default_mgr = DockManager::new();
        assert_eq!(default_mgr.hide_mode(), DockHideMode::Strip);
        assert_eq!(default_mgr.strip_width_logical(), STRIP_WIDTH_LOGICAL);

        let tag_mgr = DockManager::with_dock_settings(DockHideMode::Tag, 16.0, 6.0, 64.0);
        assert_eq!(tag_mgr.hide_mode(), DockHideMode::Tag);
        assert_eq!(tag_mgr.strip_width_logical(), 16.0);
        assert_eq!(tag_mgr.peek_strip_logical(), 6.0);
        assert_eq!(tag_mgr.handle_length_logical(), 64.0);

        let payload = tag_mgr.get_dock_state("note-win-test");
        let json = serde_json::to_value(&payload).expect("serialize dock state payload");
        assert_eq!(json["dockHideMode"], "tag");
    }

    #[test]
    fn focus_event_only_expands_hidden_window_when_cursor_is_in_trigger_zone() {
        // Passive OS focus transfer (e.g. minimizing another foreground window) must not expand.
        assert!(!should_expand_on_focus(
            DockVisualState::Hidden,
            Some(DockEdge::Right),
            false
        ));
        // Direct click on the edge strip/tag (cursor in trigger zone) expands immediately.
        assert!(should_expand_on_focus(
            DockVisualState::Hidden,
            Some(DockEdge::Right),
            true
        ));
        // Already expanded or undocked windows never trigger hidden-focus expansion.
        assert!(!should_expand_on_focus(
            DockVisualState::Expanded,
            Some(DockEdge::Right),
            true
        ));
        assert!(!should_expand_on_focus(
            DockVisualState::Hidden,
            None,
            true
        ));
    }

    #[test]
    fn topmost_heal_respects_hidden_state_fullscreen_and_interval() {
        assert!(should_attempt_topmost_heal(true, false, None));
        assert!(!should_attempt_topmost_heal(
            true,
            false,
            Some(TOPMOST_HEAL_INTERVAL_MS - 1)
        ));
        assert!(should_attempt_topmost_heal(
            true,
            false,
            Some(TOPMOST_HEAL_INTERVAL_MS)
        ));
        // Suppress topmost reassertion while a fullscreen video/game is active.
        assert!(!should_attempt_topmost_heal(true, true, None));
        assert!(!should_attempt_topmost_heal(
            true,
            true,
            Some(TOPMOST_HEAL_INTERVAL_MS * 5)
        ));
        // Non-hidden windows do not run hidden topmost healing.
        assert!(!should_attempt_topmost_heal(false, false, None));
    }

    #[test]
    fn strip_click_expands_only_when_hidden_strip_clicked_without_dragging() {
        assert!(should_expand_strip_on_click(
            DockVisualState::Hidden,
            DockHideMode::Strip,
            true,
            false,
            true
        ));
        assert!(!should_expand_strip_on_click(
            DockVisualState::Hidden,
            DockHideMode::Strip,
            true,
            true,
            true
        ));
        assert!(!should_expand_strip_on_click(
            DockVisualState::Hidden,
            DockHideMode::Strip,
            true,
            false,
            false
        ));
        assert!(!should_expand_strip_on_click(
            DockVisualState::Hidden,
            DockHideMode::Tag,
            true,
            false,
            true
        ));
        assert!(!should_expand_strip_on_click(
            DockVisualState::Expanded,
            DockHideMode::Strip,
            true,
            false,
            true
        ));
    }

    #[test]
    fn expanded_dock_stays_open_while_selection_hold_active_and_clears_on_unfocus() {
        assert!(!should_keep_expanded_dock_open(
            false, false, false, false, false, false
        ));
        assert!(should_keep_expanded_dock_open(
            false, false, false, true, false, false
        ));

        let mgr = DockManager::new();
        mgr.register_window(
            "note-win-sel",
            "note-sel",
            1,
            Some(DockEdge::Right),
            false,
            false,
            None,
        );
        mgr.notify_activity("note-win-sel", false, None, Some(true));
        {
            let guard = mgr.inner.lock().unwrap();
            let rt = guard.windows.get("note-win-sel").unwrap();
            assert!(rt.selection_hold);
            assert!(!rt.hold_open);
        }

        // Releasing selection_hold preserves any active leave timer instead of deferring hide.
        {
            let mut guard = mgr.inner.lock().unwrap();
            let rt = guard.windows.get_mut("note-win-sel").unwrap();
            rt.mouse_left_at = Some(Instant::now());
        }
        mgr.notify_activity("note-win-sel", false, None, Some(false));
        {
            let guard = mgr.inner.lock().unwrap();
            let rt = guard.windows.get("note-win-sel").unwrap();
            assert!(!rt.selection_hold);
            assert!(rt.mouse_left_at.is_some());
        }

        // Native window blur clears selection_hold without disturbing hold_open.
        mgr.notify_activity("note-win-sel", false, Some(true), Some(true));
        mgr.on_window_unfocused("note-win-sel");
        {
            let guard = mgr.inner.lock().unwrap();
            let rt = guard.windows.get("note-win-sel").unwrap();
            assert!(!rt.selection_hold);
            assert!(rt.hold_open);
        }
    }

    #[test]
    fn should_detach_dock_rejects_minimized_and_offscreen_rects_on_all_edges() {
        let work = work_1080p();
        let minimized = RectPx {
            x: -32000,
            y: -32000,
            width: 320,
            height: 360,
        };
        let offscreen_right = RectPx {
            x: 32000,
            y: 200,
            width: 320,
            height: 360,
        };
        let offscreen_bottom = RectPx {
            x: 200,
            y: 32000,
            width: 320,
            height: 360,
        };
        let offscreen_left = RectPx {
            x: -600,
            y: 200,
            width: 320,
            height: 360,
        };
        let degenerate_zero = RectPx {
            x: 500,
            y: 200,
            width: 0,
            height: 360,
        };

        for edge in [DockEdge::Left, DockEdge::Right, DockEdge::Top] {
            assert!(!should_detach_dock(minimized, work, edge, 1.0));
            assert!(!should_detach_dock(offscreen_right, work, edge, 1.0));
            assert!(!should_detach_dock(offscreen_bottom, work, edge, 1.0));
            assert!(!should_detach_dock(offscreen_left, work, edge, 1.0));
            assert!(!should_detach_dock(degenerate_zero, work, edge, 1.0));
        }

        // Valid onscreen drag on a negative-coordinate secondary monitor still detaches normally.
        let left_monitor = RectPx {
            x: -1920,
            y: 0,
            width: 1920,
            height: 1040,
        };
        let dragged_on_left_mon = RectPx {
            x: -1800,
            y: 200,
            width: 320,
            height: 360,
        };
        assert!(should_detach_dock(
            dragged_on_left_mon,
            left_monitor,
            DockEdge::Left,
            1.0
        ));
    }

    #[test]
    fn passive_os_move_never_auto_detaches_while_user_drag_detaches() {
        let work = work_1080p();
        let initial_rect = RectPx {
            x: 1600,
            y: 200,
            width: 320,
            height: 360,
        };
        let shifted_rect = RectPx {
            x: 1400,
            y: 200,
            width: 320,
            height: 360,
        };

        // Pure OS-initiated shift beyond detach threshold must not auto-detach.
        assert!(!should_auto_detach_dock(
            false,
            shifted_rect,
            work,
            DockEdge::Right,
            1.0
        ));
        // Real user drag beyond detach threshold must auto-detach.
        assert!(should_auto_detach_dock(
            true,
            shifted_rect,
            work,
            DockEdge::Right,
            1.0
        ));

        let mgr = DockManager::new();
        mgr.register_window(
            "note-win-os",
            "note-os",
            1,
            Some(DockEdge::Right),
            false,
            false,
            Some(initial_rect),
        );
        mgr.mark_revealed("note-win-os", Some(initial_rect), 1.0);
        // Clear post-reveal ignore window to simulate steady-state desktop session.
        {
            let mut guard = mgr.inner.lock().unwrap();
            guard.windows.get_mut("note-win-os").unwrap().ignore_moved_until = None;
        }

        // 1. Passive OS move (mouse_down = false) records geometry settle without user_drag_detected.
        mgr.on_window_moved_with_mouse_state("note-win-os", PhysicalPosition::new(1400, 200), false);
        {
            let guard = mgr.inner.lock().unwrap();
            let rt = &guard.windows["note-win-os"];
            assert!(rt.last_user_move_at.is_some());
            assert!(!rt.user_drag_detected);
            assert!(!should_auto_detach_dock(
                rt.user_drag_detected,
                shifted_rect,
                work,
                DockEdge::Right,
                1.0
            ));
        }

        // 2. Passive OS resize also never sets user_drag_detected.
        mgr.on_window_resized("note-win-os");
        {
            let guard = mgr.inner.lock().unwrap();
            assert!(!guard.windows["note-win-os"].user_drag_detected);
        }

        // 3. Real user drag (mouse_down = true) sets user_drag_detected and survives a trailing
        //    Moved event arriving right after button release (mouse_down = false).
        mgr.on_window_moved_with_mouse_state("note-win-os", PhysicalPosition::new(1500, 200), true);
        mgr.on_window_moved_with_mouse_state("note-win-os", PhysicalPosition::new(1400, 200), false);
        {
            let guard = mgr.inner.lock().unwrap();
            let rt = &guard.windows["note-win-os"];
            assert!(rt.user_drag_detected);
            assert!(should_auto_detach_dock(
                rt.user_drag_detected,
                shifted_rect,
                work,
                DockEdge::Right,
                1.0
            ));
        }
    }
}
