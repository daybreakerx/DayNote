use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use chrono::Local;
use daynote_core::{
    content_hash, normalize_markdown_content, validate_title, CreateNoteInput, NoteColor,
    NotePatch, NoteRecord, NoteStore,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::commands::AppState;
use crate::watcher;
use crate::windows::{close_window_by_label, emit_window_tabs_changed, WindowHost, WindowRegistry};

use super::assets::{download_missing_assets, upload_referenced_assets, RemoteAssetRef};
use super::state::{SyncStateFile, SyncedNoteEntry};

pub const MAX_NOTE_CONTENT_BYTES: usize = 256 * 1024;
pub const MAX_PUSH_BATCH_BYTES: usize = 3 * 1024 * 1024;
pub const MAX_PUSH_BATCH_OPS: usize = 100;
pub(crate) const DIRECTORY_SWITCH_ABORTED_ERR: &str = "DIRECTORY_SWITCH_ABORTED";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQuota {
    pub storage_used_bytes: i64,
    pub storage_quota_bytes: i64,
    pub note_count: i64,
    pub note_quota_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictItem {
    pub id: String,
    pub title: String,
    pub conflict_file_name: String,
    pub reason: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncWarningSource {
    Pull,
    Push,
}

impl Default for SyncWarningSource {
    fn default() -> Self {
        Self::Push
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncWarningItem {
    pub id: String,
    pub note_id: Option<String>,
    pub title: String,
    pub reason: String,
    #[serde(default)]
    pub source: SyncWarningSource,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PulledNote {
    id: String,
    title: String,
    content: String,
    #[allow(dead_code)]
    content_hash: String,
    color: String,
    starred: bool,
    mcp_visible: bool,
    rev: i64,
    #[allow(dead_code)]
    sync_seq: i64,
    deleted_at: Option<String>,
    #[serde(default)]
    asset_refs: Vec<RemoteAssetRef>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullResponse {
    next_cursor: i64,
    has_more: bool,
    #[serde(default)]
    reset_required: bool,
    #[serde(default)]
    notes: Vec<PulledNote>,
    quota: SyncQuota,
}

#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum PushOperation {
    #[serde(rename_all = "camelCase")]
    Upsert {
        local_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        remote_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        base_rev: Option<i64>,
        title: String,
        content: String,
        content_hash: String,
        color: String,
        starred: bool,
        mcp_visible: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        asset_hints: Option<HashMap<String, String>>,
    },
    #[serde(rename_all = "camelCase")]
    Delete {
        local_id: String,
        remote_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        base_rev: Option<i64>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushApplied {
    local_id: String,
    remote_id: String,
    rev: i64,
    #[allow(dead_code)]
    sync_seq: i64,
    deleted_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConflictLatestNote {
    id: String,
    title: String,
    content: String,
    #[allow(dead_code)]
    content_hash: String,
    color: String,
    starred: bool,
    mcp_visible: bool,
    rev: i64,
    deleted_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushConflict {
    local_id: String,
    reason: String,
    latest: Option<ConflictLatestNote>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushRejectedItem {
    local_id: String,
    reason: String,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushResponse {
    #[serde(default)]
    applied: Vec<PushApplied>,
    #[serde(default)]
    conflicts: Vec<PushConflict>,
    #[serde(default)]
    rejected: Vec<PushRejectedItem>,
    #[serde(default)]
    prev_cursor: Option<i64>,
    next_cursor: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteNoteUpdatedEvent {
    note_id: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    source: &'static str,
}

#[derive(Debug, Clone, Default)]
pub struct SyncCycleMetrics {
    pub pull_ms: u64,
    pub push_ms: u64,
    pub asset_ms: u64,
    pub ops_count: usize,
    pub pulled_count: usize,
    pub pushed_count: usize,
    pub asset_count: usize,
}

pub struct SyncCycleOutcome {
    pub quota: SyncQuota,
    pub new_conflicts: Vec<SyncConflictItem>,
    pub warnings: Vec<SyncWarningItem>,
    pub writable_blocked: bool,
    pub deferred_dirty_pull: bool,
    pub needs_followup_pull: bool,
    pub latest_cursor: i64,
    pub metrics: SyncCycleMetrics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PushCursorTracker {
    pub last_cursor: i64,
    pub cursor_advance_blocked: bool,
    pub needs_followup_pull: bool,
}

impl PushCursorTracker {
    pub(crate) fn new(last_cursor: i64, deferred_dirty_pull: bool) -> Self {
        Self {
            last_cursor,
            cursor_advance_blocked: deferred_dirty_pull,
            needs_followup_pull: false,
        }
    }

    pub(crate) fn on_chunk_response(&mut self, prev_cursor: Option<i64>, next_cursor: i64) {
        if !self.cursor_advance_blocked && prev_cursor == Some(self.last_cursor) {
            self.last_cursor = self.last_cursor.max(next_cursor);
        } else {
            self.cursor_advance_blocked = true;
            if next_cursor > self.last_cursor {
                self.needs_followup_pull = true;
            }
        }
    }
}

fn dirs_match_canonical(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

fn ensure_dir_gate_locked(
    app: &AppHandle,
    store: &NoteStore,
    expected_notes_dir: &Path,
) -> Result<(), String> {
    if app
        .try_state::<crate::sync::SyncManager>()
        .is_some_and(|mgr| mgr.is_paused_for_dir_switch())
    {
        return Err(DIRECTORY_SWITCH_ABORTED_ERR.to_string());
    }
    if !dirs_match_canonical(store.notes_dir(), expected_notes_dir) {
        return Err(DIRECTORY_SWITCH_ABORTED_ERR.to_string());
    }
    Ok(())
}

fn ensure_dir_gate(app: &AppHandle, expected_notes_dir: &Path) -> Result<(), String> {
    if app
        .try_state::<crate::sync::SyncManager>()
        .is_some_and(|mgr| mgr.is_paused_for_dir_switch())
    {
        return Err(DIRECTORY_SWITCH_ABORTED_ERR.to_string());
    }
    let state = app.state::<AppState>();
    let store = state.store.lock().map_err(|e| e.to_string())?;
    if !dirs_match_canonical(store.notes_dir(), expected_notes_dir) {
        return Err(DIRECTORY_SWITCH_ABORTED_ERR.to_string());
    }
    Ok(())
}

fn chunk_push_operations(
    operations: Vec<PushOperation>,
    max_ops: usize,
    max_bytes: usize,
) -> Vec<Vec<PushOperation>> {
    let max_ops = max_ops.max(1);
    let mut chunks: Vec<Vec<PushOperation>> = Vec::new();
    let mut current: Vec<PushOperation> = Vec::new();
    let mut current_bytes: usize = 64; // base JSON envelope overhead

    for op in operations {
        let op_bytes = serde_json::to_vec(&op).map(|v| v.len() + 2).unwrap_or(256);
        let exceeds_ops = current.len() >= max_ops;
        let exceeds_bytes = !current.is_empty() && current_bytes.saturating_add(op_bytes) > max_bytes;
        if exceeds_ops || exceeds_bytes {
            chunks.push(std::mem::take(&mut current));
            current_bytes = 64;
        }
        current_bytes = current_bytes.saturating_add(op_bytes);
        current.push(op);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn check_note_size_limit(note_id: &str, title: &str, content: &str) -> Option<SyncWarningItem> {
    let normalized_bytes = normalize_markdown_content(content).len();
    if normalized_bytes <= MAX_NOTE_CONTENT_BYTES {
        return None;
    }
    let size_kib = (normalized_bytes + 1023) / 1024;
    let limit_kib = MAX_NOTE_CONTENT_BYTES / 1024;
    let reason = if crate::i18n::is_en() {
        format!("Note content is {size_kib} KiB, exceeding the {limit_kib} KiB cloud sync limit; skipped")
    } else {
        format!("便签正文约 {size_kib} KiB，超过单篇 {limit_kib} KiB 云同步上限，已跳过推送")
    };
    Some(SyncWarningItem {
        id: uuid::Uuid::new_v4().to_string(),
        note_id: Some(note_id.to_string()),
        title: title.to_string(),
        reason,
        source: SyncWarningSource::Push,
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

fn format_rejected_warning(
    item: &PushRejectedItem,
    title: String,
) -> SyncWarningItem {
    let reason = item
        .message
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(|m| m.to_string())
        .unwrap_or_else(|| match item.reason.as_str() {
            "NOTE_TOO_LARGE" => crate::i18n::pick(
                "便签正文超过云端单篇体积上限，已跳过推送",
                "Note content exceeds cloud size limit; skipped",
            )
            .to_string(),
            other => format!(
                "{} ({other})",
                crate::i18n::pick("云端拒收该便签", "Cloud rejected this note")
            ),
        });
    SyncWarningItem {
        id: uuid::Uuid::new_v4().to_string(),
        note_id: Some(item.local_id.clone()),
        title,
        reason,
        source: SyncWarningSource::Push,
        created_at: chrono::Utc::now().to_rfc3339(),
    }
}

fn try_parse_note_color(color: &str) -> Option<NoteColor> {
    match color.trim().to_ascii_lowercase().as_str() {
        "yellow" => Some(NoteColor::Yellow),
        "pink" => Some(NoteColor::Pink),
        "mint" => Some(NoteColor::Mint),
        "sky" => Some(NoteColor::Sky),
        "lavender" => Some(NoteColor::Lavender),
        "graphite" => Some(NoteColor::Graphite),
        _ => None,
    }
}

fn resolved_synced_color(remote_color: &str, local_color: NoteColor) -> (String, Option<String>) {
    if try_parse_note_color(remote_color).is_some() {
        (color_to_str(local_color).to_string(), None)
    } else {
        (
            remote_color.to_string(),
            Some(color_to_str(local_color).to_string()),
        )
    }
}

fn resolve_push_color(
    local_color: NoteColor,
    baseline: Option<&SyncedNoteEntry>,
) -> (bool, String, Option<String>) {
    let local_str = color_to_str(local_color).to_string();
    let Some(base) = baseline else {
        return (true, local_str, None);
    };
    if try_parse_note_color(&base.last_synced_color).is_some() {
        return (base.last_synced_color != local_str, local_str, None);
    }
    let local_changed = base
        .last_synced_local_color
        .as_deref()
        .is_some_and(|saved_local| saved_local != local_str);
    if local_changed {
        (true, local_str, None)
    } else {
        (false, base.last_synced_color.clone(), Some(local_str))
    }
}

fn color_to_str(color: NoteColor) -> &'static str {
    match color {
        NoteColor::Yellow => "yellow",
        NoteColor::Pink => "pink",
        NoteColor::Mint => "mint",
        NoteColor::Sky => "sky",
        NoteColor::Lavender => "lavender",
        NoteColor::Graphite => "graphite",
    }
}

fn classify_403_error(body: &str) -> Result<(), String> {
    // 守卫错误（注销冷静期 / 会话吊销）必须原样上抛 `HTTP_403:{body}`，
    // 由 `sync::errors` 统一识别并停止同步循环，不能被降级成普通配额错误。
    if super::errors::classify_response(403, body).is_some() {
        return Err(format!("HTTP_403:{body}"));
    }
    match super::errors::extract_error_code(body).as_deref() {
        Some("NOTE_QUOTA_EXCEEDED") => {
            Err(crate::i18n::pick("云端活跃便签数量已达套餐上限，请清理部分便签或升级配额后再同步", "Active cloud notes reached your plan limit. Remove some notes or upgrade your plan before syncing.").to_string())
        }
        Some("STORAGE_QUOTA_EXCEEDED") => {
            Err(crate::i18n::pick("云端图片附件空间已达套餐上限，请清理部分图片附件后再同步", "Cloud image attachment storage reached your plan limit. Free up space before syncing.").to_string())
        }
        Some("SUBSCRIPTION_EXPIRED") | Some("SUBSCRIPTION_REQUIRED") | None => Ok(()),
        Some(other) => Err(format!("{} ({other})", crate::i18n::pick("云端拒绝写入", "Cloud rejected write"))),
    }
}

fn build_conflict_title(base: &str, label: &str, existing_lower: &HashSet<String>) -> String {
    let stamp = Local::now().format("%Y-%m-%d %H%M").to_string();
    let max_base_chars = 80usize;
    let trimmed_base: String = base.chars().take(max_base_chars).collect();
    let base_clean = trimmed_base.trim().trim_end_matches('.');
    let prefix = if base_clean.is_empty() {
        crate::i18n::pick("未命名便签", "Untitled Note")
    } else {
        base_clean
    };

    let candidate = format!("{prefix} ({label} {stamp})");
    if validate_title(&candidate).is_ok() && !existing_lower.contains(&candidate.to_lowercase()) {
        return candidate;
    }
    for n in 1..=99 {
        let numbered = format!("{prefix} ({label} {stamp} {n})");
        if validate_title(&numbered).is_ok() && !existing_lower.contains(&numbered.to_lowercase()) {
            return numbered;
        }
    }
    format!("{}-{}", crate::i18n::pick("便签冲突", "Note Conflict"), &uuid::Uuid::new_v4().simple().to_string()[..8])
}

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

#[allow(clippy::too_many_arguments)]
fn apply_single_pulled_note(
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

async fn post_pull(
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
fn rebind_recreated_local_notes(records: &[NoteRecord], sync_state: &mut SyncStateFile) {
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

fn move_colliding_unbound_note(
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
enum UnboundCollisionAction {
    DeferDirty,
    BindSameContent,
    MergeEmptyFirstSync,
    PreserveLocalCopy,
}

fn find_unbound_same_title_record<'a>(
    records: &'a [NoteRecord],
    remote_title: &str,
    sync_state: &SyncStateFile,
) -> Option<&'a NoteRecord> {
    let target_lower = remote_title.to_lowercase();
    records.iter().find(|r| {
        !sync_state.notes.contains_key(&r.meta.id) && r.meta.title.to_lowercase() == target_lower
    })
}

fn decide_unbound_collision_action(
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

fn merge_empty_unbound_local_note(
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
fn apply_push_conflicts_with_store(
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
fn handle_push_conflicts(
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

#[cfg(test)]
mod rev_conflict_dirty_guard_tests {
    use super::*;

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
