use std::collections::{HashMap, HashSet};

use daynote_core::{content_hash, CreateNoteInput, NoteColor, NotePatch, NoteRecord, NoteStore};

use crate::sync::state::{SyncStateFile, SyncedNoteEntry};
use crate::windows::{WindowHost, WindowRegistry};

use super::protocol::{
    build_conflict_title, resolved_synced_color, try_parse_note_color, PullResponse, PulledNote,
    RemoteNoteUpdatedEvent, SyncConflictItem,
};

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_single_pulled_note(
    store: &NoteStore,
    registry: Option<&WindowRegistry>,
    remote: &PulledNote,
    remote_content: &str,
    is_first_merge: bool,
    editing_dirty_notes: &HashSet<String>,
    records_snapshot: &mut Vec<NoteRecord>,
    sync_state: &mut SyncStateFile,
    remote_to_local: &mut HashMap<String, String>,
    new_conflicts: &mut Vec<SyncConflictItem>,
    ui_events: &mut Vec<RemoteNoteUpdatedEvent>,
    labels_to_close: &mut Vec<String>,
    tabs_to_refresh: &mut HashSet<String>,
    deferred_dirty_pull: &mut bool,
) -> Result<(), String> {
    let bound_local_id = remote_to_local.get(&remote.id).cloned();

    // Active edit buffer guard: if the frontend currently holds unsaved edits for this
    // note, defer applying the remote update to disk until the local buffer flushes so
    // subsequent three-way reconciliation / conflict-copy protection runs safely.
    if let Some(ref lid) = bound_local_id {
        if editing_dirty_notes.contains(lid) {
            *deferred_dirty_pull = true;
            return Ok(());
        }
    }

    if remote.deleted_at.is_some() {
        if let Some(lid) = bound_local_id {
            let local_note = store.get_note(&lid).ok();
            let baseline = sync_state.notes.get(&lid).cloned();
            let local_modified = match (&local_note, &baseline) {
                (Some(note), Some(base)) => {
                    content_hash(&note.content) != base.last_synced_hash
                        || note.meta.title != base.last_synced_title
                }
                _ => false,
            };
            if !local_modified {
                // Remote deleted and local unchanged -> delete locally
                let label_before_del =
                    registry.and_then(|reg| reg.find_label_for_note(&lid, store));
                let _ = store.delete_note(&lid);
                records_snapshot.retain(|r| r.meta.id != lid);
                if let Some(label) = label_before_del {
                    if let Some(WindowHost::Single(_)) =
                        registry.and_then(|reg| reg.host_for_label(&label))
                    {
                        labels_to_close.push(label);
                    } else {
                        tabs_to_refresh.insert(label);
                    }
                }
                sync_state.notes.remove(&lid);
                remote_to_local.remove(&remote.id);
            } else {
                // Decision 3A: remote deleted while local was edited -> keep local note intact
                // without creating a duplicate conflict copy, and detach the old remote binding
                // immediately so Step 5b re-uploads it in the same cycle.
                sync_state.notes.remove(&lid);
                remote_to_local.remove(&remote.id);
            }
        }
        return Ok(());
    }

    // Active remote note
    let existing_lower: HashSet<String> = records_snapshot
        .iter()
        .map(|r| r.meta.title.to_lowercase())
        .collect();

    if let Some(lid) = bound_local_id {
        if let Ok(local_note) = store.get_note(&lid) {
            let baseline = sync_state.notes.get(&lid).cloned();
            let local_hash = content_hash(&local_note.content);
            let remote_changed = baseline.as_ref().map_or(true, |b| {
                b.last_synced_rev != remote.rev
                    || b.last_synced_hash != remote.content_hash
                    || b.last_synced_title != remote.title
                    || b.last_synced_color != remote.color
                    || b.last_synced_starred != remote.starred
                    || b.last_synced_mcp_visible != remote.mcp_visible
            });
            if !remote_changed {
                return Ok(());
            }

            let local_changed = baseline.as_ref().map_or(false, |b| {
                local_hash != b.last_synced_hash || local_note.meta.title != b.last_synced_title
            });

            if local_changed && local_hash != remote.content_hash {
                // Both sides edited -> save local content as conflict copy, then apply remote.
                // If creating the conflict copy fails, never overwrite local content.
                let conflict_title = build_conflict_title(
                    &local_note.meta.title,
                    crate::i18n::pick("冲突", "Conflict"),
                    &existing_lower,
                );
                let conflict_created = store
                    .create_note(Some(CreateNoteInput {
                        title: Some(conflict_title.clone()),
                        content: Some(local_note.content.clone()),
                        color: Some(local_note.meta.color),
                        starred: Some(local_note.meta.starred),
                        mcp_visible: Some(local_note.meta.mcp_visible),
                        ..Default::default()
                    }))
                    .map_err(|e| {
                        format!(
                            "{}: {e}",
                            crate::i18n::pick(
                                "创建冲突副本失败，已保留本地内容未覆盖",
                                "Failed to create conflict copy; local content preserved"
                            )
                        )
                    })?;
                records_snapshot.push(NoteRecord {
                    file_name: format!("{}.md", conflict_created.meta.title),
                    file_id: None,
                    content_hash: content_hash(&conflict_created.content),
                    meta: conflict_created.meta,
                });
                new_conflicts.push(SyncConflictItem {
                    id: uuid::Uuid::new_v4().to_string(),
                    title: remote.title.clone(),
                    conflict_file_name: format!("{conflict_title}.md"),
                    reason: crate::i18n::pick(
                        "双端同时修改，已保留本机副本",
                        "Modified on both devices; local copy preserved",
                    )
                    .to_string(),
                    created_at: chrono::Utc::now().to_rfc3339(),
                });
            }

            // Ensure target title doesn't collide with another unbound local file
            move_colliding_unbound_note(
                store,
                records_snapshot,
                &remote.title,
                Some(&lid),
                is_first_merge,
                new_conflicts,
            )?;

            if !local_note.meta.title.eq_ignore_ascii_case(&remote.title)
                || local_note.meta.title != remote.title
            {
                store
                    .rename_note(&lid, &remote.title)
                    .map_err(|e| format!("{}: {e}", crate::i18n::pick("重命名远端便签失败", "Failed to rename remote note")))?;
                if let Some(rec) = records_snapshot.iter_mut().find(|r| r.meta.id == lid) {
                    rec.meta.title = remote.title.clone();
                    rec.file_name = format!("{}.md", remote.title);
                }
            }
            let updated = store
                .patch_note(
                    &lid,
                    NotePatch {
                        content: Some(remote_content.to_string()),
                        color: try_parse_note_color(&remote.color),
                        starred: Some(remote.starred),
                        mcp_visible: Some(remote.mcp_visible),
                        ..Default::default()
                    },
                )
                .map_err(|e| {
                    format!(
                        "{}: {e}",
                        crate::i18n::pick("写入远端便签失败", "Failed to write remote note")
                    )
                })?;

            let fid = records_snapshot
                .iter()
                .find(|r| r.meta.id == lid)
                .and_then(|r| r.file_id.clone());
            let (synced_color, synced_local_color) =
                resolved_synced_color(&remote.color, updated.meta.color);
            sync_state.notes.insert(
                lid.clone(),
                SyncedNoteEntry {
                    remote_id: remote.id.clone(),
                    last_synced_file_id: fid,
                    last_synced_title: updated.meta.title.clone(),
                    last_synced_hash: content_hash(&updated.content),
                    last_synced_color: synced_color,
                    last_synced_local_color: synced_local_color,
                    last_synced_starred: updated.meta.starred,
                    last_synced_mcp_visible: updated.meta.mcp_visible,
                    last_synced_rev: remote.rev,
                },
            );
            if let Some(label) = registry.and_then(|reg| reg.find_label_for_note(&lid, store)) {
                tabs_to_refresh.insert(label);
            }
            ui_events.push(RemoteNoteUpdatedEvent {
                note_id: lid,
                title: updated.meta.title,
                content: Some(updated.content),
                source: "RemotePull",
            });
            return Ok(());
        }
    }

    // Unbound remote note: check if an unbound local note already has the same lower(title)
    let same_title_record =
        find_unbound_same_title_record(records_snapshot, &remote.title, sync_state).cloned();

    if let Some(existing_rec) = same_title_record {
        let existing_note = store.get_note(&existing_rec.meta.id).ok();
        match decide_unbound_collision_action(
            &existing_rec.meta.id,
            existing_note.as_ref().map(|n| n.content.as_str()),
            &remote.content_hash,
            is_first_merge,
            editing_dirty_notes,
        ) {
            UnboundCollisionAction::DeferDirty => {
                *deferred_dirty_pull = true;
                return Ok(());
            }
            UnboundCollisionAction::BindSameContent => {
                // Same title + same content -> bind directly without duplicating
                let updated = store
                    .patch_note(
                        &existing_rec.meta.id,
                        NotePatch {
                            color: try_parse_note_color(&remote.color),
                            starred: Some(remote.starred),
                            mcp_visible: Some(remote.mcp_visible),
                            ..Default::default()
                        },
                    )
                    .map_err(|e| e.to_string())?;
                let (synced_color, synced_local_color) =
                    resolved_synced_color(&remote.color, updated.meta.color);
                sync_state.notes.insert(
                    existing_rec.meta.id.clone(),
                    SyncedNoteEntry {
                        remote_id: remote.id.clone(),
                        last_synced_file_id: existing_rec.file_id,
                        last_synced_title: updated.meta.title.clone(),
                        last_synced_hash: remote.content_hash.clone(),
                        last_synced_color: synced_color,
                        last_synced_local_color: synced_local_color,
                        last_synced_starred: updated.meta.starred,
                        last_synced_mcp_visible: updated.meta.mcp_visible,
                        last_synced_rev: remote.rev,
                    },
                );
                remote_to_local.insert(remote.id.clone(), existing_rec.meta.id);
                return Ok(());
            }
            UnboundCollisionAction::MergeEmptyFirstSync => {
                let updated = merge_empty_unbound_local_note(
                    store,
                    &existing_rec,
                    remote,
                    remote_content,
                    sync_state,
                    remote_to_local,
                )?;
                if let Some(label) =
                    registry.and_then(|reg| reg.find_label_for_note(&existing_rec.meta.id, store))
                {
                    tabs_to_refresh.insert(label);
                }
                ui_events.push(RemoteNoteUpdatedEvent {
                    note_id: existing_rec.meta.id,
                    title: updated.meta.title,
                    content: Some(updated.content),
                    source: "RemotePull",
                });
                return Ok(());
            }
            UnboundCollisionAction::PreserveLocalCopy => {
                // Different non-empty content: move local file aside to conflict copy before writing remote
                move_colliding_unbound_note(
                    store,
                    records_snapshot,
                    &remote.title,
                    None,
                    is_first_merge,
                    new_conflicts,
                )?;
            }
        }
    }

    // Create brand new local note from remote
    let created = store
        .create_note(Some(CreateNoteInput {
            title: Some(remote.title.clone()),
            content: Some(remote_content.to_string()),
            color: Some(try_parse_note_color(&remote.color).unwrap_or(NoteColor::Yellow)),
            starred: Some(remote.starred),
            mcp_visible: Some(remote.mcp_visible),
            ..Default::default()
        }))
        .map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick("创建远端便签失败", "Failed to create remote note")
            )
        })?;
    let fid = store.list_records().ok().and_then(|recs| {
        let found = recs.iter().find(|r| r.meta.id == created.meta.id).cloned();
        *records_snapshot = recs;
        found.and_then(|r| r.file_id)
    });
    let (synced_color, synced_local_color) =
        resolved_synced_color(&remote.color, created.meta.color);
    sync_state.notes.insert(
        created.meta.id.clone(),
        SyncedNoteEntry {
            remote_id: remote.id.clone(),
            last_synced_file_id: fid,
            last_synced_title: created.meta.title.clone(),
            last_synced_hash: content_hash(&created.content),
            last_synced_color: synced_color,
            last_synced_local_color: synced_local_color,
            last_synced_starred: created.meta.starred,
            last_synced_mcp_visible: created.meta.mcp_visible,
            last_synced_rev: remote.rev,
        },
    );
    remote_to_local.insert(remote.id.clone(), created.meta.id.clone());
    ui_events.push(RemoteNoteUpdatedEvent {
        note_id: created.meta.id,
        title: created.meta.title,
        content: Some(created.content),
        source: "RemotePull",
    });
    Ok(())
}

pub(super) async fn post_pull(
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    cursor: i64,
    active_only: bool,
) -> Result<PullResponse, String> {
    let url = format!("{}/v1/sync/pull", origin.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(access_token)
        .json(&serde_json::json!({
            "cursor": cursor,
            "limit": 100,
            "activeOnly": active_only,
        }))
        .send()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("拉取云端变更失败", "Failed to pull cloud changes")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("HTTP_{}:{text}", status.as_u16()));
    }
    resp.json::<PullResponse>()
        .await
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析拉取响应失败", "Failed to parse pull response")))
}

/// Detects external `unlink + write` (localId changed while title or OS file_id matches)
/// and rebinds the new `localId` to the original `remoteId` instead of emitting delete+create.
pub(super) fn rebind_recreated_local_notes(records: &[NoteRecord], sync_state: &mut SyncStateFile) {
    let existing_ids: HashSet<&str> = records.iter().map(|r| r.meta.id.as_str()).collect();
    let missing_local_ids: Vec<String> = sync_state
        .notes
        .keys()
        .filter(|id| !existing_ids.contains(id.as_str()))
        .cloned()
        .collect();

    if missing_local_ids.is_empty() {
        return;
    }

    let bound_ids: HashSet<String> = sync_state.notes.keys().cloned().collect();
    let unbound_records: Vec<&NoteRecord> = records
        .iter()
        .filter(|r| !bound_ids.contains(&r.meta.id))
        .collect();

    let mut claimed: HashSet<String> = HashSet::new();
    for old_id in missing_local_ids {
        let Some(old_entry) = sync_state.notes.get(&old_id).cloned() else {
            continue;
        };
        let matched = unbound_records.iter().find(|rec| {
            if claimed.contains(&rec.meta.id) {
                return false;
            }
            let same_fid = old_entry
                .last_synced_file_id
                .as_deref()
                .zip(rec.file_id.as_deref())
                .is_some_and(|(a, b)| !a.is_empty() && a == b);
            let same_title = rec
                .meta
                .title
                .eq_ignore_ascii_case(&old_entry.last_synced_title);
            same_fid || same_title
        });
        if let Some(rec) = matched {
            claimed.insert(rec.meta.id.clone());
            sync_state.notes.remove(&old_id);
            sync_state.notes.insert(rec.meta.id.clone(), old_entry);
        }
    }
}

pub(super) fn move_colliding_unbound_note(
    store: &NoteStore,
    records_snapshot: &mut [NoteRecord],
    target_title: &str,
    allowed_local_id: Option<&str>,
    is_first_merge: bool,
    conflicts: &mut Vec<SyncConflictItem>,
) -> Result<(), String> {
    let target_lower = target_title.to_lowercase();
    let collider_idx = records_snapshot.iter().position(|r| {
        r.meta.title.to_lowercase() == target_lower
            && allowed_local_id.map_or(true, |id| r.meta.id != id)
    });
    let Some(collider_idx) = collider_idx else {
        return Ok(());
    };
    let collider_id = records_snapshot[collider_idx].meta.id.clone();
    let collider_title = records_snapshot[collider_idx].meta.title.clone();

    let existing_lower: HashSet<String> = records_snapshot
        .iter()
        .map(|r| r.meta.title.to_lowercase())
        .collect();
    let label = if is_first_merge { crate::i18n::pick("本机副本", "Local Copy") } else { crate::i18n::pick("冲突", "Conflict") };
    let new_title = build_conflict_title(&collider_title, label, &existing_lower);
    store
        .rename_note(&collider_id, &new_title)
        .map_err(|e| format!("{}: {e}", crate::i18n::pick("重命名冲突副本失败", "Failed to rename conflict copy")))?;
    records_snapshot[collider_idx].meta.title = new_title.clone();
    records_snapshot[collider_idx].file_name = format!("{new_title}.md");
    conflicts.push(SyncConflictItem {
        id: uuid::Uuid::new_v4().to_string(),
        title: target_title.to_string(),
        conflict_file_name: format!("{new_title}.md"),
        reason: if is_first_merge {
            crate::i18n::pick("首次合并发现同名本地便签，已保留本机副本", "A local note with the same name was found during initial merge; local copy preserved").to_string()
        } else {
            crate::i18n::pick("同名文件冲突，已将本地文件重命名为冲突副本", "Filename conflict; local file renamed as a conflict copy").to_string()
        },
        created_at: chrono::Utc::now().to_rfc3339(),
    });
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UnboundCollisionAction {
    DeferDirty,
    BindSameContent,
    MergeEmptyFirstSync,
    PreserveLocalCopy,
}

pub(super) fn find_unbound_same_title_record<'a>(
    records: &'a [NoteRecord],
    remote_title: &str,
    sync_state: &SyncStateFile,
) -> Option<&'a NoteRecord> {
    let target_lower = remote_title.to_lowercase();
    records.iter().find(|r| {
        !sync_state.notes.contains_key(&r.meta.id) && r.meta.title.to_lowercase() == target_lower
    })
}

pub(super) fn decide_unbound_collision_action(
    local_id: &str,
    local_content: Option<&str>,
    remote_content_hash: &str,
    is_first_merge: bool,
    editing_dirty_notes: &HashSet<String>,
) -> UnboundCollisionAction {
    if editing_dirty_notes.contains(local_id) {
        return UnboundCollisionAction::DeferDirty;
    }
    if let Some(content) = local_content {
        if content_hash(content) == remote_content_hash {
            return UnboundCollisionAction::BindSameContent;
        }
        if is_first_merge && content.trim().is_empty() {
            return UnboundCollisionAction::MergeEmptyFirstSync;
        }
    }
    UnboundCollisionAction::PreserveLocalCopy
}

pub(super) fn merge_empty_unbound_local_note(
    store: &NoteStore,
    existing_rec: &NoteRecord,
    remote: &PulledNote,
    remote_content: &str,
    sync_state: &mut SyncStateFile,
    remote_to_local: &mut HashMap<String, String>,
) -> Result<daynote_core::Note, String> {
    if existing_rec.meta.title != remote.title {
        store
            .rename_note(&existing_rec.meta.id, &remote.title)
            .map_err(|e| e.to_string())?;
    }
    let updated = store
        .patch_note(
            &existing_rec.meta.id,
            NotePatch {
                content: Some(remote_content.to_string()),
                color: try_parse_note_color(&remote.color),
                starred: Some(remote.starred),
                mcp_visible: Some(remote.mcp_visible),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
    let fid = store.list_records().ok().and_then(|recs| {
        recs.into_iter()
            .find(|r| r.meta.id == existing_rec.meta.id)
            .and_then(|r| r.file_id)
    });
    let (synced_color, synced_local_color) =
        resolved_synced_color(&remote.color, updated.meta.color);
    sync_state.notes.insert(
        existing_rec.meta.id.clone(),
        SyncedNoteEntry {
            remote_id: remote.id.clone(),
            last_synced_file_id: fid,
            last_synced_title: updated.meta.title.clone(),
            last_synced_hash: content_hash(&updated.content),
            last_synced_color: synced_color,
            last_synced_local_color: synced_local_color,
            last_synced_starred: updated.meta.starred,
            last_synced_mcp_visible: updated.meta.mcp_visible,
            last_synced_rev: remote.rev,
        },
    );
    remote_to_local.insert(remote.id.clone(), existing_rec.meta.id.clone());
    Ok(updated)
}

