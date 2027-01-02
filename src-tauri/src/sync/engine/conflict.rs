use std::collections::HashSet;

use daynote_core::{content_hash, CreateNoteInput, NotePatch, NoteStore};
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::sync::state::{SyncStateFile, SyncedNoteEntry};
use crate::watcher;
use crate::windows::{emit_window_tabs_changed, WindowRegistry};

use super::protocol::{
    build_conflict_title, resolved_synced_color, try_parse_note_color, PushConflict,
    RemoteNoteUpdatedEvent, SyncConflictItem, SyncWarningItem, SyncWarningSource,
};

/// Returns true when a REV_CONFLICT overwrite must be deferred because the user is actively
/// editing the note (checked against both the cycle-start snapshot and the post-push live set).
pub(crate) fn should_defer_rev_conflict_overwrite(
    local_id: &str,
    initial_dirty_notes: &HashSet<String>,
    live_dirty_notes: &HashSet<String>,
) -> bool {
    initial_dirty_notes.contains(local_id) || live_dirty_notes.contains(local_id)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_push_conflicts_with_store(
    store: &NoteStore,
    registry: Option<&WindowRegistry>,
    conflicts: &[PushConflict],
    initial_dirty_notes: &HashSet<String>,
    live_dirty_notes: &HashSet<String>,
    sync_state: &mut SyncStateFile,
    out_items: &mut Vec<SyncConflictItem>,
    out_warnings: &mut Vec<SyncWarningItem>,
    ui_events: &mut Vec<RemoteNoteUpdatedEvent>,
    tabs_to_refresh: &mut HashSet<String>,
) -> bool {
    let mut touched = false;
    let records = store.list_records().unwrap_or_default();
    let mut existing_lower: HashSet<String> = records
        .iter()
        .map(|r| r.meta.title.to_lowercase())
        .collect();

    for conflict in conflicts {
        match conflict.reason.as_str() {
            "TITLE_OCCUPIED" => {
                if let Ok(local_note) = store.get_note(&conflict.local_id) {
                    let new_title = build_conflict_title(
                        &local_note.meta.title,
                        crate::i18n::pick("恢复冲突", "Restore Conflict"),
                        &existing_lower,
                    );
                    existing_lower.insert(new_title.to_lowercase());
                    if store.rename_note(&conflict.local_id, &new_title).is_ok() {
                        touched = true;
                        if let Some(label) =
                            registry.and_then(|reg| reg.find_label_for_note(&conflict.local_id, store))
                        {
                            tabs_to_refresh.insert(label);
                        }
                        ui_events.push(RemoteNoteUpdatedEvent {
                            note_id: conflict.local_id.clone(),
                            title: new_title.clone(),
                            content: None,
                            source: "RemotePull",
                        });
                        out_items.push(SyncConflictItem {
                            id: uuid::Uuid::new_v4().to_string(),
                            title: local_note.meta.title,
                            conflict_file_name: format!("{new_title}.md"),
                            reason: crate::i18n::pick(
                                "云端同名便签已被占用，已自动重命名本地便签",
                                "A cloud note already uses this title; local note was renamed",
                            )
                            .to_string(),
                            created_at: chrono::Utc::now().to_rfc3339(),
                        });
                    }
                }
            }
            "REV_CONFLICT" => {
                if let Some(latest) = &conflict.latest {
                    // Decision 3A: remote was deleted while local was edited -> keep local note
                    // intact and detach old remote binding so the next cycle re-uploads it without
                    // creating a duplicate conflict copy.
                    if latest.deleted_at.is_some() {
                        sync_state.notes.remove(&conflict.local_id);
                        continue;
                    }
                    if should_defer_rev_conflict_overwrite(
                        &conflict.local_id,
                        initial_dirty_notes,
                        live_dirty_notes,
                    ) {
                        // User is actively editing this note while push was in flight;
                        // preserve live local edits and defer conflict resolution to the next cycle.
                        continue;
                    }
                    if let Ok(local_note) = store.get_note(&conflict.local_id) {
                        let conflict_title = build_conflict_title(
                            &local_note.meta.title,
                            crate::i18n::pick("冲突", "Conflict"),
                            &existing_lower,
                        );
                        existing_lower.insert(conflict_title.to_lowercase());
                        if let Err(err) = store.create_note(Some(CreateNoteInput {
                            title: Some(conflict_title.clone()),
                            content: Some(local_note.content.clone()),
                            color: Some(local_note.meta.color),
                            starred: Some(local_note.meta.starred),
                            mcp_visible: Some(local_note.meta.mcp_visible),
                            ..Default::default()
                        })) {
                            out_warnings.push(SyncWarningItem {
                                id: uuid::Uuid::new_v4().to_string(),
                                note_id: Some(conflict.local_id.clone()),
                                title: local_note.meta.title.clone(),
                                reason: format!(
                                    "{}: {err}",
                                    crate::i18n::pick(
                                        "创建冲突副本失败，已保留本地内容未覆盖",
                                        "Failed to create conflict copy; local content preserved"
                                    )
                                ),
                                source: SyncWarningSource::Push,
                                created_at: chrono::Utc::now().to_rfc3339(),
                            });
                            continue;
                        }
                        touched = true;
                        out_items.push(SyncConflictItem {
                            id: uuid::Uuid::new_v4().to_string(),
                            title: latest.title.clone(),
                            conflict_file_name: format!("{conflict_title}.md"),
                            reason: crate::i18n::pick(
                                "版本冲突，已将本机改动另存为冲突副本",
                                "Version conflict; local edits saved as a conflict copy",
                            )
                            .to_string(),
                            created_at: chrono::Utc::now().to_rfc3339(),
                        });

                        if local_note.meta.title != latest.title {
                            let _ = store.rename_note(&conflict.local_id, &latest.title);
                        }
                        if let Ok(updated) = store.patch_note(
                            &conflict.local_id,
                            NotePatch {
                                content: Some(latest.content.clone()),
                                color: try_parse_note_color(&latest.color),
                                starred: Some(latest.starred),
                                mcp_visible: Some(latest.mcp_visible),
                                ..Default::default()
                            },
                        ) {
                            let fid = store.list_records().ok().and_then(|recs| {
                                recs.into_iter()
                                    .find(|r| r.meta.id == conflict.local_id)
                                    .and_then(|r| r.file_id)
                            });
                            let (synced_color, synced_local_color) =
                                resolved_synced_color(&latest.color, updated.meta.color);
                            sync_state.notes.insert(
                                conflict.local_id.clone(),
                                SyncedNoteEntry {
                                    remote_id: latest.id.clone(),
                                    last_synced_file_id: fid,
                                    last_synced_title: updated.meta.title.clone(),
                                    last_synced_hash: content_hash(&updated.content),
                                    last_synced_color: synced_color,
                                    last_synced_local_color: synced_local_color,
                                    last_synced_starred: updated.meta.starred,
                                    last_synced_mcp_visible: updated.meta.mcp_visible,
                                    last_synced_rev: latest.rev,
                                },
                            );
                            if let Some(label) = registry
                                .and_then(|reg| reg.find_label_for_note(&conflict.local_id, store))
                            {
                                tabs_to_refresh.insert(label);
                            }
                            ui_events.push(RemoteNoteUpdatedEvent {
                                note_id: conflict.local_id.clone(),
                                title: updated.meta.title,
                                content: Some(updated.content),
                                source: "RemotePull",
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    touched
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_push_conflicts(
    app: &AppHandle,
    conflicts: &[PushConflict],
    initial_dirty_notes: &HashSet<String>,
    live_dirty_notes: &HashSet<String>,
    sync_state: &mut SyncStateFile,
    out_items: &mut Vec<SyncConflictItem>,
    out_warnings: &mut Vec<SyncWarningItem>,
) -> Result<(), String> {
    let mut ui_events: Vec<RemoteNoteUpdatedEvent> = Vec::new();
    let mut tabs_to_refresh: HashSet<String> = HashSet::new();

    let touched = {
        let state = app.state::<AppState>();
        let registry = app.state::<WindowRegistry>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        watcher::mark_internal_write(app);
        apply_push_conflicts_with_store(
            &store,
            Some(&registry),
            conflicts,
            initial_dirty_notes,
            live_dirty_notes,
            sync_state,
            out_items,
            out_warnings,
            &mut ui_events,
            &mut tabs_to_refresh,
        )
    };

    for ev in ui_events {
        let _ = app.emit(watcher::NOTE_UPDATED_EVENT, &ev);
    }
    for label in tabs_to_refresh {
        let _ = emit_window_tabs_changed(app, &label);
    }
    if touched {
        crate::tray::emit_tray_refresh(app);
    }
    Ok(())
}

