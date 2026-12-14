use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use daynote_core::DockEdge;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewWindow};

use crate::commands::AppState;
use crate::platform;
use crate::windows::window_label_for_note;

pub const DOCK_STATE_EVENT: &str = "daynote://dock-state";

const SNAP_THRESHOLD_LOGICAL: f64 = 16.0;
const DETACH_THRESHOLD_LOGICAL: f64 = 36.0;
const PEEK_STRIP_LOGICAL: f64 = 10.0;
const HOVER_TRIGGER_PAD_LOGICAL: f64 = 8.0;
const HOVER_LEAVE_MARGIN_LOGICAL: f64 = 16.0;
const UNDOCK_NUDGE_LOGICAL: f64 = 18.0;
const MIN_TRIGGER_SPAN_LOGICAL: f64 = 80.0;

const MOVE_DEBOUNCE_MS: u64 = 320;
const HIDE_LEAVE_DELAY_MS: u64 = 380;
const TYPING_GRACE_MS: u64 = 2000;
const ANIM_STEPS: usize = 12;
const ANIM_STEP_MS: u64 = 13;
const POST_ANIM_IGNORE_MS: u64 = 200;
const POST_REVEAL_IGNORE_MS: u64 = 500;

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
    pub note_id: String,
    pub dock_edge: Option<DockEdge>,
    pub visual_state: DockVisualState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    all_monitors: &[RectPx],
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
        if !near || has_adjacent_monitor(work, edge, all_monitors) {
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
pub fn nearest_dock_edge(win: RectPx, work: RectPx, all_monitors: &[RectPx]) -> DockEdge {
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
        .filter(|(edge, _)| !has_adjacent_monitor(work, *edge, all_monitors))
        .min_by_key(|(_, dist)| *dist)
        .map(|(edge, _)| edge)
        .unwrap_or(DockEdge::Top)
}

/// Checks if the docked side of the window has been dragged far enough away from the edge to undock.
/// Measures only the docked side so resizing the opposite border does not falsely detach.
pub fn should_detach_dock(win: RectPx, work: RectPx, edge: DockEdge, scale: f64) -> bool {
    let thresh = (DETACH_THRESHOLD_LOGICAL * scale).round() as i32;
    match edge {
        DockEdge::Left => (win.x - work.x) > thresh,
        DockEdge::Right => (work.right() - win.right()) > thresh,
        DockEdge::Top => (win.y - work.y) > thresh,
    }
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

pub fn compute_hidden_position(
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
) -> (i32, i32) {
    let peek = (PEEK_STRIP_LOGICAL * scale).round().max(6.0) as i32;
    let (exp_x, exp_y) = compute_expanded_position(win, work, edge);
    match edge {
        DockEdge::Left => (work.x - win.width + peek, exp_y),
        DockEdge::Right => (work.right() - peek, exp_y),
        DockEdge::Top => (exp_x, work.y - win.height + peek),
    }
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

pub fn is_cursor_in_trigger_zone(
    cx: f64,
    cy: f64,
    win: RectPx,
    work: RectPx,
    edge: DockEdge,
    scale: f64,
) -> bool {
    let strip = (PEEK_STRIP_LOGICAL + HOVER_TRIGGER_PAD_LOGICAL) * scale;
    let min_span = MIN_TRIGGER_SPAN_LOGICAL * scale;
    match edge {
        DockEdge::Left => {
            let span_h = (win.height as f64).max(min_span);
            let top = win.y as f64 - 4.0 * scale;
            let bottom = win.y as f64 + span_h + 4.0 * scale;
            cx >= work.x as f64 - 4.0 * scale
                && cx <= work.x as f64 + strip
                && cy >= top
                && cy <= bottom
        }
        DockEdge::Right => {
            let span_h = (win.height as f64).max(min_span);
            let top = win.y as f64 - 4.0 * scale;
            let bottom = win.y as f64 + span_h + 4.0 * scale;
            cx >= work.right() as f64 - strip
                && cx <= work.right() as f64 + 4.0 * scale
                && cy >= top
                && cy <= bottom
        }
        DockEdge::Top => {
            let span_w = (win.width as f64).max(min_span);
            let left = win.x as f64 - 4.0 * scale;
            let right = win.x as f64 + span_w + 4.0 * scale;
            cy >= work.y as f64 - 4.0 * scale
                && cy <= work.y as f64 + strip
                && cx >= left
                && cx <= right
        }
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
struct NoteWindowRuntime {
    dock_edge: Option<DockEdge>,
    visual_state: DockVisualState,
    pinned: bool,
    collapsed: bool,
    effective_topmost: bool,
    revealed: bool,
    last_known_rect: Option<RectPx>,
    animating: bool,
    anim_gen: u64,
    ignore_moved_until: Option<Instant>,
    last_user_move_at: Option<Instant>,
    mouse_left_at: Option<Instant>,
    last_typing_at: Option<Instant>,
    hold_open: bool,
}

#[derive(Default)]
struct DockInner {
    windows: HashMap<String, NoteWindowRuntime>,
}

#[derive(Clone, Default)]
pub struct DockManager {
    inner: Arc<Mutex<DockInner>>,
}

impl DockManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_window(
        &self,
        note_id: &str,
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
                note_id.to_string(),
                NoteWindowRuntime {
                    dock_edge,
                    visual_state,
                    pinned,
                    collapsed,
                    effective_topmost: pinned || dock_edge.is_some(),
                    revealed: false,
                    last_known_rect: initial_rect,
                    animating: false,
                    anim_gen: 0,
                    ignore_moved_until: Some(Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS)),
                    last_user_move_at: None,
                    mouse_left_at: None,
                    last_typing_at: None,
                    hold_open: false,
                },
            );
        }
    }

    pub fn is_revealed(&self, note_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(note_id).map(|rt| rt.revealed))
            .unwrap_or(false)
    }

    /// Marks the window as revealed (idempotent). Returns `true` on the first transition
    /// from hidden-during-boot to visible, seeding `last_known_rect` and resetting grace timers.
    pub fn mark_revealed(&self, note_id: &str, rect: Option<RectPx>) -> bool {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(note_id) {
                let first_time = !rt.revealed;
                rt.revealed = true;
                if let Some(r) = rect {
                    rt.last_known_rect = Some(r);
                }
                if first_time {
                    rt.ignore_moved_until =
                        Some(Instant::now() + Duration::from_millis(POST_REVEAL_IGNORE_MS));
                    rt.last_user_move_at = None;
                    rt.mouse_left_at = None;
                }
                return first_time;
            }
        }
        false
    }

    pub fn set_last_known_rect(&self, note_id: &str, rect: RectPx) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(note_id) {
                rt.last_known_rect = Some(rect);
            }
        }
    }

    pub fn unregister_window(&self, note_id: &str) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.windows.remove(note_id);
        }
    }

    /// Updates `always_on_top` only when the effective topmost flag actually changed,
    /// avoiding redundant `SetWindowPos(HWND_TOPMOST / HWND_NOTOPMOST)` calls on Windows.
    fn sync_effective_topmost(&self, note_id: &str, win: &WebviewWindow, desired: bool) {
        let should_apply = self
            .inner
            .lock()
            .ok()
            .and_then(|mut guard| {
                let rt = guard.windows.get_mut(note_id)?;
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
        }
    }

    pub fn update_flags(
        &self,
        app: &AppHandle,
        note_id: &str,
        pinned: Option<bool>,
        collapsed: Option<bool>,
    ) {
        let desired_topmost = if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(note_id) {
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
            let label = window_label_for_note(note_id);
            if let Some(win) = app.get_webview_window(&label) {
                self.sync_effective_topmost(note_id, &win, topmost);
            }
        }
    }

    pub fn notify_activity(&self, note_id: &str, typing: bool, hold_open: Option<bool>) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(note_id) {
                if typing {
                    rt.last_typing_at = Some(Instant::now());
                }
                if let Some(hold) = hold_open {
                    rt.hold_open = hold;
                }
                rt.mouse_left_at = None;
            }
        }
    }

    pub fn on_window_moved_or_resized(&self, note_id: &str) {
        let now = Instant::now();
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get_mut(note_id) {
                if !rt.revealed || rt.animating {
                    return;
                }
                if let Some(until) = rt.ignore_moved_until {
                    if now < until {
                        return;
                    }
                }
                if rt.visual_state == DockVisualState::Hidden {
                    return;
                }
                rt.last_user_move_at = Some(now);
            }
        }
    }

    pub fn get_dock_state(&self, note_id: &str) -> DockStatePayload {
        if let Ok(guard) = self.inner.lock() {
            if let Some(rt) = guard.windows.get(note_id) {
                return DockStatePayload {
                    note_id: note_id.to_string(),
                    dock_edge: rt.dock_edge,
                    visual_state: rt.visual_state,
                };
            }
        }
        DockStatePayload {
            note_id: note_id.to_string(),
            dock_edge: None,
            visual_state: DockVisualState::Normal,
        }
    }

    /// Manually sets or clears the dock edge for a note window.
    pub fn set_dock_edge(
        &self,
        app: &AppHandle,
        note_id: &str,
        target_edge: Option<DockEdge>,
    ) -> Result<(), String> {
        let label = window_label_for_note(note_id);
        let Some(win) = app.get_webview_window(&label) else {
            return Ok(());
        };
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
            return Ok(());
        };

        let (prev_edge, pinned) = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(note_id).map(|rt| (rt.dock_edge, rt.pinned)))
            .unwrap_or((None, false));

        match target_edge {
            Some(edge) => {
                let (exp_x, exp_y) = compute_expanded_position(win_rect, work_rect, edge);
                self.sync_effective_topmost(note_id, &win, true);

                persist_geometry_and_dock(app, note_id, exp_x, exp_y, win_rect, scale, Some(edge));
                self.animate_to(app, note_id, exp_x, exp_y, Some(edge), DockVisualState::Expanded);
            }
            None => {
                let (target_x, target_y) = if let Some(edge) = prev_edge {
                    compute_undocked_position(win_rect, work_rect, edge, scale)
                } else {
                    (win_rect.x, win_rect.y)
                };

                self.sync_effective_topmost(note_id, &win, pinned);

                persist_geometry_and_dock(app, note_id, target_x, target_y, win_rect, scale, None);
                self.animate_to(app, note_id, target_x, target_y, None, DockVisualState::Normal);
            }
        }
        Ok(())
    }

    /// Toggles docking: if already docked, undocks; otherwise snaps to the nearest outer Left/Right/Top edge.
    pub fn toggle_dock(&self, app: &AppHandle, note_id: &str) -> Result<Option<DockEdge>, String> {
        let current_edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(note_id).and_then(|rt| rt.dock_edge));

        if current_edge.is_some() {
            self.set_dock_edge(app, note_id, None)?;
            return Ok(None);
        }

        let label = window_label_for_note(note_id);
        let all_monitors = read_all_monitor_work_areas(app);
        let edge = if let Some(win) = app.get_webview_window(&label) {
            if let Some((win_rect, work_rect, _)) = read_window_and_work_area(&win) {
                nearest_dock_edge(win_rect, work_rect, &all_monitors)
            } else {
                DockEdge::Right
            }
        } else {
            DockEdge::Right
        };

        self.set_dock_edge(app, note_id, Some(edge))?;
        Ok(Some(edge))
    }

    /// Immediately hides a docked note (e.g. triggered by Esc key).
    pub fn hide_docked_now(&self, app: &AppHandle, note_id: &str) {
        let edge = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.windows.get(note_id).and_then(|rt| rt.dock_edge));
        let Some(edge) = edge else {
            return;
        };
        let label = window_label_for_note(note_id);
        let Some(win) = app.get_webview_window(&label) else {
            return;
        };
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
            return;
        };
        let (hx, hy) = compute_hidden_position(win_rect, work_rect, edge, scale);
        self.animate_to(app, note_id, hx, hy, Some(edge), DockVisualState::Hidden);
    }

    /// Expands all currently hidden docked notes (e.g. when user clicks "Show All Notes" in tray).
    pub fn expand_all_docked(&self, app: &AppHandle) {
        let targets: Vec<(String, DockEdge)> = self
            .inner
            .lock()
            .ok()
            .map(|g| {
                g.windows
                    .iter()
                    .filter_map(|(id, rt)| {
                        if rt.visual_state == DockVisualState::Hidden {
                            rt.dock_edge.map(|e| (id.clone(), e))
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        for (note_id, edge) in targets {
            let label = window_label_for_note(&note_id);
            if let Some(win) = app.get_webview_window(&label) {
                if let Some((win_rect, work_rect, _)) = read_window_and_work_area(&win) {
                    let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
                    self.animate_to(app, &note_id, ex, ey, Some(edge), DockVisualState::Expanded);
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
        note_id: &str,
        target_x: i32,
        target_y: i32,
        dock_edge: Option<DockEdge>,
        target_state: DockVisualState,
    ) {
        let label = window_label_for_note(note_id);
        let Some(win) = app.get_webview_window(&label) else {
            return;
        };
        let Ok(start_pos) = win.outer_position() else {
            return;
        };

        let my_gen = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let Some(rt) = guard.windows.get_mut(note_id) else {
                return;
            };
            rt.anim_gen = rt.anim_gen.wrapping_add(1);
            rt.animating = true;
            rt.visual_state = target_state;
            rt.dock_edge = dock_edge;
            rt.last_user_move_at = None;
            rt.mouse_left_at = None;
            rt.anim_gen
        };

        let _ = app.emit_to(
            &label,
            DOCK_STATE_EVENT,
            DockStatePayload {
                note_id: note_id.to_string(),
                dock_edge,
                visual_state: target_state,
            },
        );

        let inner = Arc::clone(&self.inner);
        let note_id_owned = note_id.to_string();
        let sx = start_pos.x as f64;
        let sy = start_pos.y as f64;
        let dx = target_x as f64 - sx;
        let dy = target_y as f64 - sy;

        thread::spawn(move || {
            if dx.abs() < 1.0 && dy.abs() < 1.0 {
                let _ = win.set_position(PhysicalPosition::new(target_x, target_y));
            } else {
                for step in 1..=ANIM_STEPS {
                    let still_current = inner
                        .lock()
                        .ok()
                        .and_then(|g| g.windows.get(&note_id_owned).map(|rt| rt.anim_gen == my_gen))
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
                    thread::sleep(Duration::from_millis(ANIM_STEP_MS));
                }
            }

            let final_rect = read_window_rect(&win);
            if let Ok(mut guard) = inner.lock() {
                if let Some(rt) = guard.windows.get_mut(&note_id_owned) {
                    if rt.anim_gen == my_gen {
                        rt.animating = false;
                        rt.last_user_move_at = None;
                        if let Some(r) = final_rect {
                            rt.last_known_rect = Some(r);
                        }
                        rt.ignore_moved_until =
                            Some(Instant::now() + Duration::from_millis(POST_ANIM_IGNORE_MS));
                    }
                }
            }
        });
    }

    /// Starts the single background coordinator thread handling debounced geometry saves,
    /// edge auto-dock/auto-detach, and cursor-proximity hover slide-out/slide-in.
    pub fn start_coordinator(&self, app: AppHandle) {
        let manager = self.clone();
        thread::spawn(move || loop {
            let (has_active_work, snapshot) = match manager.inner.lock() {
                Ok(guard) => {
                    let active = guard.windows.values().any(|rt| {
                        rt.revealed && (rt.dock_edge.is_some() || rt.last_user_move_at.is_some())
                    });
                    let snap: Vec<(String, NoteWindowRuntime)> = guard
                        .windows
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    (active, snap)
                }
                Err(_) => break,
            };

            if !has_active_work {
                thread::sleep(Duration::from_millis(200));
                continue;
            }

            let mouse_down = platform::is_primary_mouse_down();
            let now = Instant::now();
            let cursor = app.cursor_position().ok();

            for (note_id, rt) in snapshot {
                if rt.animating || !rt.revealed {
                    continue;
                }
                let label = window_label_for_note(&note_id);
                let Some(win) = app.get_webview_window(&label) else {
                    continue;
                };
                if win.is_minimized().unwrap_or(false) {
                    continue;
                }

                // 1. Handle debounced post-move / post-resize geometry save & auto-snap/detach
                if !mouse_down && rt.visual_state != DockVisualState::Hidden {
                    if let Some(moved_at) = rt.last_user_move_at {
                        if now.duration_since(moved_at) >= Duration::from_millis(MOVE_DEBOUNCE_MS) {
                            let claimed = manager
                                .inner
                                .lock()
                                .ok()
                                .map(|mut guard| {
                                    if let Some(entry) = guard.windows.get_mut(&note_id) {
                                        if entry.last_user_move_at == Some(moved_at)
                                            && entry.revealed
                                            && !entry.animating
                                            && entry.visual_state != DockVisualState::Hidden
                                        {
                                            entry.last_user_move_at = None;
                                            return true;
                                        }
                                    }
                                    false
                                })
                                .unwrap_or(false);
                            if claimed {
                                manager.handle_settled_geometry(&app, &win, &note_id, &rt);
                                continue;
                            }
                        }
                    }
                }

                // 2. Handle hover slide-out / leave auto-hide for docked windows
                let Some(edge) = rt.dock_edge else {
                    continue;
                };
                let Some(cursor_pos) = cursor else {
                    continue;
                };
                let Some((win_rect, work_rect, scale)) = read_window_and_work_area(&win) else {
                    continue;
                };

                match rt.visual_state {
                    DockVisualState::Hidden => {
                        if !mouse_down
                            && is_cursor_in_trigger_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                work_rect,
                                edge,
                                scale,
                            )
                        {
                            let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
                            manager.animate_to(
                                &app,
                                &note_id,
                                ex,
                                ey,
                                Some(edge),
                                DockVisualState::Expanded,
                            );
                        }
                    }
                    DockVisualState::Expanded => {
                        let typing_recently = rt
                            .last_typing_at
                            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(TYPING_GRACE_MS));
                        let keep_open = mouse_down
                            || rt.hold_open
                            || typing_recently
                            || is_cursor_in_keep_open_zone(
                                cursor_pos.x,
                                cursor_pos.y,
                                win_rect,
                                scale,
                            );

                        if keep_open {
                            if rt.mouse_left_at.is_some() {
                                if let Ok(mut guard) = manager.inner.lock() {
                                    if let Some(entry) = guard.windows.get_mut(&note_id) {
                                        entry.mouse_left_at = None;
                                    }
                                }
                            }
                        } else {
                            let left_at = match rt.mouse_left_at {
                                Some(t) => t,
                                None => {
                                    if let Ok(mut guard) = manager.inner.lock() {
                                        if let Some(entry) = guard.windows.get_mut(&note_id) {
                                            entry.mouse_left_at = Some(now);
                                        }
                                    }
                                    now
                                }
                            };
                            if now.duration_since(left_at) >= Duration::from_millis(HIDE_LEAVE_DELAY_MS) {
                                let (hx, hy) =
                                    compute_hidden_position(win_rect, work_rect, edge, scale);
                                manager.animate_to(
                                    &app,
                                    &note_id,
                                    hx,
                                    hy,
                                    Some(edge),
                                    DockVisualState::Hidden,
                                );
                            }
                        }
                    }
                    DockVisualState::Normal => {}
                }
            }

            thread::sleep(Duration::from_millis(50));
        });
    }

    fn handle_settled_geometry(
        &self,
        app: &AppHandle,
        win: &WebviewWindow,
        note_id: &str,
        rt: &NoteWindowRuntime,
    ) {
        let Some((win_rect, work_rect, scale)) = read_window_and_work_area(win) else {
            return;
        };
        let all_monitors = read_all_monitor_work_areas(app);
        let label = window_label_for_note(note_id);

        if let Some(edge) = rt.dock_edge {
            if should_detach_dock(win_rect, work_rect, edge, scale) {
                // User dragged the docked window away from the screen edge -> auto-undock.
                let latest_pinned = if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(note_id) {
                        entry.dock_edge = None;
                        entry.visual_state = DockVisualState::Normal;
                        entry.mouse_left_at = None;
                        entry.last_known_rect = Some(win_rect);
                        entry.pinned
                    } else {
                        rt.pinned
                    }
                } else {
                    rt.pinned
                };
                self.sync_effective_topmost(note_id, win, latest_pinned);
                persist_geometry_and_dock(
                    app,
                    note_id,
                    win_rect.x,
                    win_rect.y,
                    win_rect,
                    scale,
                    None,
                );
                let _ = app.emit_to(
                    &label,
                    DOCK_STATE_EVENT,
                    DockStatePayload {
                        note_id: note_id.to_string(),
                        dock_edge: None,
                        visual_state: DockVisualState::Normal,
                    },
                );
            } else {
                // Still docked: align flush to edge and persist expanded geometry.
                let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
                if (ex - win_rect.x).abs() > 1 || (ey - win_rect.y).abs() > 1 {
                    self.animate_to(app, note_id, ex, ey, Some(edge), DockVisualState::Expanded);
                } else if let Ok(mut guard) = self.inner.lock() {
                    if let Some(entry) = guard.windows.get_mut(note_id) {
                        entry.last_known_rect = Some(win_rect);
                    }
                }
                persist_geometry_and_dock(
                    app,
                    note_id,
                    ex,
                    ey,
                    win_rect,
                    scale,
                    Some(edge),
                );
            }
        } else if let Some(edge) = is_user_drag_move(rt.last_known_rect, win_rect)
            .then(|| detect_snap_edge(win_rect, work_rect, &all_monitors, scale))
            .flatten()
        {
            // User dragged a normal window to an outer screen edge -> auto-dock.
            let (ex, ey) = compute_expanded_position(win_rect, work_rect, edge);
            self.sync_effective_topmost(note_id, win, true);
            persist_geometry_and_dock(app, note_id, ex, ey, win_rect, scale, Some(edge));
            self.animate_to(app, note_id, ex, ey, Some(edge), DockVisualState::Expanded);
        } else {
            // Normal window move/resize -> persist logical geometry and update baseline rect.
            if let Ok(mut guard) = self.inner.lock() {
                if let Some(entry) = guard.windows.get_mut(note_id) {
                    entry.last_known_rect = Some(win_rect);
                }
            }
            persist_normal_geometry(app, note_id, win_rect, scale, rt.collapsed);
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

pub fn read_all_monitor_work_areas(app: &AppHandle) -> Vec<RectPx> {
    app.available_monitors()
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
        .collect()
}

fn persist_normal_geometry(
    app: &AppHandle,
    note_id: &str,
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

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        let _ = store.update_geometry(note_id, lx, ly, lw, lh);
    };
}

fn persist_geometry_and_dock(
    app: &AppHandle,
    note_id: &str,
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
        .and_then(|g| g.windows.get(note_id).map(|rt| rt.collapsed))
        .unwrap_or(false);

    let lx = (phys_x as f64 / scale).round();
    let ly = (phys_y as f64 / scale).round();
    let lw = (win_rect.width as f64 / scale).round().max(240.0);
    let lh = if collapsed {
        None
    } else {
        Some((win_rect.height as f64 / scale).round().max(180.0))
    };

    let state = app.state::<AppState>();
    if let Ok(store) = state.store.lock() {
        let _ = store.update_geometry(note_id, lx, ly, lw, lh);
        let _ = store.set_dock_edge(note_id, dock_edge);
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
        assert_eq!(detect_snap_edge(seam_win, left_mon, &both, 1.0), None);
        assert_eq!(nearest_dock_edge(seam_win, left_mon, &both), DockEdge::Top);

        let left_win = RectPx {
            x: 10,
            y: 200,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(left_win, left_mon, &both, 1.0),
            Some(DockEdge::Left)
        );

        let top_win = RectPx {
            x: 500,
            y: 8,
            width: 320,
            height: 360,
        };
        assert_eq!(
            detect_snap_edge(top_win, left_mon, &both, 1.0),
            Some(DockEdge::Top)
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
        assert_eq!(detect_snap_edge(minimized, work, &[work], 1.0), None);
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
        mgr.register_window("note-a", Some(DockEdge::Right), false, false, Some(rect_a));
        mgr.register_window("note-b", None, false, false, Some(rect_b));

        assert!(!mgr.is_revealed("note-a"));
        mgr.on_window_moved_or_resized("note-b");
        {
            let guard = mgr.inner.lock().unwrap();
            assert!(guard.windows["note-b"].last_user_move_at.is_none());
        }

        // First mark_revealed returns true, second is idempotent false
        assert!(mgr.mark_revealed("note-a", Some(rect_a)));
        assert!(!mgr.mark_revealed("note-a", Some(rect_a)));
        assert!(mgr.is_revealed("note-a"));
        assert!(!mgr.is_revealed("note-b"));

        let state_b = mgr.get_dock_state("note-b");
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
        assert_eq!(hx, -465);
        assert_eq!(hy, 200);

        let (rx, ry) = compute_hidden_position(win, work, DockEdge::Right, 1.5);
        assert_eq!(rx, 1920 - 15);
        assert_eq!(ry, 200);
    }

    #[test]
    fn trigger_zone_respects_min_span_for_collapsed_notes() {
        let work = work_1080p();
        let collapsed_win = RectPx {
            x: 1910,
            y: 300,
            width: 320,
            height: 44,
        };
        assert!(is_cursor_in_trigger_zone(
            1918.0,
            365.0,
            collapsed_win,
            work,
            DockEdge::Right,
            1.0
        ));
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
}
