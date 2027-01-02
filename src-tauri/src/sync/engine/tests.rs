mod rev_conflict_dirty_guard_tests {
    use std::collections::{HashMap, HashSet};

    use daynote_core::{content_hash, CreateNoteInput, NoteColor, NoteStore};

    use crate::sync::state::{SyncStateFile, SyncedNoteEntry};

    use super::super::conflict::{
        apply_push_conflicts_with_store, should_defer_rev_conflict_overwrite,
    };
    use super::super::protocol::*;
    use super::super::pull::*;

    #[test]
    fn defers_rev_conflict_overwrite_when_note_is_dirty_in_initial_or_live_set() {
        let mut initial = HashSet::new();
        let mut live = HashSet::new();

        assert!(!should_defer_rev_conflict_overwrite("note-1", &initial, &live));

        initial.insert("note-1".to_string());
        assert!(should_defer_rev_conflict_overwrite("note-1", &initial, &live));
        assert!(!should_defer_rev_conflict_overwrite("note-2", &initial, &live));

        initial.clear();
        live.insert("note-2".to_string());
        assert!(!should_defer_rev_conflict_overwrite("note-1", &initial, &live));
        assert!(should_defer_rev_conflict_overwrite("note-2", &initial, &live));
    }

    #[test]
    fn unbound_collision_decision_handles_empty_nonempty_dirty_and_same_content() {
        let remote_hash = content_hash("Hello cloud");
        let empty_dirty = HashSet::new();

        // First merge + empty local content -> merge directly without local copy
        assert_eq!(
            decide_unbound_collision_action("n1", Some("   \n\t "), &remote_hash, true, &empty_dirty),
            UnboundCollisionAction::MergeEmptyFirstSync
        );
        // Non-first merge + empty local content -> preserve local copy
        assert_eq!(
            decide_unbound_collision_action("n1", Some(""), &remote_hash, false, &empty_dirty),
            UnboundCollisionAction::PreserveLocalCopy
        );
        // Non-empty local content (or frontmatter) -> preserve local copy even on first merge
        assert_eq!(
            decide_unbound_collision_action("n1", Some("local text"), &remote_hash, true, &empty_dirty),
            UnboundCollisionAction::PreserveLocalCopy
        );
        assert_eq!(
            decide_unbound_collision_action(
                "n1",
                Some("---\ntags: [work]\n---\n"),
                &remote_hash,
                true,
                &empty_dirty
            ),
            UnboundCollisionAction::PreserveLocalCopy
        );
        // Same content -> bind directly
        assert_eq!(
            decide_unbound_collision_action("n1", Some("Hello cloud"), &remote_hash, true, &empty_dirty),
            UnboundCollisionAction::BindSameContent
        );
        // Actively being edited (dirty) -> defer even if on-disk content is still empty
        let dirty = HashSet::from(["n1".to_string()]);
        assert_eq!(
            decide_unbound_collision_action("n1", Some(""), &remote_hash, true, &dirty),
            UnboundCollisionAction::DeferDirty
        );
    }

    #[test]
    fn find_unbound_same_title_skips_already_bound_notes_and_merges_empty_note() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-first-merge-empty-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let empty_local = store
            .create_note(Some(CreateNoteInput {
                title: Some("new note 1".to_string()),
                content: Some("   ".to_string()),
                ..Default::default()
            }))
            .unwrap();
        let bound_local = store
            .create_note(Some(CreateNoteInput {
                title: Some("Bound Note".to_string()),
                content: Some("".to_string()),
                ..Default::default()
            }))
            .unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.notes.insert(
            bound_local.meta.id.clone(),
            SyncedNoteEntry {
                remote_id: "remote-existing".to_string(),
                last_synced_file_id: None,
                last_synced_title: "Bound Note".to_string(),
                last_synced_hash: content_hash(""),
                last_synced_color: "cream".to_string(),
                last_synced_local_color: None,
                last_synced_starred: false,
                last_synced_mcp_visible: true,
                last_synced_rev: 1,
            },
        );

        let records = store.list_records().unwrap();
        // Already-bound note must never be matched as an unbound collision candidate
        assert!(find_unbound_same_title_record(&records, "bound note", &sync_state).is_none());

        // Unbound empty note matches case-insensitively and merges cleanly without creating a copy
        let candidate =
            find_unbound_same_title_record(&records, "New Note 1", &sync_state).unwrap();
        assert_eq!(candidate.meta.id, empty_local.meta.id);

        let remote = PulledNote {
            id: "remote-1".to_string(),
            title: "New Note 1".to_string(),
            content: "Cloud body".to_string(),
            content_hash: content_hash("Cloud body"),
            color: "sky".to_string(),
            starred: true,
            mcp_visible: false,
            rev: 3,
            sync_seq: 10,
            deleted_at: None,
            asset_refs: Vec::new(),
        };
        let mut remote_to_local = HashMap::new();
        let updated = merge_empty_unbound_local_note(
            &store,
            candidate,
            &remote,
            &remote.content,
            &mut sync_state,
            &mut remote_to_local,
        )
        .unwrap();

        assert_eq!(updated.meta.title, "New Note 1");
        assert_eq!(updated.content, "Cloud body");
        assert!(updated.meta.starred);
        assert!(!updated.meta.mcp_visible);
        assert_eq!(
            remote_to_local.get("remote-1").map(String::as_str),
            Some(empty_local.meta.id.as_str())
        );
        assert!(sync_state.notes.contains_key(&empty_local.meta.id));
        // Still only 2 notes in store — no "(本机副本)" created
        assert_eq!(store.list_records().unwrap().len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_cursor_tracker_handles_normal_concurrent_multichunk_and_legacy_server() {
        // 1. Normal: no concurrent write (prevCursor == last_cursor) -> advance, no followup pull
        let mut tracker = PushCursorTracker::new(10, false);
        tracker.on_chunk_response(Some(10), 11);
        assert_eq!(tracker.last_cursor, 11);
        assert!(!tracker.cursor_advance_blocked);
        assert!(!tracker.needs_followup_pull);

        // 2. Concurrent write interleaved (prevCursor > last_cursor) -> do NOT skip, trigger followup pull
        let mut tracker = PushCursorTracker::new(10, false);
        tracker.on_chunk_response(Some(12), 13);
        assert_eq!(tracker.last_cursor, 10);
        assert!(tracker.cursor_advance_blocked);
        assert!(tracker.needs_followup_pull);

        // 3. Multi-chunk: chunk 1 clean, chunk 2 interleaved, chunk 3 stays blocked
        let mut tracker = PushCursorTracker::new(10, false);
        tracker.on_chunk_response(Some(10), 11);
        assert_eq!(tracker.last_cursor, 11);
        assert!(!tracker.needs_followup_pull);
        tracker.on_chunk_response(Some(13), 14);
        assert_eq!(tracker.last_cursor, 11);
        assert!(tracker.cursor_advance_blocked);
        assert!(tracker.needs_followup_pull);
        tracker.on_chunk_response(Some(14), 15);
        assert_eq!(tracker.last_cursor, 11);
        assert!(tracker.needs_followup_pull);

        // 4. Legacy server omitting prevCursor (None) -> do NOT skip, single followup pull needed
        let mut tracker = PushCursorTracker::new(10, false);
        tracker.on_chunk_response(None, 11);
        assert_eq!(tracker.last_cursor, 10);
        assert!(tracker.cursor_advance_blocked);
        assert!(tracker.needs_followup_pull);
    }

    #[test]
    fn oversized_note_warning_and_dual_dimension_push_chunking() {
        let oversized = "a".repeat(300 * 1024);
        let warning = check_note_size_limit("n-big", "Huge Note", &oversized);
        assert!(warning.is_some());
        let w = warning.unwrap();
        assert_eq!(w.note_id.as_deref(), Some("n-big"));
        assert_eq!(w.title, "Huge Note");

        let normal = "hello world";
        assert!(check_note_size_limit("n-1", "Normal 1", normal).is_none());
        assert!(check_note_size_limit("n-2", "Normal 2", normal).is_none());

        // Dual-dimension chunking: 20 x 200 KiB notes (~4 MiB) must split into >1 chunk despite <100 ops
        let payload = "x".repeat(200 * 1024);
        let ops: Vec<PushOperation> = (0..20)
            .map(|i| PushOperation::Upsert {
                local_id: format!("l-{i}"),
                remote_id: None,
                base_rev: None,
                title: format!("Note {i}"),
                content: payload.clone(),
                content_hash: content_hash(&payload),
                color: "yellow".to_string(),
                starred: false,
                mcp_visible: true,
                asset_hints: None,
            })
            .collect();
        let chunks = chunk_push_operations(ops, MAX_PUSH_BATCH_OPS, MAX_PUSH_BATCH_BYTES);
        assert!(
            chunks.len() >= 2,
            "expected byte-bounded split into >=2 chunks, got {}",
            chunks.len()
        );
        let total_ops: usize = chunks.iter().map(Vec::len).sum();
        assert_eq!(total_ops, 20);

        // Verify PushResponse deserializes optional prevCursor and rejected items
        let json = r#"{
            "applied": [],
            "conflicts": [],
            "rejected": [{"localId": "l-big", "reason": "NOTE_TOO_LARGE", "message": "too big"}],
            "prevCursor": 5,
            "nextCursor": 5
        }"#;
        let parsed: PushResponse = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.prev_cursor, Some(5));
        assert_eq!(parsed.rejected.len(), 1);
        let rw = format_rejected_warning(&parsed.rejected[0], "Huge Note".to_string());
        assert_eq!(rw.title, "Huge Note");
        assert_eq!(rw.reason, "too big");
    }

    #[test]
    fn pull_isolates_poison_pill_dot_env_title_and_applies_valid_note() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-pull-poison-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let poison = PulledNote {
            id: "remote-env".to_string(),
            title: ".env".to_string(),
            content: "SECRET=1".to_string(),
            content_hash: content_hash("SECRET=1"),
            color: "yellow".to_string(),
            starred: false,
            mcp_visible: true,
            rev: 1,
            sync_seq: 1,
            deleted_at: None,
            asset_refs: Vec::new(),
        };
        let valid = PulledNote {
            id: "remote-ok".to_string(),
            title: "Valid Cloud Note".to_string(),
            content: "Safe body".to_string(),
            content_hash: content_hash("Safe body"),
            color: "mint".to_string(),
            starred: true,
            mcp_visible: true,
            rev: 2,
            sync_seq: 2,
            deleted_at: None,
            asset_refs: Vec::new(),
        };

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        let mut remote_to_local = HashMap::new();
        let mut conflicts = Vec::new();
        let mut ui_events = Vec::new();
        let mut labels_to_close = Vec::new();
        let mut tabs_to_refresh = HashSet::new();
        let mut deferred = false;
        let empty_dirty = HashSet::new();
        let mut warnings = Vec::new();

        let mut records_snapshot = store.list_records().unwrap_or_default();
        for remote in [&poison, &valid] {
            if let Err(err) = apply_single_pulled_note(
                &store,
                None,
                remote,
                &remote.content,
                false,
                &empty_dirty,
                &mut records_snapshot,
                &mut sync_state,
                &mut remote_to_local,
                &mut conflicts,
                &mut ui_events,
                &mut labels_to_close,
                &mut tabs_to_refresh,
                &mut deferred,
            ) {
                warnings.push(SyncWarningItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    note_id: Some(remote.id.clone()),
                    title: remote.title.clone(),
                    reason: err,
                    source: SyncWarningSource::Pull,
                    created_at: chrono::Utc::now().to_rfc3339(),
                });
            }
        }

        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].title, ".env");
        let notes = store.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].meta.title, "Valid Cloud Note");
        assert_eq!(notes[0].content, "Safe body");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_rev_conflict_remote_deleted_detaches_without_conflict_copy() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-l1-rev-conflict-del-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let local = store
            .create_note(Some(CreateNoteInput {
                title: Some("Local Edited".to_string()),
                content: Some("Important local edits".to_string()),
                color: Some(NoteColor::Sky),
                ..Default::default()
            }))
            .unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.notes.insert(
            local.meta.id.clone(),
            SyncedNoteEntry {
                remote_id: "remote-1".to_string(),
                last_synced_file_id: None,
                last_synced_title: "Local Edited".to_string(),
                last_synced_hash: content_hash("Old body"),
                last_synced_color: "sky".to_string(),
                last_synced_local_color: None,
                last_synced_starred: false,
                last_synced_mcp_visible: true,
                last_synced_rev: 1,
            },
        );

        let conflicts = vec![PushConflict {
            local_id: local.meta.id.clone(),
            reason: "REV_CONFLICT".to_string(),
            latest: Some(ConflictLatestNote {
                id: "remote-1".to_string(),
                title: "Local Edited".to_string(),
                content: "Old body".to_string(),
                content_hash: content_hash("Old body"),
                color: "sky".to_string(),
                starred: false,
                mcp_visible: true,
                rev: 2,
                deleted_at: Some("2026-12-26T00:00:00Z".to_string()),
            }),
        }];

        let empty = HashSet::new();
        let mut out_items = Vec::new();
        let mut out_warnings = Vec::new();
        let mut ui_events = Vec::new();
        let mut tabs_to_refresh = HashSet::new();

        apply_push_conflicts_with_store(
            &store,
            None,
            &conflicts,
            &empty,
            &empty,
            &mut sync_state,
            &mut out_items,
            &mut out_warnings,
            &mut ui_events,
            &mut tabs_to_refresh,
        );

        // Decision 3A: no conflict copy, original note intact, detached from old remote_id
        assert!(out_items.is_empty());
        assert!(out_warnings.is_empty());
        assert!(!sync_state.notes.contains_key(&local.meta.id));
        let notes = store.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].content, "Important local edits");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflict_copy_creation_failure_never_overwrites_local_note() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-l1-conflict-fail-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let local = store
            .create_note(Some(CreateNoteInput {
                title: Some("Shared Note".to_string()),
                content: Some("My precious local content".to_string()),
                color: Some(NoteColor::Mint),
                ..Default::default()
            }))
            .unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.notes.insert(
            local.meta.id.clone(),
            SyncedNoteEntry {
                remote_id: "remote-1".to_string(),
                last_synced_file_id: None,
                last_synced_title: "Shared Note".to_string(),
                last_synced_hash: content_hash("Base content"),
                last_synced_color: "mint".to_string(),
                last_synced_local_color: None,
                last_synced_starred: false,
                last_synced_mcp_visible: true,
                last_synced_rev: 1,
            },
        );

        // Block conflict copy creation by placing a directory at the exact target `.md` path
        let existing_lower: HashSet<String> = store
            .list_records()
            .unwrap()
            .into_iter()
            .map(|r| r.meta.title.to_lowercase())
            .collect();
        let expected_conflict_title = build_conflict_title(
            "Shared Note",
            crate::i18n::pick("冲突", "Conflict"),
            &existing_lower,
        );
        std::fs::create_dir_all(dir.join(format!("{expected_conflict_title}.md"))).unwrap();

        // 1. Pull side: create_note fails -> returns Err and local note is untouched
        let remote = PulledNote {
            id: "remote-1".to_string(),
            title: "Shared Note".to_string(),
            content: "Remote overwrite attempt".to_string(),
            content_hash: content_hash("Remote overwrite attempt"),
            color: "sky".to_string(),
            starred: false,
            mcp_visible: true,
            rev: 2,
            sync_seq: 2,
            deleted_at: None,
            asset_refs: Vec::new(),
        };
        let mut remote_to_local = HashMap::from([("remote-1".to_string(), local.meta.id.clone())]);
        let mut pull_conflicts = Vec::new();
        let mut ui_events = Vec::new();
        let mut labels_to_close = Vec::new();
        let mut tabs_to_refresh = HashSet::new();
        let mut deferred = false;
        let empty = HashSet::new();

        let mut records_snapshot = store.list_records().unwrap_or_default();
        let pull_res = apply_single_pulled_note(
            &store,
            None,
            &remote,
            &remote.content,
            false,
            &empty,
            &mut records_snapshot,
            &mut sync_state,
            &mut remote_to_local,
            &mut pull_conflicts,
            &mut ui_events,
            &mut labels_to_close,
            &mut tabs_to_refresh,
            &mut deferred,
        );
        assert!(pull_res.is_err());
        assert!(pull_conflicts.is_empty());
        assert_eq!(
            store.get_note(&local.meta.id).unwrap().content,
            "My precious local content"
        );

        // 2. Push side: create_note fails -> records warning and local note is untouched
        let push_conflicts = vec![PushConflict {
            local_id: local.meta.id.clone(),
            reason: "REV_CONFLICT".to_string(),
            latest: Some(ConflictLatestNote {
                id: "remote-1".to_string(),
                title: "Shared Note".to_string(),
                content: "Remote overwrite attempt".to_string(),
                content_hash: content_hash("Remote overwrite attempt"),
                color: "sky".to_string(),
                starred: false,
                mcp_visible: true,
                rev: 2,
                deleted_at: None,
            }),
        }];
        let mut push_out_items = Vec::new();
        let mut push_warnings = Vec::new();

        apply_push_conflicts_with_store(
            &store,
            None,
            &push_conflicts,
            &empty,
            &empty,
            &mut sync_state,
            &mut push_out_items,
            &mut push_warnings,
            &mut ui_events,
            &mut tabs_to_refresh,
        );
        assert!(push_out_items.is_empty());
        assert_eq!(push_warnings.len(), 1);
        assert_eq!(push_warnings[0].title, "Shared Note");
        assert_eq!(
            store.get_note(&local.meta.id).unwrap().content,
            "My precious local content"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unknown_remote_color_preserves_local_color_and_raw_remote_string() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-l1-unknown-color-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let local = store
            .create_note(Some(CreateNoteInput {
                title: Some("Color Note".to_string()),
                content: Some("v1".to_string()),
                color: Some(NoteColor::Lavender),
                ..Default::default()
            }))
            .unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.notes.insert(
            local.meta.id.clone(),
            SyncedNoteEntry {
                remote_id: "remote-c1".to_string(),
                last_synced_file_id: None,
                last_synced_title: "Color Note".to_string(),
                last_synced_hash: content_hash("v1"),
                last_synced_color: "lavender".to_string(),
                last_synced_local_color: None,
                last_synced_starred: false,
                last_synced_mcp_visible: true,
                last_synced_rev: 1,
            },
        );

        let remote = PulledNote {
            id: "remote-c1".to_string(),
            title: "Color Note".to_string(),
            content: "v2".to_string(),
            content_hash: content_hash("v2"),
            color: "coral_future".to_string(),
            starred: false,
            mcp_visible: true,
            rev: 2,
            sync_seq: 2,
            deleted_at: None,
            asset_refs: Vec::new(),
        };
        let mut remote_to_local = HashMap::from([("remote-c1".to_string(), local.meta.id.clone())]);
        let mut conflicts = Vec::new();
        let mut ui_events = Vec::new();
        let mut labels_to_close = Vec::new();
        let mut tabs_to_refresh = HashSet::new();
        let mut deferred = false;
        let empty = HashSet::new();

        let mut records_snapshot = store.list_records().unwrap_or_default();
        apply_single_pulled_note(
            &store,
            None,
            &remote,
            &remote.content,
            false,
            &empty,
            &mut records_snapshot,
            &mut sync_state,
            &mut remote_to_local,
            &mut conflicts,
            &mut ui_events,
            &mut labels_to_close,
            &mut tabs_to_refresh,
            &mut deferred,
        )
        .unwrap();

        // Local color remains Lavender (not washed to Yellow)
        let after = store.get_note(&local.meta.id).unwrap();
        assert_eq!(after.meta.color, NoteColor::Lavender);
        assert_eq!(after.content, "v2");

        // sync_state retains raw remote color string
        let entry = sync_state.notes.get(&local.meta.id).unwrap();
        assert_eq!(entry.last_synced_color, "coral_future");
        assert_eq!(entry.last_synced_local_color.as_deref(), Some("lavender"));

        // Subsequent push without changing local color does NOT wash remote color back to lavender/yellow
        let (changed, push_color, local_color_opt) =
            resolve_push_color(NoteColor::Lavender, Some(entry));
        assert!(!changed);
        assert_eq!(push_color, "coral_future");
        assert_eq!(local_color_opt.as_deref(), Some("lavender"));

        // Explicit local color change DOES push the new known color
        let (changed2, push_color2, local_color_opt2) =
            resolve_push_color(NoteColor::Mint, Some(entry));
        assert!(changed2);
        assert_eq!(push_color2, "mint");
        assert!(local_color_opt2.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pull_remote_deleted_with_local_edit_detaches_without_conflict_copy() {
        let dir = std::env::temp_dir().join(format!(
            "daynote-l1-pull-del-local-edit-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let store = NoteStore::new(dir.clone()).unwrap();

        let local = store
            .create_note(Some(CreateNoteInput {
                title: Some("Edited Locally".to_string()),
                content: Some("Fresh local text".to_string()),
                ..Default::default()
            }))
            .unwrap();

        let mut sync_state = SyncStateFile::new("acct-1".to_string(), "dev-1".to_string());
        sync_state.notes.insert(
            local.meta.id.clone(),
            SyncedNoteEntry {
                remote_id: "remote-del-1".to_string(),
                last_synced_file_id: None,
                last_synced_title: "Edited Locally".to_string(),
                last_synced_hash: content_hash("Older synced text"),
                last_synced_color: "yellow".to_string(),
                last_synced_local_color: None,
                last_synced_starred: false,
                last_synced_mcp_visible: true,
                last_synced_rev: 1,
            },
        );
        let mut remote_to_local =
            HashMap::from([("remote-del-1".to_string(), local.meta.id.clone())]);
        let remote = PulledNote {
            id: "remote-del-1".to_string(),
            title: "Edited Locally".to_string(),
            content: "Older synced text".to_string(),
            content_hash: content_hash("Older synced text"),
            color: "yellow".to_string(),
            starred: false,
            mcp_visible: true,
            rev: 2,
            sync_seq: 5,
            deleted_at: Some("2026-12-26T00:00:00Z".to_string()),
            asset_refs: Vec::new(),
        };

        let mut conflicts = Vec::new();
        let mut ui_events = Vec::new();
        let mut labels_to_close = Vec::new();
        let mut tabs_to_refresh = HashSet::new();
        let mut deferred = false;
        let empty = HashSet::new();

        let mut records_snapshot = store.list_records().unwrap_or_default();
        apply_single_pulled_note(
            &store,
            None,
            &remote,
            &remote.content,
            false,
            &empty,
            &mut records_snapshot,
            &mut sync_state,
            &mut remote_to_local,
            &mut conflicts,
            &mut ui_events,
            &mut labels_to_close,
            &mut tabs_to_refresh,
            &mut deferred,
        )
        .unwrap();

        assert!(conflicts.is_empty());
        assert!(!sync_state.notes.contains_key(&local.meta.id));
        assert!(!remote_to_local.contains_key("remote-del-1"));
        let notes = store.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].content, "Fresh local text");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
