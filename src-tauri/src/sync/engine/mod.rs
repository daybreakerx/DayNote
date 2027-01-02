mod conflict;
mod protocol;
mod pull;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use daynote_core::{content_hash, validate_title, NoteRecord};
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::watcher;
use crate::windows::{close_window_by_label, emit_window_tabs_changed, WindowRegistry};

use super::assets::{download_missing_assets, upload_referenced_assets};
use super::state::{SyncStateFile, SyncedNoteEntry};

pub(crate) use self::protocol::DIRECTORY_SWITCH_ABORTED_ERR;
#[allow(unused_imports)]
pub use self::protocol::MAX_NOTE_CONTENT_BYTES;
pub use self::protocol::{
    SyncConflictItem, SyncCycleMetrics, SyncCycleOutcome, SyncQuota, SyncWarningItem,
    SyncWarningSource, MAX_PUSH_BATCH_BYTES, MAX_PUSH_BATCH_OPS,
};

use self::conflict::handle_push_conflicts;
use self::protocol::{
    check_note_size_limit, chunk_push_operations, classify_403_error, ensure_dir_gate,
    ensure_dir_gate_locked, format_rejected_warning, resolve_push_color, PulledNote,
    PushCursorTracker, PushOperation, PushResponse, RemoteNoteUpdatedEvent,
};
use self::pull::{apply_single_pulled_note, post_pull, rebind_recreated_local_notes};

/// Executes a full sync cycle:
/// 1. Local disk scan (aborts cleanly on Windows sharing lock so records are never dropped).
/// 2. Full-page Pull (`activeOnly: true` on cursor==0; handles `resetRequired: true`).
/// 3. Rebind external delete+recreate (`unlink + write`).
/// 4. First-merge or three-way reconcile, writing remote updates with `RemotePull` suppression.
/// 5. Download missing remote assets & upload referenced local assets.
/// 6. Optimistic-lock Push (handles `REV_CONFLICT` and `TITLE_OCCUPIED`).
/// 7. Persist `.daynote/sync-state.json`.
pub async fn run_sync_cycle(
    app: &AppHandle,
    client: &reqwest::Client,
    origin: &str,
    access_token: &str,
    account_id: &str,
    device_id: &str,
    writable: bool,
    editing_dirty_notes: &HashSet<String>,
    skip_push: bool,
) -> Result<SyncCycleOutcome, String> {
    // 1. Scan local disk first (aborts if any .md is exclusively locked on Windows)
    let (notes_dir, initial_records, initial_unreadable_ids) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        let report = store
            .sync_directory()
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("本地目录扫描中止（可能有文件被外部程序占用）", "Local folder scan aborted (a file may be locked by another app)")))?;
        let records = store
            .list_records()
            .map_err(|e| format!("{}: {e}", crate::i18n::pick("读取本地索引失败", "Failed to read local index")))?;
        (
            store.notes_dir().to_path_buf(),
            records,
            report.unreadable_note_ids,
        )
    };
    let initial_record_ids: HashSet<String> =
        initial_records.iter().map(|r| r.meta.id.clone()).collect();

    let mut sync_state = match SyncStateFile::load(&notes_dir)? {
        Some(existing) if existing.account_id == account_id => existing,
        Some(other) => {
            return Err(if crate::i18n::is_en() {
                format!(
                    "This folder is bound to another account ({}). Sync was aborted to prevent mixing data.",
                    other.account_id
                )
            } else {
                format!(
                    "当前目录已绑定其他账号 ({})，为防止串号已中止同步",
                    other.account_id
                )
            });
        }
        None => SyncStateFile::new(account_id.to_string(), device_id.to_string()),
    };
    sync_state.device_id = device_id.to_string();

    // Rebind external unlink+write (disappeared localId + new localId with same title or file_id)
    rebind_recreated_local_notes(&initial_records, &mut sync_state);

    // 2. Full-page Pull loop
    let pull_started = Instant::now();
    let mut is_first_merge = sync_state.last_cursor == 0;
    let mut cursor = sync_state.last_cursor;
    let mut pulled_map: HashMap<String, PulledNote> = HashMap::new();
    let last_quota: Option<SyncQuota>;

    loop {
        let resp = post_pull(client, origin, access_token, cursor, is_first_merge).await?;
        let current_quota = resp.quota;

        if resp.reset_required {
            sync_state.last_cursor = 0;
            cursor = 0;
            is_first_merge = true;
            pulled_map.clear();
            continue;
        }

        for note in resp.notes {
            pulled_map.insert(note.id.clone(), note);
        }
        cursor = resp.next_cursor;
        if !resp.has_more {
            last_quota = Some(current_quota);
            break;
        }
    }
    let pull_ms = pull_started.elapsed().as_millis() as u64;
    let pulled_count = pulled_map.len();

    let quota = last_quota.unwrap_or(SyncQuota {
        storage_used_bytes: 0,
        storage_quota_bytes: 0,
        note_count: 0,
        note_quota_count: 0,
    });

    // 3. Download missing assets for all active pulled notes BEFORE applying them to disk
    let mut asset_ms: u64 = 0;
    let mut asset_count: usize = 0;
    ensure_dir_gate(app, &notes_dir)?;
    let mut asset_rewrites_by_remote: HashMap<String, HashMap<String, String>> = HashMap::new();
    for remote in pulled_map.values() {
        if remote.deleted_at.is_none() && !remote.asset_refs.is_empty() {
            ensure_dir_gate(app, &notes_dir)?;
            let asset_started = Instant::now();
            let rewrites = download_missing_assets(
                client,
                origin,
                access_token,
                &notes_dir,
                &remote.asset_refs,
                &mut sync_state,
            )
            .await?;
            asset_ms = asset_ms.saturating_add(asset_started.elapsed().as_millis() as u64);
            asset_count = asset_count.saturating_add(remote.asset_refs.len());
            if !rewrites.is_empty() {
                asset_rewrites_by_remote.insert(remote.id.clone(), rewrites);
            }
        }
    }

    let mut new_conflicts: Vec<SyncConflictItem> = Vec::new();
    let mut warnings: Vec<SyncWarningItem> = Vec::new();
    let mut ui_events: Vec<RemoteNoteUpdatedEvent> = Vec::new();
    let mut labels_to_close: Vec<String> = Vec::new();
    let mut tabs_to_refresh: HashSet<String> = HashSet::new();
    let mut deferred_dirty_pull = false;

    // 4. Apply pulled changes under AppState.store lock + watcher internal-write suppression
    {
        let state = app.state::<AppState>();
        let registry = app.state::<WindowRegistry>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        // Gate 1: verify directory has not switched before writing pulled changes to disk.
        ensure_dir_gate_locked(app, &store, &notes_dir)?;
        watcher::mark_internal_write(app);

        let mut remote_to_local: HashMap<String, String> = sync_state
            .notes
            .iter()
            .map(|(lid, entry)| (entry.remote_id.clone(), lid.clone()))
            .collect();
        let mut records_snapshot = store.list_records().unwrap_or_default();

        for remote in pulled_map.values() {
            let mut remote_content = remote.content.clone();
            if let Some(rewrites) = asset_rewrites_by_remote.get(&remote.id) {
                for (old_ref, new_ref) in rewrites {
                    remote_content = remote_content.replace(old_ref, new_ref);
                }
            }

            if let Err(err) = apply_single_pulled_note(
                &store,
                Some(&registry),
                remote,
                &remote_content,
                is_first_merge,
                editing_dirty_notes,
                &mut records_snapshot,
                &mut sync_state,
                &mut remote_to_local,
                &mut new_conflicts,
                &mut ui_events,
                &mut labels_to_close,
                &mut tabs_to_refresh,
                &mut deferred_dirty_pull,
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
    }

    // Emit RemotePull UI notifications outside store lock
    let pulled_ui_dirty =
        !labels_to_close.is_empty() || !ui_events.is_empty() || !tabs_to_refresh.is_empty();
    for label in labels_to_close {
        close_window_by_label(app, &label);
    }
    for ev in ui_events {
        let _ = app.emit(watcher::NOTE_UPDATED_EVENT, &ev);
    }
    for label in tabs_to_refresh {
        let _ = emit_window_tabs_changed(app, &label);
    }
    if pulled_ui_dirty {
        crate::tray::emit_tray_refresh(app);
    }

    if !deferred_dirty_pull {
        sync_state.last_cursor = sync_state.last_cursor.max(cursor);
    }

    // If subscription is not writable (expired read-only mode), save pulled cursor and stop before Push
    if !writable {
        ensure_dir_gate(app, &notes_dir)?;
        sync_state.save(&notes_dir)?;
        return Ok(SyncCycleOutcome {
            quota,
            new_conflicts,
            warnings,
            writable_blocked: true,
            deferred_dirty_pull,
            needs_followup_pull: false,
            latest_cursor: sync_state.last_cursor,
            metrics: SyncCycleMetrics {
                pull_ms,
                push_ms: 0,
                asset_ms,
                ops_count: 0,
                pulled_count,
                pushed_count: 0,
                asset_count,
            },
        });
    }

    // Periodic poll during active typing (or single followup pull) skips Push while completing Pull above
    if skip_push {
        ensure_dir_gate(app, &notes_dir)?;
        sync_state.save(&notes_dir)?;
        return Ok(SyncCycleOutcome {
            quota,
            new_conflicts,
            warnings,
            writable_blocked: false,
            deferred_dirty_pull,
            needs_followup_pull: false,
            latest_cursor: sync_state.last_cursor,
            metrics: SyncCycleMetrics {
                pull_ms,
                push_ms: 0,
                asset_ms,
                ops_count: 0,
                pulled_count,
                pushed_count: 0,
                asset_count,
            },
        });
    }

    // 5. Build local Push operations (strict read: aborts on transient sharing locks; excludes unreadable files)
    let (local_notes, step5_unreadable_ids, local_records) = {
        let state = app.state::<AppState>();
        let store = state.store.lock().map_err(|e| e.to_string())?;
        // Gate 2: verify directory has not switched before reading local notes for Push.
        ensure_dir_gate_locked(app, &store, &notes_dir)?;
        let (notes, unreadable_ids) = store.list_notes_strict().map_err(|e| {
            format!(
                "{}: {e}",
                crate::i18n::pick(
                    "读取本地便签失败（可能有文件被外部程序占用）",
                    "Failed to read local notes (a file may be locked by another app)"
                )
            )
        })?;
        let records: HashMap<String, NoteRecord> = store
            .list_records()
            .map_err(|e| {
                format!(
                    "{}: {e}",
                    crate::i18n::pick("读取本地索引失败", "Failed to read local index")
                )
            })?
            .into_iter()
            .map(|r| (r.meta.id.clone(), r))
            .collect();
        (notes, unreadable_ids, records)
    };

    let mut all_unreadable_ids = initial_unreadable_ids;
    all_unreadable_ids.extend(step5_unreadable_ids);

    let local_ids: HashSet<String> = local_notes.iter().map(|n| n.meta.id.clone()).collect();
    let mut operations: Vec<PushOperation> = Vec::new();
    let mut pending_upserts: HashMap<
        String,
        (
            String,
            String,
            String,
            Option<String>,
            bool,
            bool,
            Option<String>,
        ),
    > = HashMap::new();

    // 5a. Deletes (in sync_state.notes but removed locally; never delete unreadable or mid-cycle transient files)
    for (local_id, entry) in &sync_state.notes {
        if !local_ids.contains(local_id)
            && !all_unreadable_ids.contains(local_id)
            && !local_records.contains_key(local_id)
            && !initial_record_ids.contains(local_id)
        {
            operations.push(PushOperation::Delete {
                local_id: local_id.clone(),
                remote_id: entry.remote_id.clone(),
                base_rev: Some(entry.last_synced_rev),
            });
        }
    }

    // 5b. Upserts (new local notes or locally modified notes)
    for note in &local_notes {
        if editing_dirty_notes.contains(&note.meta.id) {
            continue;
        }
        if validate_title(&note.meta.title).is_err() {
            continue;
        }
        let hash = content_hash(&note.content);
        let baseline = sync_state.notes.get(&note.meta.id).cloned();
        let (color_changed, color_str, local_color_for_state) =
            resolve_push_color(note.meta.color, baseline.as_ref());

        let needs_push = match baseline.as_ref() {
            None => true,
            Some(base) => {
                base.last_synced_hash != hash
                    || base.last_synced_title != note.meta.title
                    || color_changed
                    || base.last_synced_starred != note.meta.starred
                    || base.last_synced_mcp_visible != note.meta.mcp_visible
            }
        };

        if !needs_push {
            continue;
        }

        if let Some(size_warning) =
            check_note_size_limit(&note.meta.id, &note.meta.title, &note.content)
        {
            warnings.push(size_warning);
            continue;
        }

        // Upload referenced local assets before pushing this note
        let upload_asset_started = Instant::now();
        let hints = match upload_referenced_assets(
            client,
            origin,
            access_token,
            &notes_dir,
            &note.content,
            &mut sync_state,
        )
        .await
        {
            Ok(h) => {
                asset_ms = asset_ms.saturating_add(upload_asset_started.elapsed().as_millis() as u64);
                asset_count = asset_count.saturating_add(h.len());
                h
            }
            Err(err) if err.starts_with("HTTP_403:") => {
                asset_ms = asset_ms.saturating_add(upload_asset_started.elapsed().as_millis() as u64);
                let body = err.strip_prefix("HTTP_403:").unwrap_or("");
                if let Err(quota_msg) = classify_403_error(body) {
                    ensure_dir_gate(app, &notes_dir)?;
                    sync_state.save(&notes_dir)?;
                    return Err(quota_msg);
                }
                ensure_dir_gate(app, &notes_dir)?;
                sync_state.save(&notes_dir)?;
                return Ok(SyncCycleOutcome {
                    quota,
                    new_conflicts,
                    warnings,
                    writable_blocked: true,
                    deferred_dirty_pull,
                    needs_followup_pull: false,
                    latest_cursor: sync_state.last_cursor,
                    metrics: SyncCycleMetrics {
                        pull_ms,
                        push_ms: 0,
                        asset_ms,
                        ops_count: operations.len(),
                        pulled_count,
                        pushed_count: 0,
                        asset_count,
                    },
                });
            }
            Err(err) => return Err(err),
        };

        let fid = local_records
            .get(&note.meta.id)
            .and_then(|r| r.file_id.clone());
        pending_upserts.insert(
            note.meta.id.clone(),
            (
                note.meta.title.clone(),
                hash.clone(),
                color_str.clone(),
                local_color_for_state,
                note.meta.starred,
                note.meta.mcp_visible,
                fid,
            ),
        );

        operations.push(PushOperation::Upsert {
            local_id: note.meta.id.clone(),
            remote_id: baseline.as_ref().map(|b| b.remote_id.clone()),
            base_rev: baseline.as_ref().map(|b| b.last_synced_rev),
            title: note.meta.title.clone(),
            content: note.content.clone(),
            content_hash: hash,
            color: color_str,
            starred: note.meta.starred,
            mcp_visible: note.meta.mcp_visible,
            asset_hints: if hints.is_empty() { None } else { Some(hints) },
        });
    }

    // 6. Execute POST /v1/sync/push in dual-bounded chunks (<=100 ops AND <=3 MiB)
    let mut writable_blocked = false;
    let mut cursor_tracker = PushCursorTracker::new(sync_state.last_cursor, deferred_dirty_pull);
    let ops_count = operations.len();
    let mut pushed_count: usize = 0;
    let push_started = Instant::now();
    if !operations.is_empty() {
        let chunks = chunk_push_operations(operations, MAX_PUSH_BATCH_OPS, MAX_PUSH_BATCH_BYTES);
        for chunk in chunks {
            // Gate 3: verify directory has not switched before issuing a Push HTTP request.
            ensure_dir_gate(app, &notes_dir)?;
            let push_url = format!("{}/v1/sync/push", origin.trim_end_matches('/'));
            let resp = client
                .post(&push_url)
                .bearer_auth(access_token)
                .header("X-Client-Id", device_id)
                .json(&serde_json::json!({
                    "deviceId": device_id,
                    "operations": chunk,
                }))
                .send()
                .await
                .map_err(|e| format!("{}: {e}", crate::i18n::pick("推送云端变更失败", "Failed to push cloud changes")))?;

            if resp.status().as_u16() == 401 {
                let text = resp.text().await.unwrap_or_default();
                return Err(format!("HTTP_401:{text}"));
            }
            if resp.status().as_u16() == 403 {
                let text = resp.text().await.unwrap_or_default();
                if let Err(quota_msg) = classify_403_error(&text) {
                    ensure_dir_gate(app, &notes_dir)?;
                    sync_state.save(&notes_dir)?;
                    return Err(quota_msg);
                }
                writable_blocked = true;
                break;
            }
            if !resp.status().is_success() {
                let status = resp.status();
                let text = resp.text().await.unwrap_or_default();
                return Err(format!("{} ({status}): {text}", crate::i18n::pick("推送云端变更失败", "Failed to push cloud changes")));
            }

            let push_res: PushResponse = resp
                .json()
                .await
                .map_err(|e| format!("{}: {e}", crate::i18n::pick("解析推送响应失败", "Failed to parse push response")))?;
            cursor_tracker.on_chunk_response(push_res.prev_cursor, push_res.next_cursor);
            sync_state.last_cursor = cursor_tracker.last_cursor;

            for applied in push_res.applied {
                pushed_count = pushed_count.saturating_add(1);
                if applied.deleted_at.is_some() {
                    sync_state.notes.remove(&applied.local_id);
                } else if let Some((
                    title,
                    hash,
                    color,
                    local_color,
                    starred,
                    mcp_visible,
                    fid,
                )) = pending_upserts.get(&applied.local_id)
                {
                    sync_state.notes.insert(
                        applied.local_id.clone(),
                        SyncedNoteEntry {
                            remote_id: applied.remote_id,
                            last_synced_file_id: fid.clone(),
                            last_synced_title: title.clone(),
                            last_synced_hash: hash.clone(),
                            last_synced_color: color.clone(),
                            last_synced_local_color: local_color.clone(),
                            last_synced_starred: *starred,
                            last_synced_mcp_visible: *mcp_visible,
                            last_synced_rev: applied.rev,
                        },
                    );
                }
            }

            for rejected in &push_res.rejected {
                let title = pending_upserts
                    .get(&rejected.local_id)
                    .map(|(t, ..)| t.clone())
                    .unwrap_or_else(|| rejected.local_id.clone());
                warnings.push(format_rejected_warning(rejected, title));
            }

            if !push_res.conflicts.is_empty() {
                ensure_dir_gate(app, &notes_dir)?;
                let live_dirty_notes = app
                    .try_state::<crate::sync::SyncManager>()
                    .map(|mgr| mgr.snapshot_editing_dirty_notes())
                    .unwrap_or_default();
                handle_push_conflicts(
                    app,
                    &push_res.conflicts,
                    editing_dirty_notes,
                    &live_dirty_notes,
                    &mut sync_state,
                    &mut new_conflicts,
                    &mut warnings,
                )?;
            }
        }
    }

    let push_ms = if ops_count > 0 {
        push_started.elapsed().as_millis() as u64
    } else {
        0
    };

    // 7. Atomically persist .daynote/sync-state.json (Gate 4: verify directory still active)
    ensure_dir_gate(app, &notes_dir)?;
    sync_state.save(&notes_dir)?;

    Ok(SyncCycleOutcome {
        quota,
        new_conflicts,
        warnings,
        writable_blocked,
        deferred_dirty_pull,
        needs_followup_pull: cursor_tracker.needs_followup_pull,
        latest_cursor: sync_state.last_cursor,
        metrics: SyncCycleMetrics {
            pull_ms,
            push_ms,
            asset_ms,
            ops_count,
            pulled_count,
            pushed_count,
            asset_count,
        },
    })
}


/// Validates that `target_dir` does not belong to a different cloud account before switching directories.
pub fn validate_target_directory_account(
    target_dir: &Path,
    active_account_id: Option<&str>,
) -> Result<(), String> {
    let Some(account_id) = active_account_id else {
        return Ok(());
    };
    if let Some(existing) = SyncStateFile::load(target_dir)? {
        if existing.account_id != account_id {
            return Err(if crate::i18n::is_en() {
                format!(
                    "Target folder is bound to another cloud account ({}). Sign out first or choose a different folder to prevent mixing data.",
                    existing.account_id
                )
            } else {
                format!(
                    "目标目录已绑定其他云账号（{}），为防止数据串号请先退出当前账号或选择其他目录",
                    existing.account_id
                )
            });
        }
    }
    Ok(())
}

