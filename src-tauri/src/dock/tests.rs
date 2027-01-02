use super::geometry::rects_overlap;
use super::state::HiddenHealState;
use super::*;
use crate::settings::DockHideMode;
use daynote_core::{DockEdge, NoteColor};
use std::time::{Duration, Instant};
use tauri::PhysicalPosition;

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
