use daynote_core::NoteColor;

use crate::dock::RectPx;
use crate::platform;
use crate::settings::ShortcutConfig;

use super::*;

#[test]
fn preview_keeps_first_six_non_empty_trimmed_lines() {
    let content = "\n  # Title  \n\nline two\n line three \nline four\nline five\nline six\nline seven";
    assert_eq!(
        build_preview(content),
        "# Title\nline two\nline three\nline four\nline five\nline six"
    );
    assert_eq!(build_preview("   \n\n"), "");
}

#[test]
fn status_precedence_prefers_hidden_then_docked_then_desktop() {
    assert_eq!(resolve_tray_note_status(false, true), TrayNoteStatus::Hidden);
    assert_eq!(resolve_tray_note_status(false, false), TrayNoteStatus::Hidden);
    assert_eq!(resolve_tray_note_status(true, true), TrayNoteStatus::Docked);
    assert_eq!(resolve_tray_note_status(true, false), TrayNoteStatus::Desktop);
}

#[test]
fn tray_menu_height_scales_with_total_notes_and_caps_at_max() {
    assert_eq!(compute_tray_menu_height(0), TRAY_MENU_BASE_HEIGHT);
    let one = compute_tray_menu_height(1);
    let three = compute_tray_menu_height(3);
    assert!(one > TRAY_MENU_BASE_HEIGHT);
    assert!(three > one);
    assert_eq!(compute_tray_menu_height(7), TRAY_MENU_MAX_HEIGHT);
    assert_eq!(compute_tray_menu_height(20), TRAY_MENU_MAX_HEIGHT);
}

#[test]
fn tray_preview_prefers_left_side_and_flips_right_when_cramped() {
    let work = RectPx {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let tray_right = RectPx {
        x: 1600,
        y: 520,
        width: 308,
        height: 510,
    };
    let (lx, ly) = compute_tray_preview_position(
        tray_right,
        work,
        100.0,
        TRAY_PREVIEW_WIDTH,
        TRAY_PREVIEW_HEIGHT,
        1.0,
    );
    assert_eq!(lx, 1600 - 8 - TRAY_PREVIEW_WIDTH as i32);
    assert_eq!(ly, 520 + 100 - 16);

    let tray_left = RectPx {
        x: 12,
        y: 520,
        width: 308,
        height: 510,
    };
    let (rx, ry) = compute_tray_preview_position(
        tray_left,
        work,
        450.0,
        TRAY_PREVIEW_WIDTH,
        TRAY_PREVIEW_HEIGHT,
        1.0,
    );
    assert_eq!(rx, 12 + 308 + 8);
    assert!(ry + TRAY_PREVIEW_HEIGHT as i32 <= work.bottom() - 4);
}

#[test]
fn tray_menu_position_sits_above_bottom_taskbar_and_stays_in_work_area() {
    let work = RectPx {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let (x, y) = compute_tray_menu_position(
        1800.0,
        1044.0,
        32.0,
        28.0,
        work,
        TRAY_MENU_WIDTH,
        TRAY_MENU_BASE_HEIGHT,
        1.0,
    );
    assert!(x >= work.x);
    assert!(x + TRAY_MENU_WIDTH as i32 <= work.right());
    assert!(y >= work.y);
    assert!(y + TRAY_MENU_BASE_HEIGHT as i32 <= work.bottom());
    assert_eq!(y, 1040 - TRAY_MENU_BASE_HEIGHT as i32 - 4);
}

#[test]
fn tray_menu_position_clamps_for_top_taskbar_and_scaled_displays() {
    let work = RectPx {
        x: 0,
        y: 40,
        width: 1920,
        height: 1000,
    };
    let (x, y) = compute_tray_menu_position(
        1800.0,
        8.0,
        24.0,
        24.0,
        work,
        TRAY_MENU_WIDTH,
        TRAY_MENU_MAX_HEIGHT,
        1.5,
    );
    let width_px = (TRAY_MENU_WIDTH * 1.5) as i32;
    let height_px = (TRAY_MENU_MAX_HEIGHT * 1.5) as i32;
    assert!(x >= work.x);
    assert!(x + width_px <= work.right());
    assert!(y >= work.y);
    assert!(y + height_px <= work.bottom());
}

#[test]
fn tray_snapshot_serializes_camel_case_fields() {
    let snapshot = TraySnapshot {
        shortcuts: ShortcutConfig::default(),
        visible_count: 2,
        hidden_count: 1,
        has_update: true,
        update_ready: true,
        notes: vec![
            TrayNoteSummary {
                id: "note-2".to_string(),
                title: "桌面便签".to_string(),
                color: NoteColor::Mint,
                status: TrayNoteStatus::Docked,
                preview: "docked".to_string(),
                updated_at: "2026-01-02T00:00:00+00:00".to_string(),
            },
            TrayNoteSummary {
                id: "note-1".to_string(),
                title: "隐藏便签".to_string(),
                color: NoteColor::Yellow,
                status: TrayNoteStatus::Hidden,
                preview: "hello".to_string(),
                updated_at: "2026-01-01T00:00:00+00:00".to_string(),
            },
        ],
        hidden_notes: vec![HiddenNoteSummary {
            id: "note-1".to_string(),
            title: "隐藏便签".to_string(),
            color: NoteColor::Yellow,
            preview: "hello".to_string(),
            updated_at: "2026-01-01T00:00:00+00:00".to_string(),
        }],
    };
    let value = serde_json::to_value(&snapshot).expect("serialize tray snapshot");
    assert_eq!(value["visibleCount"], 2);
    assert_eq!(value["hiddenCount"], 1);
    assert_eq!(value["hasUpdate"], true);
    assert_eq!(value["updateReady"], true);
    assert_eq!(value["shortcuts"]["newNote"], "CommandOrControl+Alt+N");
    assert_eq!(value["notes"][0]["status"], "docked");
    assert_eq!(value["notes"][1]["status"], "hidden");
    assert_eq!(value["hiddenNotes"][0]["id"], "note-1");
    assert_eq!(value["hiddenNotes"][0]["color"], "yellow");
    assert_eq!(value["hiddenNotes"][0]["updatedAt"], "2026-01-01T00:00:00+00:00");
}

#[test]
fn tray_menu_state_session_and_preview_generations_invalidate_stale_previews() {
    let state = TrayMenuState::new();
    let initial_session = state.current_session_gen();
    let preview_a = state.next_preview_gen();
    assert!(state.is_session_current(initial_session));
    assert!(state.is_preview_current(preview_a));

    // Newer preview invalidates previous preview without ending menu session.
    let preview_b = state.next_preview_gen();
    assert!(state.is_session_current(initial_session));
    assert!(!state.is_preview_current(preview_a));
    assert!(state.is_preview_current(preview_b));

    // Hiding or re-showing menu bumps session generation and invalidates in-flight previews.
    let next_session = state.bump_session_gen();
    assert_ne!(next_session, initial_session);
    assert!(!state.is_session_current(initial_session));
    assert!(state.is_session_current(next_session));
    assert!(!state.is_preview_current(preview_b));
}

#[test]
fn tray_menu_state_latest_preview_respects_generations_and_clears_on_hide() {
    let state = TrayMenuState::new();
    assert!(state.latest_preview().is_none());

    let session = state.current_session_gen();
    let gen_a = state.next_preview_gen();
    let summary_a = TrayNoteSummary {
        id: "note-a".to_string(),
        title: "Note A".to_string(),
        color: NoteColor::Yellow,
        status: TrayNoteStatus::Desktop,
        preview: "alpha".to_string(),
        updated_at: "2027-01-01T00:00:00Z".to_string(),
    };
    assert!(state.set_latest_preview_if_current(session, gen_a, summary_a.clone()));
    assert_eq!(state.latest_preview().map(|s| s.id), Some("note-a".to_string()));

    // A newer preview generation rejects late writes from an earlier preview generation.
    let gen_b = state.next_preview_gen();
    assert!(!state.set_latest_preview_if_current(session, gen_a, summary_a));
    let summary_b = TrayNoteSummary {
        id: "note-b".to_string(),
        title: "Note B".to_string(),
        color: NoteColor::Mint,
        status: TrayNoteStatus::Docked,
        preview: "beta".to_string(),
        updated_at: "2027-01-02T00:00:00Z".to_string(),
    };
    assert!(state.set_latest_preview_if_current(session, gen_b, summary_b.clone()));
    assert_eq!(state.latest_preview().map(|s| s.id), Some("note-b".to_string()));

    // Clearing + bumping session prevents stale updates from re-populating latest_preview.
    state.bump_session_gen();
    state.clear_latest_preview();
    assert!(state.latest_preview().is_none());
    assert!(!state.set_latest_preview_if_current(session, gen_b, summary_b));
    assert!(state.latest_preview().is_none());
}

#[test]
fn tray_positions_with_win10_shadow_pad_keep_visual_card_edges_identical() {
    let work = RectPx {
        x: 0,
        y: 0,
        width: 1920,
        height: 1040,
    };
    let pad = platform::WIN10_POPUP_SHADOW_PAD;
    let pad_px = pad as i32;

    // Tray menu: visual card position with pad=8 matches pad=0 exactly.
    let (x0, y0) = compute_tray_menu_position_with_pad(
        1800.0,
        1044.0,
        32.0,
        28.0,
        work,
        TRAY_MENU_WIDTH,
        TRAY_MENU_BASE_HEIGHT,
        1.0,
        0.0,
    );
    let (x_pad, y_pad) = compute_tray_menu_position_with_pad(
        1800.0,
        1044.0,
        32.0,
        28.0,
        work,
        TRAY_MENU_WIDTH + 2.0 * pad,
        TRAY_MENU_BASE_HEIGHT + 2.0 * pad,
        1.0,
        pad,
    );
    assert_eq!(x_pad + pad_px, x0);
    assert_eq!(y_pad + pad_px, y0);

    // Tray preview: visual card gap (8px) and vertical alignment match pad=0 exactly.
    let tray_card = RectPx {
        x: 1600,
        y: 520,
        width: TRAY_MENU_WIDTH as i32,
        height: 510,
    };
    let tray_outer = RectPx {
        x: tray_card.x - pad_px,
        y: tray_card.y - pad_px,
        width: tray_card.width + 2 * pad_px,
        height: tray_card.height + 2 * pad_px,
    };
    let (px0, py0) = compute_tray_preview_position_with_pad(
        tray_card,
        work,
        100.0,
        TRAY_PREVIEW_WIDTH,
        TRAY_PREVIEW_HEIGHT,
        1.0,
        0.0,
    );
    let (px_pad, py_pad) = compute_tray_preview_position_with_pad(
        tray_outer,
        work,
        100.0 + pad,
        TRAY_PREVIEW_WIDTH + 2.0 * pad,
        TRAY_PREVIEW_HEIGHT + 2.0 * pad,
        1.0,
        pad,
    );
    assert_eq!(px_pad + pad_px, px0);
    assert_eq!(py_pad + pad_px, py0);

    // Right-side flip also maintains exact 8px visual gap between cards.
    let tray_left_card = RectPx {
        x: 12,
        y: 520,
        width: TRAY_MENU_WIDTH as i32,
        height: 510,
    };
    let tray_left_outer = RectPx {
        x: tray_left_card.x - pad_px,
        y: tray_left_card.y - pad_px,
        width: tray_left_card.width + 2 * pad_px,
        height: tray_left_card.height + 2 * pad_px,
    };
    let (rx0, _) = compute_tray_preview_position_with_pad(
        tray_left_card,
        work,
        100.0,
        TRAY_PREVIEW_WIDTH,
        TRAY_PREVIEW_HEIGHT,
        1.0,
        0.0,
    );
    let (rx_pad, _) = compute_tray_preview_position_with_pad(
        tray_left_outer,
        work,
        100.0 + pad,
        TRAY_PREVIEW_WIDTH + 2.0 * pad,
        TRAY_PREVIEW_HEIGHT + 2.0 * pad,
        1.0,
        pad,
    );
    assert_eq!(rx_pad + pad_px, rx0);
}
