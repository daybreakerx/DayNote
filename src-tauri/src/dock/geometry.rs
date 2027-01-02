use daynote_core::{DockEdge, Note};

use super::types::{LogicalRect, RectPx};
use super::{
    DETACH_THRESHOLD_LOGICAL, HEADER_BAND_LOGICAL_HEIGHT, HOVER_LEAVE_MARGIN_LOGICAL,
    HOVER_TRIGGER_PAD_LOGICAL, MAX_PEEK_STRIP_LOGICAL, MAX_STRIP_WIDTH_LOGICAL,
    MIN_PEEK_STRIP_LOGICAL, MIN_STRIP_WIDTH_LOGICAL, MIN_TRIGGER_SPAN_LOGICAL,
    NEW_NOTE_DOCK_MARGIN_LOGICAL, NEW_NOTE_GAP_LOGICAL, NEW_NOTE_GRID_STEP_LOGICAL,
    PEEK_STRIP_LOGICAL, SNAP_THRESHOLD_LOGICAL, UNDOCK_NUDGE_LOGICAL,
};

pub(super) fn rects_overlap(a: LogicalRect, b: LogicalRect) -> bool {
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

