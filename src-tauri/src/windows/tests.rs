use std::collections::HashMap;

use daynote_core::{NoteColor, NoteStore};
use uuid::Uuid;

#[cfg(debug_assertions)]
use super::bootstrap::parse_e2e_cdp_browser_args;
use super::bootstrap::resolve_group_window_tabs;
use super::close::{mark_close_flush_acked, PendingCloseState};
use super::*;

#[test]
fn window_registry_tracks_single_group_and_transitions() {
    let registry = WindowRegistry::new();
    registry.register(
        "note-win-1".to_string(),
        WindowHost::Single("note-a".to_string()),
    );
    registry.register(
        "note-win-2".to_string(),
        WindowHost::Group("grp-1".to_string()),
    );

    assert_eq!(
        registry.host_for_label("note-win-1"),
        Some(WindowHost::Single("note-a".to_string()))
    );
    assert_eq!(
        registry.label_for_single_note("note-a").as_deref(),
        Some("note-win-1")
    );
    assert_eq!(
        registry.label_for_group("grp-1").as_deref(),
        Some("note-win-2")
    );
    assert_eq!(registry.all_entries().len(), 2);

    // Transition single -> group in place without changing label.
    registry.set_host("note-win-1", WindowHost::Group("grp-2".to_string()));
    assert_eq!(registry.label_for_single_note("note-a"), None);
    assert_eq!(
        registry.label_for_group("grp-2").as_deref(),
        Some("note-win-1")
    );

    assert_eq!(
        registry.remove("note-win-2"),
        Some(WindowHost::Group("grp-1".to_string()))
    );
    assert_eq!(registry.label_for_group("grp-1"), None);

    registry.mark_focus_on_reveal("note-win-1");
    assert!(registry.take_focus_on_reveal("note-win-1"));
    assert!(!registry.take_focus_on_reveal("note-win-1"));

    registry.mark_focus_on_reveal("note-win-1");
    registry.clear();
    assert!(registry.all_entries().is_empty());
    assert!(!registry.take_focus_on_reveal("note-win-1"));
}

#[test]
fn new_window_label_matches_note_capability_prefix() {
    let label = new_window_label();
    assert!(label.starts_with("note-win-"));
    assert!(label.starts_with("note-"));
    assert!(is_sticky_note_window_label(&label));
    assert!(is_sticky_note_window_label("note-abc"));
    assert!(!is_sticky_note_window_label(crate::note_popup::NOTE_POPUP_LABEL));
    assert!(!is_sticky_note_window_label("settings"));
}

#[test]
fn merge_preview_and_tab_summary_serialize_camel_case() {
    let preview = MergePreviewPayload {
        active: true,
        incoming_count: 3,
    };
    assert_eq!(
        serde_json::to_value(&preview).unwrap(),
        serde_json::json!({ "active": true, "incomingCount": 3 })
    );

    let tab = TabSummary {
        id: "n1".to_string(),
        title: "计划".to_string(),
        color: NoteColor::Mint,
    };
    assert_eq!(
        serde_json::to_value(&tab).unwrap(),
        serde_json::json!({ "id": "n1", "title": "计划", "color": "mint" })
    );
}

#[test]
fn resolve_group_window_tabs_falls_back_when_first_active_note_is_non_utf8() {
    let dir = std::env::temp_dir().join(format!(
        "daynote-group-gbk-fallback-{}",
        Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let store = NoteStore::new(dir.clone()).unwrap();

    let first = store
        .create_note(Some(daynote_core::CreateNoteInput {
            title: Some("first-tab".to_string()),
            content: Some("first body".to_string()),
            ..Default::default()
        }))
        .unwrap();
    let second = store
        .create_note(Some(daynote_core::CreateNoteInput {
            title: Some("second-tab".to_string()),
            content: Some("second body".to_string()),
            ..Default::default()
        }))
        .unwrap();

    let group = store
        .merge_into_group(&first.meta.id, &[second.meta.id.clone()], Some(&first.meta.id))
        .unwrap();
    assert_eq!(group.note_ids[0], first.meta.id);
    assert_eq!(group.active_note_id, first.meta.id);

    // Overwrite the first/active tab on disk with invalid UTF-8 (GBK bytes).
    std::fs::write(dir.join("first-tab.md"), [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
    store.sync_directory().unwrap();
    assert!(store.unreadable_note_ids().contains(&first.meta.id));

    let (active_note, tabs) = resolve_group_window_tabs(&store, &group).unwrap();
    assert_eq!(active_note.meta.id, second.meta.id);
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].id, second.meta.id);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn close_flush_ack_marks_matching_token_and_ignores_mismatch() {
    let mut map = HashMap::new();
    map.insert(
        "note-1".to_string(),
        PendingCloseState {
            token: 42,
            acked: false,
        },
    );
    assert!(!mark_close_flush_acked(&mut map, "note-1", 99));
    assert!(!map["note-1"].acked);
    assert!(!mark_close_flush_acked(&mut map, "note-missing", 42));
    assert!(mark_close_flush_acked(&mut map, "note-1", 42));
    assert!(map["note-1"].acked);
}

#[cfg(debug_assertions)]
#[test]
fn parse_e2e_cdp_browser_args_accepts_only_valid_numeric_ports() {
    assert_eq!(
        parse_e2e_cdp_browser_args(Some("9222")),
        Some("--remote-debugging-port=9222".to_string())
    );
    assert_eq!(
        parse_e2e_cdp_browser_args(Some(" 63213 ")),
        Some("--remote-debugging-port=63213".to_string())
    );
    assert_eq!(parse_e2e_cdp_browser_args(None), None);
    assert_eq!(parse_e2e_cdp_browser_args(Some("")), None);
    assert_eq!(parse_e2e_cdp_browser_args(Some("0")), None);
    assert_eq!(parse_e2e_cdp_browser_args(Some("70000")), None);
    assert_eq!(
        parse_e2e_cdp_browser_args(Some("9222 --disable-web-security")),
        None
    );
}
