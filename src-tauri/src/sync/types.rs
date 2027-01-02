use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::auth::SubscriptionSummary;
use super::engine::{SyncConflictItem, SyncQuota, SyncWarningItem};
use super::state::{CloudRegion, PersistedAccountConfig, SyncPreflightReport};
use super::telemetry;

pub const SYNC_CHANGED_EVENT: &str = "daynote://sync-changed";
pub const APP_FLUSH_BEFORE_EXIT_EVENT: &str = "daynote://flush-before-exit";

pub(super) const LOCAL_DEBOUNCE_SECS: u64 = 4;
pub(super) const LOCAL_MAX_WAIT_SECS: u64 = 20;
pub(super) const URGENT_DEBOUNCE_MS: u64 = 300;
pub(super) const POLL_INTERVAL_SSE_HEALTHY_SECS: u64 = 180;
pub(super) const POLL_INTERVAL_SSE_FALLBACK_SECS: u64 = 30;
pub(super) const ERROR_RETRY_BACKOFF_SECS: [u64; 4] = [5, 15, 30, 60];
pub(super) const EDIT_ACTIVE_GUARD_SECS: u64 = 5;
pub(super) const SSE_RECONNECT_BASE_SECS: u64 = 5;
pub(super) const SSE_RECONNECT_MAX_SECS: u64 = 30;
pub(super) const SSE_HEALTHY_RESET_SECS: u64 = 30;
pub(super) const ACCESS_TOKEN_REFRESH_MARGIN_SECS: u64 = 60;

/// 注销冷静期提示文案（账号处于 `ACCOUNT_DELETION_PENDING` 时使用）。
pub(super) const DELETION_PENDING_MESSAGE: &str =
    "账号正处于注销冷静期，云同步已暂停。请在网页端撤销注销申请后点击「立即同步」恢复。";

/// 会话被吊销提示文案（`SESSION_REVOKED` 时使用）。
pub(super) const SESSION_REVOKED_MESSAGE: &str =
    "登录状态已失效（账号在其他设备退出或邮箱已更换），请重新登录 DayNote 账号。";

/// 刷新令牌失效提示文案（刷新接口返回 401 时使用）。
pub(super) const REFRESH_INVALID_MESSAGE: &str = "登录凭据已失效，请重新登录 DayNote 账号。";

/// 终态错误前缀：本地会话已被清理，调用方不得再重试。
/// 用于「刷新令牌失效 / 重复使用 / 会话吊销」这类无法自愈的场景，
/// 避免后台循环拿着已作废的凭据反复刷接口。
pub(super) const REAUTH_REQUIRED_PREFIX: &str = "REAUTH_REQUIRED:";

/// 判断错误是否为「需要重新登录」的终态错误。
pub(super) fn is_reauth_required(err: &str) -> bool {
    err.starts_with(REAUTH_REQUIRED_PREFIX)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatusKind {
    LoggedOut,
    /// 被动掉登录（刷新令牌失效或会话被吊销），持久化提示原因直到重新登录或用户静默。
    AuthExpired,
    Authorizing,
    Idle,
    Syncing,
    Synced,
    Paused,
    ExpiredReadonly,
    /// 账号处于注销冷静期：业务接口全部返回 403，同步循环必须停止。
    DeletionPending,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshot {
    pub status: SyncStatusKind,
    pub region: CloudRegion,
    pub cloud_origin: String,
    pub logged_in: bool,
    pub sync_enabled: bool,
    pub account_id: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    /// 头像地址（HMAC 签名，约 6 小时有效期）；未设置头像或尚未拉取时为 null。
    pub avatar_url: Option<String>,
    /// 本地磁盘缓存的头像 data URL（0ms 渲染）；尚未缓存或未设置头像时为 null。
    pub avatar_data_url: Option<String>,
    /// 账号注册时间（ISO 8601）；尚未拉取时为 null。
    pub created_at: Option<String>,
    /// 注销冷静期的计划清除时间（ISO 8601）；未申请注销或云端未返回时为 null。
    pub deletion_scheduled_at: Option<String>,
    /// 账号是否处于注销冷静期。
    /// 与 `deletion_scheduled_at` 分开：云端返回 `ACCOUNT_DELETION_PENDING` 时
    /// 计划清除时间是可选的，缺少时间不代表不在冷静期。
    pub deletion_pending: bool,
    /// 被动掉登录发生时间（ISO 8601），用于前端生成稳定的静默键。
    pub auth_expired_at: Option<String>,
    /// 用户点击「不再提示」后持久化的告警静默键。
    pub dismissed_alert_key: Option<String>,
    pub subscription: Option<SubscriptionSummary>,
    pub quota: Option<SyncQuota>,
    pub mcp_enabled: bool,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub preflight: SyncPreflightReport,
    pub preflight_dismissed: bool,
    pub conflicts: Vec<SyncConflictItem>,
    pub warnings: Vec<SyncWarningItem>,
    pub feature_flags: HashMap<String, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpEndpoints {
    pub standard: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpOverviewResponse {
    pub mcp_enabled: bool,
    pub endpoints: McpEndpoints,
}

pub(super) const ME_FLAGS_CACHE_TTL: Duration = Duration::from_secs(600);
pub(super) const SSE_TCP_KEEPALIVE_SECS: u64 = 30;
pub(super) const SSE_READ_IDLE_TIMEOUT_SECS: u64 = 65;

pub(super) struct RuntimeState {
    pub(super) config: PersistedAccountConfig,
    pub(super) status: SyncStatusKind,
    pub(super) access_token: Option<String>,
    pub(super) access_expires_at: Option<Instant>,
    pub(super) pending_refresh_token: Option<(String, String)>,
    pub(super) me_flags_fetched_at: Option<Instant>,
    pub(super) preflight_cache: Option<(PathBuf, Option<std::time::SystemTime>, crate::i18n::ResolvedLanguage, SyncPreflightReport)>,
    pub(super) subscription: Option<SubscriptionSummary>,
    pub(super) quota: Option<SyncQuota>,
    pub(super) mcp_enabled: bool,
    pub(super) feature_flags: HashMap<String, bool>,
    pub(super) avatar_url: Option<String>,
    pub(super) avatar_data_url: Option<String>,
    pub(super) avatar_source_key: Option<String>,
    pub(super) created_at: Option<String>,
    pub(super) last_synced_at: Option<String>,
    pub(super) last_error: Option<String>,
    pub(super) conflicts: Vec<SyncConflictItem>,
    pub(super) warnings: Vec<SyncWarningItem>,
    pub(super) paused_for_dir_switch: bool,
    pub(super) login_cancel_tx: Option<oneshot::Sender<()>>,
    pub(super) sse_stop_tx: Option<oneshot::Sender<()>>,
    pub(super) sse_generation: u64,
    pub(super) sync_in_flight: bool,
    pub(super) pending_rerun: bool,
    pub(super) sse_connected: bool,
    pub(super) sse_replaced_paused: bool,
    pub(super) last_local_edit_at: Option<Instant>,
    pub(super) last_pull_at: Option<Instant>,
    pub(super) last_known_cursor: i64,
    pub(super) editing_dirty_notes: HashSet<String>,
    pub(super) window_dirty_notes: HashMap<String, HashSet<String>>,
    pub(super) pending_deferred_pull: bool,
    pub(super) has_unsynced_local_changes: bool,
    pub(super) consecutive_error_count: u32,
    pub(super) telemetry: telemetry::SyncTelemetryBuffer,
    pub(super) pending_trigger: Option<telemetry::SyncTelemetryTrigger>,
}
