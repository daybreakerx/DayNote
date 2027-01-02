use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Local;
use daynote_core::{normalize_markdown_content, validate_title, NoteColor, NoteStore};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::sync::assets::RemoteAssetRef;
use crate::sync::state::SyncedNoteEntry;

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
pub(super) struct PulledNote {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) content: String,
    #[allow(dead_code)]
    pub(super) content_hash: String,
    pub(super) color: String,
    pub(super) starred: bool,
    pub(super) mcp_visible: bool,
    pub(super) rev: i64,
    #[allow(dead_code)]
    pub(super) sync_seq: i64,
    pub(super) deleted_at: Option<String>,
    #[serde(default)]
    pub(super) asset_refs: Vec<RemoteAssetRef>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PullResponse {
    pub(super) next_cursor: i64,
    pub(super) has_more: bool,
    #[serde(default)]
    pub(super) reset_required: bool,
    #[serde(default)]
    pub(super) notes: Vec<PulledNote>,
    pub(super) quota: SyncQuota,
}

#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub(super) enum PushOperation {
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
pub(super) struct PushApplied {
    pub(super) local_id: String,
    pub(super) remote_id: String,
    pub(super) rev: i64,
    #[allow(dead_code)]
    pub(super) sync_seq: i64,
    pub(super) deleted_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ConflictLatestNote {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) content: String,
    #[allow(dead_code)]
    pub(super) content_hash: String,
    pub(super) color: String,
    pub(super) starred: bool,
    pub(super) mcp_visible: bool,
    pub(super) rev: i64,
    pub(super) deleted_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PushConflict {
    pub(super) local_id: String,
    pub(super) reason: String,
    pub(super) latest: Option<ConflictLatestNote>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PushRejectedItem {
    pub(super) local_id: String,
    pub(super) reason: String,
    #[serde(default)]
    pub(super) message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PushResponse {
    #[serde(default)]
    pub(super) applied: Vec<PushApplied>,
    #[serde(default)]
    pub(super) conflicts: Vec<PushConflict>,
    #[serde(default)]
    pub(super) rejected: Vec<PushRejectedItem>,
    #[serde(default)]
    pub(super) prev_cursor: Option<i64>,
    pub(super) next_cursor: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RemoteNoteUpdatedEvent {
    pub(super) note_id: String,
    pub(super) title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) content: Option<String>,
    pub(super) source: &'static str,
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

pub(super) fn dirs_match_canonical(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

pub(super) fn ensure_dir_gate_locked(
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

pub(super) fn ensure_dir_gate(app: &AppHandle, expected_notes_dir: &Path) -> Result<(), String> {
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

pub(super) fn chunk_push_operations(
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

pub(super) fn check_note_size_limit(note_id: &str, title: &str, content: &str) -> Option<SyncWarningItem> {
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

pub(super) fn format_rejected_warning(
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

pub(super) fn try_parse_note_color(color: &str) -> Option<NoteColor> {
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

pub(super) fn resolved_synced_color(remote_color: &str, local_color: NoteColor) -> (String, Option<String>) {
    if try_parse_note_color(remote_color).is_some() {
        (color_to_str(local_color).to_string(), None)
    } else {
        (
            remote_color.to_string(),
            Some(color_to_str(local_color).to_string()),
        )
    }
}

pub(super) fn resolve_push_color(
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

pub(super) fn color_to_str(color: NoteColor) -> &'static str {
    match color {
        NoteColor::Yellow => "yellow",
        NoteColor::Pink => "pink",
        NoteColor::Mint => "mint",
        NoteColor::Sky => "sky",
        NoteColor::Lavender => "lavender",
        NoteColor::Graphite => "graphite",
    }
}

pub(super) fn classify_403_error(body: &str) -> Result<(), String> {
    // 守卫错误（注销冷静期 / 会话吊销）必须原样上抛 `HTTP_403:{body}`，
    // 由 `sync::errors` 统一识别并停止同步循环，不能被降级成普通配额错误。
    if crate::sync::errors::classify_response(403, body).is_some() {
        return Err(format!("HTTP_403:{body}"));
    }
    match crate::sync::errors::extract_error_code(body).as_deref() {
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

pub(super) fn build_conflict_title(base: &str, label: &str, existing_lower: &HashSet<String>) -> String {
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

